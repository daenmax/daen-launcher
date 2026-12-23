//! 剪贴板窗口：记录 / 归档列表、复制、编辑、归档、删除、清理。

use std::{cell::RefCell, collections::HashMap, io::Cursor, path::Path as FsPath, sync::Arc};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::InteractiveElement as _;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::*;
use windows::Win32::Foundation::HWND;

use crate::{
    app::spawn_geometry_watcher,
    i18n::{t, tf},
    models::{ClipboardEntry, ClipboardEntryKind},
    platform,
    state::{Host, HostEvent},
    ui,
};

thread_local! {
    /// 剪贴板图片缩略图缓存（key = 路径|大小|修改时间），避免每次渲染都解码原图。
    static THUMB_CACHE: RefCell<HashMap<String, Arc<Image>>> = RefCell::new(HashMap::new());
}

/// 读取并缩放剪贴板图片为小缩略图（显示尺寸最大 300×96，缩略图 480×200 覆盖高 DPI）。
/// 原实现直接把 PNG 原图交给 GPUI 解码并进入全局图片缓存，16 张图片会占用上百 MB；
/// 缩放缓存后只占几 MB，且不会在每次重绘时重复读盘/解码。
fn clipboard_thumbnail(path: &FsPath) -> Option<Arc<Image>> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let key = format!("{}|{}|{}", path.display(), meta.len(), modified);
    if let Some(img) = THUMB_CACHE.with(|cache| cache.borrow().get(&key).cloned()) {
        return Some(img);
    }
    let bytes = std::fs::read(path).ok()?;
    let decoded = image::load_from_memory(&bytes).ok()?;
    let thumb = decoded.thumbnail(480, 200);
    let mut cursor = Cursor::new(Vec::new());
    thumb.write_to(&mut cursor, image::ImageFormat::Png).ok()?;
    let img = Arc::new(Image::from_bytes(
        ImageFormat::Png,
        cursor.into_inner(),
    ));
    THUMB_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() >= 64 {
            cache.clear();
        }
        cache.insert(key, img.clone());
    });
    Some(img)
}

pub struct ClipboardWindow {
    host: Host,
    hwnd: HWND,
    archives_tab: bool,
    edit: Option<(String, Entity<TextareaState>)>,
    menu: Option<(Point<Pixels>, String, bool)>,
    confirm_clear: Option<bool>,
    copied_id: Option<String>,
    focus_handle: FocusHandle,
}

impl ClipboardWindow {
    pub fn new(host: Host, hwnd: HWND, window: &mut Window, cx: &mut Context<Self>) -> Self {
        ui::install_destroy_on_close(window, cx, crate::app::WindowKind::Clipboard);
        window.set_window_title(&format!("{} {}", crate::state::display_title(), t("Main.Clipboard")));
        let focus_handle = cx.focus_handle();
        let this = Self {
            host: host.clone(),
            hwnd,
            archives_tab: false,
            edit: None,
            menu: None,
            confirm_clear: None,
            copied_id: None,
            focus_handle,
        };
        ui::apply_theme_and_backdrop(window, cx);
        let rx = host.subscribe();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                if this
                    .update_in(cx, |this, window, cx| {
                        if matches!(event, HostEvent::SettingsChanged | HostEvent::LanguageChanged) {
                            ui::apply_theme_and_backdrop(window, cx);
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        spawn_geometry_watcher(crate::app::WindowKind::Clipboard, hwnd, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            smol::Timer::after(std::time::Duration::from_millis(60)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                window.focus(&this.focus_handle, cx);
            });
        })
        .detach();
        this
    }

    fn close_or_hide(&mut self) {
        // 关闭即销毁窗口，下次打开重新创建并释放 GPU/内存占用。
        platform::request_close_window(self.hwnd);
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            if self.edit.is_some() {
                self.edit = None;
            } else if self.confirm_clear.is_some() {
                self.confirm_clear = None;
            } else if self.menu.is_some() {
                self.menu = None;
            } else {
                self.close_or_hide();
            }
            cx.notify();
        }
    }

