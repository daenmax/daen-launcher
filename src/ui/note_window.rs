//! 随手记窗口。

use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::InteractiveElement as _;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::*;
use windows::Win32::Foundation::HWND;

use crate::{
    app::spawn_geometry_watcher,
    i18n::{t, tf},
    models::{NoteItem, TodoColors},
    platform,
    state::{Host, HostEvent},
    ui,
};

pub struct NoteWindow {
    host: Host,
    hwnd: HWND,
    selected: Option<String>,
    left_width: f64,
    title_input: Entity<InputState>,
    body_input: Entity<TextareaState>,
    dirty: bool,
    loading: bool,
    splitter_dragging: bool,
    error_dismissed: bool,
    focus_handle: FocusHandle,
    _subs: Vec<Subscription>,
}

impl NoteWindow {
    pub fn new(host: Host, hwnd: HWND, window: &mut Window, cx: &mut Context<Self>) -> Self {
        window.set_window_title(&format!("{} {}", crate::state::display_title(), t("Main.Note")));
        let host_for_close = host.clone();
        window.on_window_should_close(cx, move |window, _cx| {
            let exiting = host_for_close.is_exiting();
            if exiting {
                true
            } else {
                host_for_close.note_push_cloud();
                if let Some(h) = crate::platform::hwnd_of(window) {
                    platform::hide_window(h);
                }
                false
            }
        });
        let title_input = ui::new_input(window, cx, &t("Note.TitleLabel"), "");
        let body_input = cx.new(|cx| TextareaState::new(window, cx).placeholder(t("Note.EditorPlaceholder")));
        let focus_handle = cx.focus_handle();
        let subs = vec![
            cx.subscribe(&title_input, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.apply_editor(cx);
                }
            }),
            cx.subscribe(&body_input, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.apply_editor_after_body(cx);
                }
            }),
        ];
        let settings = host.settings_snapshot();
        let this = Self {
            host: host.clone(),
            hwnd,
            selected: None,
            left_width: settings.note_left_pane_width.max(160.0),
            title_input,
            body_input,
            dirty: false,
            loading: false,
            splitter_dragging: false,
            error_dismissed: false,
            focus_handle,
            _subs: subs,
        };
        ui::apply_theme_and_backdrop(window, cx);
        let rx = host.subscribe();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                if this
                    .update_in(cx, |this, window, cx| {
                        match &event {
                            HostEvent::SettingsChanged | HostEvent::LanguageChanged => {
                                ui::apply_theme_and_backdrop(window, cx);
                            }
                            HostEvent::NoteChanged => {
                                let (data, _, _, _) = this.host.note_view();
                                if let Some(id) = this.selected.clone() {
                                    if !data.notes.iter().any(|n| n.id == id) {
                                        this.selected = None;
                                        this.clear_editor(window, cx);
                                    } else if !this.dirty {
                                        this.load_selected(window, cx);
                                    }
                                }
                            }
                            _ => {}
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
        spawn_geometry_watcher(crate::app::WindowKind::Note, hwnd, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            smol::Timer::after(std::time::Duration::from_millis(60)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                window.focus(&this.focus_handle, cx);
            });
        })
        .detach();
        this
    }

    fn clear_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.loading = true;
        self.title_input.update(cx, |s, cx| s.set_value("", window, cx));
        self.body_input.update(cx, |s, cx| s.set_value("", window, cx));
        self.loading = false;
        self.dirty = false;
    }

    fn load_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else {
            self.clear_editor(window, cx);
            return;
        };
        let (data, _, _, _) = self.host.note_view();
        if let Some(note) = data.notes.iter().find(|n| n.id == id).cloned() {
            self.loading = true;
            self.title_input.update(cx, |s, cx| s.set_value(note.title.clone(), window, cx));
            self.body_input.update(cx, |s, cx| s.set_value(note.text.clone(), window, cx));
            self.loading = false;
            self.dirty = false;
        }
    }

    fn apply_editor(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(id) = self.selected.clone() else {
            return;
        };
        let title = self.title_input.read(cx).value().to_string();
        let body = self.body_input.read(cx).value().to_string();
        let _ = self.host.note_mutate(|data| {
            if let Some(note) = data.notes.iter_mut().find(|n| n.id == id) {
                note.title = title.clone();
                note.text = body.clone();
            }
        });
        self.dirty = true;
        cx.notify();
    }

    fn apply_editor_after_body(&mut self, cx: &mut Context<Self>) {
        self.apply_editor(cx);
    }

    fn save_now(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        let title = self.title_input.read(cx).value().trim().to_string();
        let body = self.body_input.read(cx).value().to_string();
        let _ = self.host.note_mutate(|data| {
            if let Some(note) = data.notes.iter_mut().find(|n| n.id == id) {
                note.title = title.clone();
                note.text = body.clone();
            }
        });
        if self.host.settings_snapshot().note_cloud_sync_enabled {
            self.host.note_push_cloud();
        }
        self.dirty = false;
        cx.notify();
    }

    fn select_note(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(id);
        self.load_selected(window, cx);
        cx.notify();
    }

    fn add_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let note = NoteItem::default();
        let id = note.id.clone();
        let _ = self.host.note_mutate(|data| data.notes.push(note.clone()));
        self.selected = Some(id);
        self.load_selected(window, cx);
        self.dirty = true;
        cx.notify();
    }

    fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        let _ = self
            .host
            .note_mutate(|data| data.notes.retain(|n| n.id != id));
        if self.host.settings_snapshot().note_cloud_sync_enabled {
            self.host.note_push_cloud();
        }
        self.selected = None;
        self.clear_editor(window, cx);
        cx.notify();
    }

    fn toggle_pin(&mut self, id: &str, cx: &mut Context<Self>) {
        let _ = self.host.note_mutate(|data| {
            if let Some(note) = data.notes.iter_mut().find(|n| n.id == id) {
                note.is_pinned = !note.is_pinned;
            }
        });
        self.dirty = true;
        cx.notify();
    }

    fn set_color(&mut self, id: &str, color: &str, cx: &mut Context<Self>) {
        let color = TodoColors::normalize(color);
        let _ = self.host.note_mutate(|data| {
            if let Some(note) = data.notes.iter_mut().find(|n| n.id == id) {
                note.color = color.clone();
            }
        });
        self.dirty = true;
        cx.notify();
    }

    fn close_or_hide(&mut self, cx: &mut Context<Self>) {
        if self.dirty {
            self.save_now(cx);
        } else if self.host.settings_snapshot().note_cloud_sync_enabled {
            self.host.note_push_cloud();
        }
        platform::hide_window(self.hwnd);
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            self.close_or_hide(cx);
        }
    }
}

