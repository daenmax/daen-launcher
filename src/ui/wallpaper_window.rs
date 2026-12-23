//! 必应每日壁纸窗口。

use std::{path::PathBuf, sync::Arc};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::InteractiveElement as _;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::*;
use windows::Win32::Foundation::HWND;

use crate::{
    app::spawn_geometry_watcher,
    i18n::{t, tf},
    models::{WallpaperInfo, WallpaperRecord},
    platform,
    services::wallpaper_service,
    state::{Host, HostEvent},
    ui,
};

pub struct WallpaperWindow {
    host: Host,
    hwnd: HWND,
    info: Option<WallpaperInfo>,
    image_path: Option<PathBuf>,
    image: Option<Arc<Image>>,
    loading: bool,
    applying: bool,
    status: String,
    error: Option<String>,
    apply_success_until: Option<std::time::Instant>,
    focus_handle: FocusHandle,
}

impl WallpaperWindow {
    pub fn new(host: Host, hwnd: HWND, window: &mut Window, cx: &mut Context<Self>) -> Self {
        ui::install_destroy_on_close(window, cx, crate::app::WindowKind::Wallpaper);
        window.set_window_title(&format!("{} {}", crate::state::display_title(), t("Main.Wallpaper")));
        let focus_handle = cx.focus_handle();
        let mut this = Self {
            host: host.clone(),
            hwnd,
            info: None,
            image_path: None,
            image: None,
            loading: false,
            applying: false,
            status: String::new(),
            error: None,
            apply_success_until: None,
            focus_handle,
        };
        ui::apply_theme_and_backdrop(window, cx);
        this.show_record_instantly();
        let rx = host.subscribe();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                if this
                    .update_in(cx, |this, window, cx| {
                        match &event {
                            HostEvent::SettingsChanged | HostEvent::LanguageChanged => {
                                ui::apply_theme_and_backdrop(window, cx);
                            }
                            HostEvent::WallpaperChanged => {
                                if !this.applying && !this.loading {
                                    this.show_record_instantly();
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
        spawn_geometry_watcher(crate::app::WindowKind::Wallpaper, hwnd, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            smol::Timer::after(std::time::Duration::from_millis(60)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                window.focus(&this.focus_handle, cx);
            });
        })
        .detach();
        // 打开窗口时异步获取今日壁纸（仅展示，不改桌面）
        this.spawn_load_today(window, cx);
        this
    }

    fn load_image_from_path(path: &PathBuf) -> Option<Arc<Image>> {
        let bytes = std::fs::read(path).ok()?;
        if bytes.is_empty() {
            return None;
        }
        // 壁纸预览只显示在窗口内，没必要把 4K 原图解码进全局图片缓存；
        // 先缩放到预览尺寸（覆盖高 DPI），可把单张图片占用从几十 MB 降到几 MB。
        const PREVIEW_MAX_W: u32 = 1440;
        const PREVIEW_MAX_H: u32 = 900;
        let decoded = image::load_from_memory(&bytes).ok()?;
        let preview = decoded.thumbnail(PREVIEW_MAX_W, PREVIEW_MAX_H);
        let mut cursor = std::io::Cursor::new(Vec::new());
        preview
            .write_to(&mut cursor, image::ImageFormat::Png)
            .ok()?;
        Some(Arc::new(Image::from_bytes(
            ImageFormat::Png,
            cursor.into_inner(),
        )))
    }

    fn show_record_instantly(&mut self) {
        let record: WallpaperRecord = self.host.wallpaper_record_snapshot();
        if record.end_date.is_empty() {
            return;
        }
        self.info = Some(WallpaperInfo {
            start_date: String::new(),
            end_date: record.end_date.clone(),
            copyright: record.copyright.clone(),
            image_url: record.image_url.clone(),
            size_text: record.size_text.clone(),
        });
        if let Some(path) = wallpaper_service::record_cache_file(&record) {
            self.image = Self::load_image_from_path(&path);
            self.image_path = Some(path);
        }
    }

    fn spawn_load_today(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.loading = true;
        self.error = None;
        let host = self.host.clone();
        cx.spawn_in(window, async move |this, cx| {
            let host_bg = host.clone();
            let host_emit = host.clone();
            let task = cx.background_executor().spawn(async move {
                let settings = host_bg.settings_snapshot();
                let result = wallpaper_service::fetch_info(&settings)
                    .and_then(|info| {
                        let path = wallpaper_service::download_image(&settings, &info)?;
                        Ok((info, path))
                    });
                let _ = host_emit;
                result
            });
            let result = task.await;
            let _ = this.update_in(cx, |this, _window, cx| {
                this.loading = false;
                match result {
                    Ok((info, path)) => {
                        this.error = None;
                        this.image = Self::load_image_from_path(&path);
                        this.image_path = Some(path);
                        this.info = Some(info);
                    }
                    Err(e) => {
                        this.error = Some(format!("{}: {}", t("Wallpaper.LoadFailed"), e));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn spawn_apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.applying || !self.apply_success_until.map(|u| u.elapsed().as_secs_f32() > 1.5).unwrap_or(true) {
            // 仍允许重复点击
        }
        self.applying = true;
        self.error = None;
        self.status = t("Wallpaper.Applying");
        let host = self.host.clone();
        cx.spawn_in(window, async move |this, cx| {
            let host_bg = host.clone();
            let host_done = host.clone();
            let task = cx.background_executor().spawn(async move {
                let settings = host_bg.settings_snapshot();
                wallpaper_service::apply_wallpaper(&settings)
            });
            let result = task.await;
            host_done.wallpaper_reload_record();
            let _ = this.update_in(cx, |this, _window, cx| {
                this.applying = false;
                match result {
                    Ok(info) => {
                        this.info = Some(info.clone());
                        let path = wallpaper_service::cache_file_for(&info.end_date, &info.size_text);
                        if path.is_file() {
                            this.image = Self::load_image_from_path(&path);
                            this.image_path = Some(path);
                        }
                        this.status = t("Wallpaper.ApplySuccess");
                        this.apply_success_until = Some(std::time::Instant::now());
                        this.error = None;
                    }
                    Err(e) => {
                        this.status = t("Wallpaper.Apply");
                        this.error = Some(format!("{}\n{}", t("Wallpaper.ApplyFailed"), e));
                    }
                }
                cx.notify();
            });
            // 1.5 秒后恢复按钮文本
            smol::Timer::after(std::time::Duration::from_millis(1500)).await;
            let _ = this.update_in(cx, |this, _w, cx| {
                if !this.applying {
                    this.status = t("Wallpaper.Apply");
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent) {
        if event.keystroke.key == "escape" {
            platform::request_close_window(self.hwnd);
        }
    }
}

impl Render for WallpaperWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let viewport = window.viewport_size();
        let title = format!("{} {}", crate::state::display_title(), t("Main.Wallpaper"));
        let date_text = self
            .info
            .as_ref()
            .map(|i| wallpaper_service::format_date_display(&i.end_date))
            .unwrap_or_default();
        let copyright = self
            .info
            .as_ref()
            .map(|i| i.copyright.clone())
            .unwrap_or_default();
        let button_label = if self.applying {
            t("Wallpaper.Applying")
        } else if self.status.is_empty() {
            t("Wallpaper.Apply")
        } else {
            self.status.clone()
        };
        let can_apply = self.info.is_some() && !self.applying;

        let mut card = div()
            .id("wp-card")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .rounded(px(12.))
            .overflow_hidden()
            .border_1()
            .border_color(ui::stroke_bg(cx))
            .bg(ui::paper_bg(cx))
            .relative();
        if let Some(image) = &self.image {
            card = card.child(
                img(image.clone())
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .size_full(),
            );
        } else {
            card = card.child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(colors.muted_foreground)
                    .child(if self.loading {
                        t("Wallpaper.Applying")
                    } else {
                        String::new()
                    }),
            );
        }
        if self.loading && self.image.is_some() {
            card = card.child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().text_color(ui::hsla_u32(0xffffffff)).text_size(px(18.)).child("…")),
            );
        }
        if let Some(err) = &self.error {
            let err = err.clone();
            card = card.child(
                div()
                    .absolute()
                    .left(px(12.))
                    .right(px(12.))
                    .top(px(12.))
                    .p(px(8.))
                    .rounded(px(8.))
                    .bg(ui::hsla_u32(0x7a1f1fcc))
                    .text_color(ui::hsla_u32(0xffffffff))
                    .text_size(px(12.))
                    .child(err),
            );
        }
        // 底部信息与按钮
        card = card.child(
            div()
                .absolute()
                .left(px(0.))
                .right(px(0.))
                .bottom(px(0.))
                .flex()
                .flex_row()
                .items_end()
                .justify_between()
                .p(px(16.))
                .bg(ui::hsla_u32(0x00000099))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .flex_1()
                        .child(
                            div()
                                .text_size(px(20.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ui::hsla_u32(0xffffffff))
                                .child(date_text),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(ui::hsla_u32(0xffffffcc))
                                .child(copyright),
                        ),
                )
                .child(
                    ui::button("wp-apply", button_label, if can_apply { ui::ButtonKind::Primary } else { ui::ButtonKind::Secondary }, cx)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            if this.info.is_some() && !this.applying {
                                this.spawn_apply(window, cx);
                            }
                            cx.notify();
                        })),
                ),
        );

        div()
            .id("wallpaper-root")
            .flex()
            .flex_col()
            .size_full()
            .bg(ui::window_bg(cx))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _w, _cx| this.on_key_down(event)))
            .children(ui::frame_layer(cx))
            .child(ui::title_bar(&title, ui::TitleButtons::Full, cx))
            .child(div().flex_1().min_h(px(0.)).p(px(16.)).flex().flex_col().child(card))
    }
}