    fn render_entry(
        &self,
        entry: &ClipboardEntry,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors;
        let is_copied = self.copied_id.as_deref() == Some(entry.id.as_str());
        let bg = if is_copied {
            colors.primary.opacity(0.25)
        } else {
            colors.secondary.opacity(0.55)
        };
        let mut content = div().flex().flex_col().gap(px(4.)).flex_1().min_w(px(0.));
        match entry.kind {
            ClipboardEntryKind::Text => {
                let text = if entry.text.chars().count() > 400 {
                    format!("{}…", entry.text.chars().take(400).collect::<String>())
                } else {
                    entry.text.clone()
                };
                content = content.child(div().text_size(px(13.)).child(text));
            }
            ClipboardEntryKind::Image => {
                let full = entry.image_path.replace('\\', "/");
                let path = crate::store::clipboard_dir().join(full);
                if path.is_file() {
                    if let Some(thumb) = clipboard_thumbnail(&path) {
                        content = content.child(
                            div().max_h(px(96.)).child(
                                img(thumb).max_h(px(96.)).max_w(px(300.)),
                            ),
                        );
                    }
                } else {
                    content = content.child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.muted_foreground)
                            .child(t("Clipboard.ImageMissing")),
                    );
                }
                if entry.image_width > 0 && entry.image_height > 0 {
                    let size_text = tf(
                        "Clipboard.ImageItem",
                        &[&format!("{} × {}", entry.image_width, entry.image_height)],
                    );
                    content = content.child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.muted_foreground)
                            .child(size_text),
                    );
                }
            }
            ClipboardEntryKind::Files => {
                let first = entry
                    .file_paths
                    .first()
                    .map(|p| {
                        std::path::Path::new(p.trim_end_matches(['\\', '/']))
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .filter(|n| !n.is_empty())
                            .unwrap_or_else(|| p.clone())
                    })
                    .unwrap_or_default();
                let mut row = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .child(div().child("📁"))
                    .child(div().text_size(px(13.)).child(first));
                if entry.file_paths.len() > 1 {
                    row = row.child(
                        div()
                            .text_size(px(11.))
                            .text_color(colors.muted_foreground)
                            .child(tf("Clipboard.FilesCount", &[&entry.file_paths.len().to_string()])),
                    );
                }
                content = content.child(row);
            }
        }
        let created = entry.created_at.with_timezone(&chrono::Local);
        let now = chrono::Local::now();
        let time_text = if created.date_naive() == now.date_naive() {
            created.format("%H:%M").to_string()
        } else {
            created.format("%Y/%-m/%-d %H:%M").to_string()
        };
        content = content.child(
            div()
                .text_size(px(10.))
                .text_color(colors.muted_foreground)
                .child(time_text),
        );
        let id_click = entry.id.clone();
        let id_ctx = entry.id.clone();
        let archived = self.archives_tab;
        div()
            .id(format!("clip-row-{}", entry.id))
            .flex()
            .flex_row()
            .gap(px(8.))
            .p(px(8.))
            .rounded(px(6.))
            .border_1()
            .border_color(colors.border.opacity(0.5))
            .bg(bg)
            .cursor_pointer()
            .hover(|s| s.bg(colors.list_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if this.host.clipboard_copy_entry(&id_click) {
                    this.copied_id = Some(id_click.clone());
                    cx.notify();
                    let id = id_click.clone();
                    cx.spawn_in(window, async move |this, cx| {
                        smol::Timer::after(std::time::Duration::from_millis(900)).await;
                        let _ = this.update_in(cx, |this, _w, cx| {
                            if this.copied_id.as_deref() == Some(id.as_str()) {
                                this.copied_id = None;
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                }
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _w, cx| {
                cx.stop_propagation();
                this.menu = Some((event.position, id_ctx.clone(), archived));
                cx.notify();
            }))
            .child(content)
            .into_any_element()
    }
}

impl Render for ClipboardWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let viewport = window.viewport_size();
        let settings = self.host.settings_snapshot();
        let data = self.host.clipboard_snapshot();
        let title = format!("{} {}", crate::state::display_title(), t("Main.Clipboard"));
        let entries: Vec<ClipboardEntry> = if self.archives_tab {
            data.archives.clone()
        } else {
            data.items.clone()
        };

        let mut root = div()
            .id("clip-root")
            .flex()
            .flex_col()
            .size_full()
            .bg(ui::window_bg(cx))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _w, cx| this.on_key_down(event, cx)))
            .children(ui::frame_layer(cx))
            .child(ui::title_bar(&title, ui::TitleButtons::Full, cx));

        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .flex_1()
            .min_h(px(0.))
            .m(px(8.))
            .rounded(px(8.))
            .bg(ui::paper_bg(cx))
            .p(px(10.));
        // 标签
        let mut tabs = div().flex().flex_row().gap(px(4.));
        for (archives, key) in [(false, "Clipboard.Tab.Records"), (true, "Clipboard.Tab.Archives")] {
            let selected = self.archives_tab == archives;
            tabs = tabs.child(
                div()
                    .id(format!("clip-tab-{}", key))
                    .px(px(12.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .text_size(px(13.))
                    .cursor_pointer()
                    .when(selected, |d| d.bg(colors.secondary).font_weight(FontWeight::SEMIBOLD))
                    .hover(|s| s.bg(colors.list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.archives_tab = archives;
                        this.menu = None;
                        cx.notify();
                    }))
                    .child(t(key)),
            );
        }
        body = body.child(tabs);
        if !settings.clipboard_enabled {
            body = body.child(
                div()
                    .p(px(6.))
                    .rounded(px(6.))
                    .bg(ui::hsla_u32(0x7a5a1f99))
                    .text_size(px(12.))
                    .child(t("Clipboard.NotEnabled")),
            );
        }
        // 列表
        let mut list = div().id("clip-list").flex().flex_col().gap(px(5.));
        if entries.is_empty() {
            list = list.child(
                div()
                    .p(px(24.))
                    .text_color(colors.muted_foreground)
                    .child(if self.archives_tab {
                        t("Clipboard.ArchiveEmpty")
                    } else {
                        t("Clipboard.Empty")
                    }),
            );
        }
        for entry in &entries {
            list = list.child(self.render_entry(entry, cx));
        }
        body = body.child(div().id("clip-scroll").flex_1().min_h(px(0.)).overflow_y_scroll().child(list));
        // 底栏
        let count_text = if self.archives_tab {
            tf("Clipboard.ArchiveCount", &[&entries.len().to_string()])
        } else {
            tf("Clipboard.ItemsCount", &[&entries.len().to_string()])
        };
        let mut footer = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .pt(px(4.))
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .text_color(colors.muted_foreground)
                    .child(count_text),
            );
        let clear_label = if self.archives_tab {
            t("Clipboard.ClearArchives")
        } else {
            t("Clipboard.ClearRecords")
        };
        footer = footer.child(
            ui::button("clip-clear", clear_label, ui::ButtonKind::Secondary, cx)
                .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                    let archives = this.archives_tab;
                    let has_items = if archives {
                        !this.host.clipboard_snapshot().archives.is_empty()
                    } else {
                        !this.host.clipboard_snapshot().items.is_empty()
                    };
                    if has_items {
                        this.confirm_clear = Some(archives);
                    }
                    cx.notify();
                })),
        );
        body = body.child(footer);
        root = root.child(body);

        // 右键菜单
        if let Some((pos, id, archived)) = self.menu.clone() {
            let is_text = self
                .host
                .clipboard_snapshot()
                .items
                .iter()
                .chain(self.host.clipboard_snapshot().archives.iter())
                .find(|e| e.id == id)
                .map(|e| e.kind == ClipboardEntryKind::Text)
                .unwrap_or(false);
            let mut menu_items: Vec<(String, usize)> = vec![(t("Clipboard.Copy"), 0)];
            if is_text {
                menu_items.push((t("Clipboard.Edit"), 1));
            }
            menu_items.push((
                if archived {
                    t("Clipboard.Unarchive")
                } else {
                    t("Clipboard.Archive")
                },
                2,
            ));
            menu_items.push((t("Clipboard.Delete"), 3));
            let mut menu = div()
                .absolute()
                .left(pos.x)
                .top(pos.y)
                .min_w(px(150.))
                .bg(colors.popover)
                .border_1()
                .border_color(colors.border)
                .rounded(px(8.))
                .p(px(4.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            for (label, action) in menu_items {
                let id = id.clone();
                menu = menu.child(
                    div()
                        .id(format!("clip-menu-{}-{}", action, id))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(5.))
                        .text_size(px(13.))
                        .cursor_pointer()
                        .hover(|s| s.bg(colors.list_hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.menu = None;
                            match action {
                                0 => {
                                    this.host.clipboard_copy_entry(&id);
                                    this.copied_id = Some(id.clone());
                                }
                                1 => {
                                    if let Some(entry) = this
                                        .host
                                        .clipboard_snapshot()
                                        .items
                                        .iter()
                                        .chain(this.host.clipboard_snapshot().archives.iter())
                                        .find(|e| e.id == id)
                                        .cloned()
                                    {
                                        let text = entry.text.clone();
                                        let entity = cx.new(|cx| {
                                            let mut state = TextareaState::new(window, cx);
                                            state.set_value(text.clone(), window, cx);
                                            state
                                        });
                                        this.edit = Some((id.clone(), entity));
                                    }
                                }
                                2 => {
                                    this.host.clipboard_archive(&id, !archived);
                                }
                                3 => {
                                    this.host.clipboard_delete(&id);
                                }
                                _ => {}
                            }
                            cx.notify();
                        }))
                        .child(label),
                );
            }
            root = root.child(
                div()
                    .id("clip-menu-backdrop")
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .size_full()
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                        this.menu = None;
                        cx.notify();
                    }))
                    .child(menu),
            );
        }

        // 编辑弹窗
        if let Some((id, entity)) = &self.edit {
            let id = id.clone();
            let text_len = entity.read(cx).value().chars().count();
            root = root.child(
                div()
                    .id("clip-edit-modal")
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w(viewport.width)
                    .h(viewport.height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(ui::hsla_u32(0x00000080))
                    .occlude()
                    .child(
                        div()
                            .w(px(460.))
                            .p(px(16.))
                            .rounded(px(10.))
                            .bg(colors.popover)
                            .border_1()
                            .border_color(colors.border)
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(ui::section_title(t("Clipboard.EditTitle"), cx))
                            .child(Textarea::new(entity).h(px(240.)))
                            .child(
                                div().flex().flex_row().justify_end().gap(px(8.))
                                    .child(ui::button("clip-edit-cancel", t("Dialog.Cancel"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                        this.edit = None;
                                        cx.notify();
                                    })))
                                    .child(ui::button("clip-edit-save", t("Dialog.Save"), ui::ButtonKind::Primary, cx).on_click(cx.listener({
                                        let id = id.clone();
                                        let entity = entity.clone();
                                        move |this, _: &ClickEvent, _w, cx| {
                                            let text = entity.read(cx).value().to_string();
                                            let _ = text_len;
                                            if !text.is_empty() {
                                                this.host.clipboard_edit_text(&id, text);
                                            }
                                            this.edit = None;
                                            cx.notify();
                                        }
                                    }))),
                            ),
                    ),
            );
        }

        // 确认清除
        if let Some(archives) = self.confirm_clear {
            let title_key = if archives { "Clipboard.ClearArchives" } else { "Clipboard.ClearRecords" };
            let confirm_key = if archives { "Clipboard.ClearArchivesConfirm" } else { "Clipboard.ClearRecordsConfirm" };
            root = root.child(
                div()
                    .id("clip-confirm-modal")
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w(viewport.width)
                    .h(viewport.height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(ui::hsla_u32(0x00000080))
                    .occlude()
                    .child(
                        div()
                            .w(px(400.))
                            .p(px(16.))
                            .rounded(px(10.))
                            .bg(colors.popover)
                            .border_1()
                            .border_color(colors.border)
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .child(ui::section_title(t(title_key), cx))
                            .child(div().text_size(px(13.)).child(t(confirm_key)))
                            .child(
                                div().flex().flex_row().justify_end().gap(px(8.))
                                    .child(ui::button("clip-confirm-cancel", t("Dialog.Cancel"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                        this.confirm_clear = None;
                                        cx.notify();
                                    })))
                                    .child(ui::button("clip-confirm-ok", t("Dialog.Delete"), ui::ButtonKind::Danger, cx).on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                        if archives {
                                            this.host.clipboard_clear_archives();
                                        } else {
                                            this.host.clipboard_clear_records();
                                        }
                                        this.confirm_clear = None;
                                        cx.notify();
                                    }))),
                            ),
                    ),
            );
        }
        root
    }
}