impl Render for NoteWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let settings = self.host.settings_snapshot();
        let viewport = window.viewport_size();
        let (data, cloud_enabled, cloud_available, sync_error) = self.host.note_view();
        let mut notes = data.notes.clone();
        notes.sort_by(|a, b| {
            b.is_pinned
                .cmp(&a.is_pinned)
                .then_with(|| b.created_at.cmp(&a.created_at))
        });
        let selected_note = self
            .selected
            .as_ref()
            .and_then(|id| data.notes.iter().find(|n| &n.id == id))
            .cloned();
        let title = format!("{} {}", crate::state::display_title(), t("Main.Note"));
        let mut root = div()
            .id("note-root")
            .flex()
            .flex_col()
            .size_full()
            .bg(colors.background.opacity(0.94))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _w, cx| this.on_key_down(event, cx)))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if this.splitter_dragging && event.dragging() {
                    let x = f32::from(event.position.x) as f64 + 8.0;
                    let max = (f32::from(window.viewport_size().width) as f64 - 300.0).max(160.0);
                    this.left_width = x.clamp(160.0, max);
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _w, cx| {
                if this.splitter_dragging {
                    this.splitter_dragging = false;
                    let width = this.left_width;
                    this.host.update_settings_quiet(|s| s.note_left_pane_width = width);
                    cx.notify();
                }
            }))
            .child(ui::title_bar(&title, ui::TitleButtons::Full, cx));

        // 左侧笔记列表
        let mut left = div().flex().flex_col().gap(px(6.)).w(px(self.left_width as f32)).flex_shrink_0().p(px(8.));
        let mut top_btns = div().flex().flex_row().gap(px(6.));
        if cloud_enabled {
            top_btns = top_btns.child(
                ui::button("note-sync", t("Note.Sync"), ui::ButtonKind::Secondary, cx)
                    .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                        this.dirty = false;
                        this.host.note_reload_cloud();
                        cx.notify();
                    })),
            );
        }
        top_btns = top_btns.child(
            ui::button("note-add", t("Note.Add"), ui::ButtonKind::Primary, cx)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.add_note(window, cx))),
        );
        left = left.child(top_btns);
        let mut list = div().id("note-list").flex().flex_col().gap(px(5.));
        if notes.is_empty() {
            list = list.child(
                div()
                    .p(px(14.))
                    .text_color(colors.muted_foreground)
                    .text_size(px(12.))
                    .child(t("Note.Empty")),
            );
        }
        for note in &notes {
            let is_sel = self.selected.as_deref() == Some(note.id.as_str());
            let bg = if !note.color.is_empty() {
                ui::hsla_u32(parse_hex_rgba(TodoColors::hex(&note.color), 0.2))
            } else {
                colors.secondary.opacity(0.55)
            };
            let title_text = if note.title.trim().is_empty() {
                t("Note.Untitled")
            } else {
                note.title.clone()
            };
            let id_click = note.id.clone();
            let id_pin = note.id.clone();
            let id_del = note.id.clone();
            let pinned = note.is_pinned;
            list = list.child(
                div()
                    .id(format!("note-card-{}", note.id))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.))
                    .p(px(8.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if is_sel { colors.primary } else { colors.border.opacity(0.5) })
                    .bg(bg)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.select_note(id_click.clone(), window, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.))
                            .child(div().text_size(px(13.)).child(title_text))
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(colors.muted_foreground)
                                    .child(note.created_at.format("%Y/%-m/%-d %H:%M").to_string()),
                            ),
                    )
                    .child(
                        div()
                            .id(format!("note-pin-btn-{}", note.id))
                            .px(px(4.))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                this.toggle_pin(&id_pin, cx);
                            }))
                            .child(if pinned { "📌" } else { "📍" }),
                    )
                    .child(
                        div()
                            .id(format!("note-del-btn-{}", note.id))
                            .px(px(4.))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                let _ = this.host.note_mutate(|data| data.notes.retain(|n| n.id != id_del));
                                if this.selected.as_deref() == Some(id_del.as_str()) {
                                    this.selected = None;
                                    this.clear_editor(window, cx);
                                }
                                cx.notify();
                            }))
                            .child("✕"),
                    ),
            );
        }
        left = left.child(div().id("note-list-scroll").flex_1().min_h(px(0.)).overflow_y_scroll().child(list));

        // 分隔条
        let splitter = div()
            .id("note-splitter")
            .w(px(8.))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .cursor_col_resize()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _w, cx| {
                if event.button == MouseButton::Left && !this.host.settings_snapshot().note_lock_size {
                    this.splitter_dragging = true;
                    cx.notify();
                }
            }))
            .child(div().w(px(1.)).h_full().bg(colors.border));

        // 右侧编辑器
        let mut editor = div().flex().flex_col().gap(px(6.)).flex_1().min_w(px(0.)).p(px(10.));
        if selected_note.is_none() {
            editor = editor.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(colors.muted_foreground)
                    .child(t("Note.EditorPlaceholder")),
            );
        } else {
            let note = selected_note.unwrap();
            let id = note.id.clone();
            let pinned = note.is_pinned;
            let mut title_row = div().flex().flex_row().items_center().gap(px(6.));
            title_row = title_row
                .child(div().flex_1().child(Input::new(&self.title_input)))
                .child(
                    ui::button("note-pin", if pinned { "📌" } else { "📍" }, ui::ButtonKind::Secondary, cx)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            this.toggle_pin(&id, cx);
                        })),
                )
                .child(
                    ui::button(
                        "note-save",
                        t("Dialog.Save"),
                        if self.dirty { ui::ButtonKind::Primary } else { ui::ButtonKind::Secondary },
                        cx,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.save_now(cx))),
                )
                .child(
                    ui::button("note-delete", t("Note.Delete"), ui::ButtonKind::Ghost, cx)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.delete_selected(window, cx))),
                );
            editor = editor.child(title_row);
            // 底色选择
            let mut color_row = div().flex().flex_row().gap(px(4.)).items_center();
            color_row = color_row.child(
                div()
                    .id("note-color-none")
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(if note.color.is_empty() { colors.primary } else { colors.border })
                    .text_size(px(11.))
                    .cursor_pointer()
                    .on_click(cx.listener({
                        let id = note.id.clone();
                        move |this, _: &ClickEvent, _w, cx| this.set_color(&id, "", cx)
                    }))
                    .child(t("Todo.Color.None")),
            );
            for marker in TodoColors::ALL {
                let selected = note.color == marker;
                let id_c = note.id.clone();
                color_row = color_row.child(
                    div()
                        .id(format!("note-color-{}", marker))
                        .w(px(24.))
                        .h(px(18.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(if selected { colors.primary } else { colors.border })
                        .bg(ui::hsla_u32(parse_hex_rgba(TodoColors::hex(marker), 0.9)))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            this.set_color(&id_c, marker, cx);
                        })),
                );
            }
            editor = editor.child(color_row);
            editor = editor.child(
                div()
                    .text_size(px(11.))
                    .text_color(colors.muted_foreground)
                    .child(format!(
                        "{}: {}",
                        t("Note.CreatedAt"),
                        note.created_at.format("%Y/%-m/%-d %H:%M").to_string()
                    )),
            );
            editor = editor.child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .child(Textarea::new(&self.body_input).h_full().w_full()),
            );
        }
        // 同步错误提示
        if let Some(err) = &sync_error {
            if !self.error_dismissed && cloud_enabled {
                let col = if cloud_available { colors.muted_foreground } else { ui::hsla_u32(0xff6b6bff) };
                editor = editor.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .child(div().flex_1().text_size(px(11.)).text_color(col).child(tf("Note.SyncFailed", &[err])))
                        .child(div().id("note-err-close").cursor_pointer().on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                            this.error_dismissed = true;
                            cx.notify();
                        })).child("✕")),
                );
            }
        }
        if cloud_enabled && !cloud_available && sync_error.is_none() {
            editor = editor.child(div().text_size(px(11.)).text_color(colors.muted_foreground).child(t("Note.Syncing")));
        }

        let content = div()
            .flex()
            .flex_row()
            .flex_1()
            .min_h(px(0.))
            .child(left)
            .child(splitter)
            .child(editor);
        root = root.child(content);
        let _ = viewport;
        root
    }
}

fn parse_hex_rgba(hex: &str, alpha: f32) -> u32 {
    let s = hex.trim_start_matches('#');
    let value = u32::from_str_radix(s, 16).unwrap_or(0x8A8F98);
    let a = (alpha.clamp(0.0, 1.0) * 255.0) as u32;
    (value << 8) | a
}
