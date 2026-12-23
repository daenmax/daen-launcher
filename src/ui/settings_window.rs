//! 设置窗口：常规 / 外观 / 数据 / 启动器 / 待办 / 随手记 / 剪贴板 / 常用工具 / 壁纸 / 关于。

use std::{cell::Cell, collections::HashMap, path::PathBuf, rc::Rc, sync::Arc, time::Duration};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::InteractiveElement as _;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::*;
use windows::Win32::Foundation::HWND;

use crate::{
    app::{spawn_geometry_watcher, WindowKind},
    i18n::{t, tf},
    models::*,
    platform,
    services::{data_ops, update_service, wallpaper_service, webnote},
    state::{AuxWindow, Host, HostEvent, SettingsPage},
    ui,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum HotkeyTarget {
    Main,
    Todo,
    Note,
    Clipboard,
    Tools,
    Wallpaper,
}

enum ConfirmKind {
    DeleteData,
    ImportData,
    Restart,
    EnableCloud(bool, String, String),
}

/// 设置页自定义下拉框的弹出状态（参照 Argus select：点击触发按钮后在浮层展开列表，
/// 选中项左侧带蓝色竖条标记，空间不足时向上翻转并自动限制在窗口内）。
struct DropdownState {
    id: String,
    options: Vec<(String, bool)>,
    anchor: Option<(f32, f32, f32, f32)>,
    on_select: Rc<dyn Fn(&mut SettingsWindow, usize, &mut Context<SettingsWindow>)>,
}

fn settings_page_icon(page: SettingsPage) -> Arc<Image> {
    let bytes: &[u8] = match page {
        SettingsPage::General => include_bytes!("../../assets/Icons/常规_64.png"),
        SettingsPage::Appearance => include_bytes!("../../assets/Icons/外观_64.png"),
        SettingsPage::Data => include_bytes!("../../assets/Icons/数据备份和导入_64.png"),
        SettingsPage::Launcher => include_bytes!("../../assets/Icons/启动器_64.png"),
        SettingsPage::Todo => include_bytes!("../../assets/Icons/待办_64.png"),
        SettingsPage::Note => include_bytes!("../../assets/Icons/随记_64.png"),
        SettingsPage::Clipboard => include_bytes!("../../assets/Icons/剪贴板_64.png"),
        SettingsPage::Tools => include_bytes!("../../assets/Icons/常用工具_64.png"),
        SettingsPage::Wallpaper => include_bytes!("../../assets/Icons/必应每日壁纸_64.png"),
        SettingsPage::About => include_bytes!("../../assets/Icons/关于_64.png"),
    };
    ui::png_image(bytes)
}

pub struct SettingsWindow {
    host: Host,
    hwnd: HWND,
    page: SettingsPage,
    focus_handle: FocusHandle,
    proxy_host: Entity<InputState>,
    proxy_port: Entity<InputState>,
    proxy_user: Entity<InputState>,
    proxy_pass: Entity<InputState>,
    proxy_status: String,
    proxy_test_ok: Option<bool>,
    custom_title: Entity<InputState>,
    todo_name: Entity<InputState>,
    todo_pwd: Entity<InputState>,
    note_name: Entity<InputState>,
    note_pwd: Entity<InputState>,
    wallpaper_dir: Entity<InputState>,
    slider_category_icon: Entity<SliderState>,
    slider_category_text: Entity<SliderState>,
    slider_sub_icon: Entity<SliderState>,
    slider_sub_text: Entity<SliderState>,
    slider_item_icon: Entity<SliderState>,
    slider_item_text: Entity<SliderState>,
    slider_h_spacing: Entity<SliderState>,
    slider_v_spacing: Entity<SliderState>,
    slider_cell_chars: Entity<SliderState>,
    sync_status: String,
    recording_hotkey: Option<HotkeyTarget>,
    message: Option<(String, String)>,
    confirm: Option<(ConfirmKind, String, String)>,
    export_checks: HashMap<String, bool>,
    delete_checks: HashMap<String, bool>,
    import_open: bool,
    import_path: String,
    import_available: Vec<String>,
    import_checks: HashMap<String, bool>,
    update_downloaded: Option<PathBuf>,
    update_downloading_path: Option<std::sync::Arc<std::sync::Mutex<Option<PathBuf>>>>,
    open_dropdown: Option<DropdownState>,
    _subs: Vec<Subscription>,
}

impl SettingsWindow {
    pub fn new(
        host: Host,
        hwnd: HWND,
        initial_page: SettingsPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        ui::install_destroy_on_close(window, cx, WindowKind::Settings);
        window.set_window_title(&format!("{} {}", crate::state::display_title(), t("Settings.Title")));
        let s = host.settings_snapshot();
        let proxy_host = ui::new_input(window, cx, &t("Settings.Proxy.HostPlaceholder"), &s.proxy_host);
        let proxy_port = ui::new_input(window, cx, &t("Settings.Proxy.PortPlaceholder"), &if s.proxy_port > 0 { s.proxy_port.to_string() } else { String::new() });
        let proxy_user = ui::new_input(window, cx, &t("Settings.Proxy.UsernamePlaceholder"), &s.proxy_username);
        let proxy_pass = cx.new(|cx| {
            let mut st = InputState::new(window, cx)
                .placeholder(t("Settings.Proxy.PasswordPlaceholder"))
                .masked(true);
            if !s.proxy_password.is_empty() {
                let value = s.proxy_password.clone();
                st.set_value(value, window, cx);
            }
            st
        });
        let custom_title = ui::new_input(window, cx, &host.inner.config.app_name, &s.custom_title);
        let todo_name = ui::new_input(window, cx, &t("Settings.TodoSync.NoteName"), &s.todo_note_name);
        let todo_pwd = cx.new(|cx| {
            let mut st = InputState::new(window, cx)
                .placeholder(t("Settings.TodoSync.NotePwd"))
                .masked(true);
            if !s.todo_note_pwd.is_empty() {
                let value = s.todo_note_pwd.clone();
                st.set_value(value, window, cx);
            }
            st
        });
        let note_name = ui::new_input(window, cx, &t("Settings.NoteSync.NoteName"), &s.note_sync_name);
        let note_pwd = cx.new(|cx| {
            let mut st = InputState::new(window, cx)
                .placeholder(t("Settings.NoteSync.NotePwd"))
                .masked(true);
            if !s.note_sync_pwd.is_empty() {
                let value = s.note_sync_pwd.clone();
                st.set_value(value, window, cx);
            }
            st
        });
        let save_dir_display = wallpaper_service::resolve_save_dir(&s).to_string_lossy().to_string();
        let wallpaper_dir = ui::new_input(window, cx, &t("Settings.WallpaperSaveDir.Sub"), &save_dir_display);
        let focus_handle = cx.focus_handle();
        let mut mk_slider = |min: f32, max: f32, step: f32, value: f32| -> Entity<SliderState> {
            cx.new(|_| {
                SliderState::new()
                    .min(min)
                    .max(max)
                    .step(step)
                    .default_value(value.clamp(min, max))
            })
        };
        let slider_category_icon = mk_slider(0.0, 48.0, 1.0, s.category_icon_size as f32);
        let slider_category_text = mk_slider(0.0, 28.0, 1.0, s.category_text_size as f32);
        let slider_sub_icon = mk_slider(0.0, 48.0, 1.0, s.sub_category_icon_size as f32);
        let slider_sub_text = mk_slider(0.0, 28.0, 1.0, s.sub_category_text_size as f32);
        let slider_item_icon = mk_slider(0.0, 96.0, 1.0, s.item_icon_size as f32);
        let slider_item_text = mk_slider(0.0, 28.0, 1.0, s.item_text_size as f32);
        let slider_h_spacing = mk_slider(0.0, 32.0, 1.0, s.item_horizontal_spacing as f32);
        let slider_v_spacing = mk_slider(0.0, 32.0, 1.0, s.item_vertical_spacing as f32);
        let slider_cell_chars = mk_slider(1.0, 30.0, 1.0, s.item_cell_text_chars as f32);
        let mut export_checks = HashMap::new();
        for (key, _) in data_ops::DATA_KEYS {
            export_checks.insert(key.to_string(), key == "config" || key == "launcher");
        }
        let mut delete_checks = HashMap::new();
        for key in data_ops::DELETE_KEYS {
            delete_checks.insert(key.to_string(), false);
        }
        let mut this = Self {
            host: host.clone(),
            hwnd,
            page: initial_page,
            focus_handle,
            proxy_host,
            proxy_port,
            proxy_user,
            proxy_pass,
            proxy_status: String::new(),
            proxy_test_ok: None,
            custom_title,
            todo_name,
            todo_pwd,
            note_name,
            note_pwd,
            wallpaper_dir,
            slider_category_icon,
            slider_category_text,
            slider_sub_icon,
            slider_sub_text,
            slider_item_icon,
            slider_item_text,
            slider_h_spacing,
            slider_v_spacing,
            slider_cell_chars,
            sync_status: String::new(),
            recording_hotkey: None,
            message: None,
            confirm: None,
            export_checks,
            delete_checks,
            import_open: false,
            import_path: String::new(),
            import_available: Vec::new(),
            import_checks: HashMap::new(),
            update_downloaded: None,
            update_downloading_path: None,
            open_dropdown: None,
            _subs: Vec::new(),
        };
        let inputs = [
            this.proxy_host.clone(),
            this.proxy_port.clone(),
            this.proxy_user.clone(),
            this.proxy_pass.clone(),
            this.custom_title.clone(),
            this.todo_name.clone(),
            this.todo_pwd.clone(),
            this.note_name.clone(),
            this.note_pwd.clone(),
            this.wallpaper_dir.clone(),
        ];
        for input in inputs {
            let sub = cx.subscribe(&input, |_this, _, _: &InputEvent, cx| cx.notify());
            this._subs.push(sub);
        }
        // 尺寸/间距滑条
        {
            let sub = cx.subscribe_in(&this.slider_category_icon, window, |this, _, event: &SliderEvent, window, cx| {
                let v = slider_event_value(event);
                let mut other = None;
                this.host.update_settings(|st| {
                    st.category_icon_size = v as f64;
                    if v <= 0.0 && st.category_text_size <= 0.0 {
                        st.category_text_size = 12.0;
                        other = Some(12.0f32);
                    }
                });
                if let Some(val) = other {
                    this.slider_category_text.update(cx, |s, cx| s.set_value(val, window, cx));
                }
                cx.notify();
            });
            this._subs.push(sub);
        }
        {
            let sub = cx.subscribe_in(&this.slider_category_text, window, |this, _, event: &SliderEvent, window, cx| {
                let v = slider_event_value(event);
                let mut other = None;
                this.host.update_settings(|st| {
                    st.category_text_size = v as f64;
                    if v <= 0.0 && st.category_icon_size <= 0.0 {
                        st.category_icon_size = 12.0;
                        other = Some(12.0f32);
                    }
                });
                if let Some(val) = other {
                    this.slider_category_icon.update(cx, |s, cx| s.set_value(val, window, cx));
                }
                cx.notify();
            });
            this._subs.push(sub);
        }
        {
            let sub = cx.subscribe_in(&this.slider_sub_icon, window, |this, _, event: &SliderEvent, window, cx| {
                let v = slider_event_value(event);
                let mut other = None;
                this.host.update_settings(|st| {
                    st.sub_category_icon_size = v as f64;
                    if v <= 0.0 && st.sub_category_text_size <= 0.0 {
                        st.sub_category_text_size = 12.0;
                        other = Some(12.0f32);
                    }
                });
                if let Some(val) = other {
                    this.slider_sub_text.update(cx, |s, cx| s.set_value(val, window, cx));
                }
                cx.notify();
            });
            this._subs.push(sub);
        }
        {
            let sub = cx.subscribe_in(&this.slider_sub_text, window, |this, _, event: &SliderEvent, window, cx| {
                let v = slider_event_value(event);
                let mut other = None;
                this.host.update_settings(|st| {
                    st.sub_category_text_size = v as f64;
                    if v <= 0.0 && st.sub_category_icon_size <= 0.0 {
                        st.sub_category_icon_size = 12.0;
                        other = Some(12.0f32);
                    }
                });
                if let Some(val) = other {
                    this.slider_sub_icon.update(cx, |s, cx| s.set_value(val, window, cx));
                }
                cx.notify();
            });
            this._subs.push(sub);
        }
        {
            let sub = cx.subscribe_in(&this.slider_item_icon, window, |this, _, event: &SliderEvent, window, cx| {
                let v = slider_event_value(event);
                let mut other = None;
                this.host.update_settings(|st| {
                    st.item_icon_size = v as f64;
                    if v <= 0.0 && st.item_text_size <= 0.0 {
                        st.item_text_size = 12.0;
                        other = Some(12.0f32);
                    }
                });
                if let Some(val) = other {
                    this.slider_item_text.update(cx, |s, cx| s.set_value(val, window, cx));
                }
                cx.notify();
            });
            this._subs.push(sub);
        }
        {
            let sub = cx.subscribe_in(&this.slider_item_text, window, |this, _, event: &SliderEvent, window, cx| {
                let v = slider_event_value(event);
                let mut other = None;
                this.host.update_settings(|st| {
                    st.item_text_size = v as f64;
                    if v <= 0.0 && st.item_icon_size <= 0.0 {
                        st.item_icon_size = 12.0;
                        other = Some(12.0f32);
                    }
                });
                if let Some(val) = other {
                    this.slider_item_icon.update(cx, |s, cx| s.set_value(val, window, cx));
                }
                cx.notify();
            });
            this._subs.push(sub);
        }
        for (slider, field) in [
            (this.slider_h_spacing.clone(), 0usize),
            (this.slider_v_spacing.clone(), 1),
            (this.slider_cell_chars.clone(), 2),
        ] {
            let sub = cx.subscribe_in(&slider, window, move |this, _, event: &SliderEvent, _window, cx| {
                let v = slider_event_value(event) as f64;
                this.host.update_settings(|st| match field {
                    0 => st.item_horizontal_spacing = v,
                    1 => st.item_vertical_spacing = v,
                    _ => st.item_cell_text_chars = v,
                });
                cx.notify();
            });
            this._subs.push(sub);
        }
        ui::apply_theme_and_backdrop(window, cx);
        let rx = host.subscribe();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                if this
                    .update_in(cx, |this, window, cx| this.on_host_event(event, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        spawn_geometry_watcher(WindowKind::Settings, hwnd, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            smol::Timer::after(std::time::Duration::from_millis(60)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                window.focus(&this.focus_handle, cx);
            });
        })
        .detach();
        this
    }

    pub fn set_page(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        self.page = page;
        self.message = None;
        self.open_dropdown = None;
        cx.notify();
    }

    fn on_host_event(&mut self, event: HostEvent, window: &mut Window, cx: &mut Context<Self>) {
        match &event {
            HostEvent::SettingsChanged | HostEvent::LanguageChanged => {
                ui::apply_theme_and_backdrop(window, cx);
            }
            HostEvent::UpdateDownloaded(path) => {
                self.update_downloaded = Some(PathBuf::from(path));
            }
            HostEvent::UpdateStateChanged => {}
            _ => {}
        }
        cx.notify();
    }

    fn title(&self) -> String {
        format!("{} {}", crate::state::display_title(), t("Settings.Title"))
    }

    fn apply_autostart_now(&self) {
        self.host.apply_autostart();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if let Some(target) = self.recording_hotkey {
            if matches!(key, "control" | "shift" | "alt" | "platform" | "ctrl" | "win" | "escape") {
                if key == "escape" {
                    self.recording_hotkey = None;
                    cx.notify();
                }
                return;
            }
            let Some(vk) = key_to_vk(key) else { self.recording_hotkey = None; cx.notify(); return; };
            let mods = event.keystroke.modifiers;
            let mut modifier_bits = 0i32;
            let mut parts: Vec<String> = Vec::new();
            if mods.control {
                modifier_bits |= 2;
                parts.push("Ctrl".into());
            }
            if mods.alt {
                modifier_bits |= 1;
                parts.push("Alt".into());
            }
            if mods.shift {
                modifier_bits |= 4;
                parts.push("Shift".into());
            }
            if mods.platform {
                modifier_bits |= 8;
                parts.push("Super".into());
            }
            let display_key = key_display(key);
            let text = if parts.is_empty() {
                display_key.clone()
            } else {
                format!("{}+{}", parts.join("+"), display_key)
            };
            if modifier_bits == 0 {
                modifier_bits = 1;
            }
            self.host.update_settings(|s| match target {
                HotkeyTarget::Main => {
                    s.hotkey_modifiers = modifier_bits;
                    s.hotkey_virtual_key = vk;
                    s.hotkey_text = text;
                    s.trigger_hotkey = true;
                }
                HotkeyTarget::Todo => {
                    s.todo_hotkey_modifiers = modifier_bits;
                    s.todo_hotkey_virtual_key = vk;
                    s.todo_hotkey_text = text;
                    s.todo_trigger_hotkey = true;
                }
                HotkeyTarget::Note => {
                    s.note_hotkey_modifiers = modifier_bits;
                    s.note_hotkey_virtual_key = vk;
                    s.note_hotkey_text = text;
                    s.note_trigger_hotkey = true;
                }
                HotkeyTarget::Clipboard => {
                    s.clipboard_hotkey_modifiers = modifier_bits;
                    s.clipboard_hotkey_virtual_key = vk;
                    s.clipboard_hotkey_text = text;
                    s.clipboard_trigger_hotkey = true;
                }
                HotkeyTarget::Tools => {
                    s.tools_hotkey_modifiers = modifier_bits;
                    s.tools_hotkey_virtual_key = vk;
                    s.tools_hotkey_text = text;
                    s.tools_trigger_hotkey = true;
                }
                HotkeyTarget::Wallpaper => {
                    s.wallpaper_hotkey_modifiers = modifier_bits;
                    s.wallpaper_hotkey_virtual_key = vk;
                    s.wallpaper_hotkey_text = text;
                    s.wallpaper_trigger_hotkey = true;
                }
            });
            platform::tray::reload();
            self.recording_hotkey = None;
            cx.notify();
            return;
        }
        if key == "escape" {
            if self.open_dropdown.is_some() {
                self.open_dropdown = None;
                cx.notify();
            } else if self.confirm.is_some() {
                self.confirm = None;
                cx.notify();
            } else if self.import_open {
                self.import_open = false;
                cx.notify();
            } else if self.message.is_some() {
                self.message = None;
                cx.notify();
            } else {
                platform::request_close_window(self.hwnd);
            }
        }
    }

    fn card(&self, title_key: &str, sub_key: &str, content: impl IntoElement, cx: &Context<Self>) -> Div {
        let colors = cx.theme().colors;
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(14.))
            .mb(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(ui::stroke_bg(cx))
            .bg(ui::layer_bg(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t(title_key)),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(ui::text_muted(cx))
                            .child(t(sub_key)),
                    ),
            )
            .child(content)
    }

    /// Argus 风格开关（40×20，圆角轨道 + 12px 圆形滑块），选中为强调蓝。
    fn checkbox_el(
        &self,
        id: String,
        label: String,
        checked: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let accent = ui::accent_color(cx);
        let on_accent = ui::on_accent(cx);
        let track_off = ui::window_bg(cx);
        let border_off = ui::stroke_strong_bg(cx);
        let knob_off = ui::text_muted(cx);
        div()
            .id(id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.))
            .py(px(3.))
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .w(px(40.))
                    .h(px(20.))
                    .flex_shrink_0()
                    .rounded_full()
                    .border_1()
                    .border_color(if checked { accent } else { border_off })
                    .bg(if checked { accent } else { track_off })
                    .child(
                        div()
                            .absolute()
                            .top(px(3.))
                            .left(px(if checked { 23. } else { 3. }))
                            .size(px(12.))
                            .rounded_full()
                            .bg(if checked { on_accent } else { knob_off }),
                    ),
            )
            .child(div().text_size(px(13.)).child(label))
    }

    /// Argus 风格多选复选框（18×18 圆角方框，选中蓝底白勾），用于导出/导入/删除清单。
    fn checkbox_list_el(
        &self,
        id: String,
        label: String,
        checked: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let accent = ui::accent_color(cx);
        let on_accent = ui::on_accent(cx);
        let border = if checked { accent } else { ui::stroke_strong_bg(cx) };
        let bg = if checked { accent } else { ui::control_bg(cx) };
        div()
            .id(id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .px(px(2.))
            .py(px(3.))
            .rounded(px(4.))
            .cursor_pointer()
            .hover(move |st| st.bg(ui::hover_bg(cx)))
            .child(
                div()
                    .size(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(border)
                    .bg(bg)
                    .text_size(px(12.))
                    .text_color(on_accent)
                    .child(if checked { "✓" } else { "" }),
            )
            .child(div().text_size(px(13.)).child(label))
    }

    /// Argus 风格下拉框（ComboBox）：显示当前选项 + 右侧 ChevronDown，
    /// 点击后在窗口浮层展开完整选项列表（而非把下拉框改成复选框/芯片）。
    fn options_row(
        id_prefix: &str,
        options: Vec<(String, bool)>,
        on_select: impl Fn(&mut SettingsWindow, usize, &mut Context<SettingsWindow>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = options
            .iter()
            .find(|(_, sel)| *sel)
            .map(|(label, _)| label.clone())
            .unwrap_or_default();
        let id = id_prefix.to_string();
        let anchor_cell: Rc<Cell<Option<(f32, f32, f32, f32)>>> = Rc::new(Cell::new(None));
        let anchor_canvas = anchor_cell.clone();
        let on_select: Rc<dyn Fn(&mut SettingsWindow, usize, &mut Context<SettingsWindow>)> =
            Rc::new(on_select);
        let on_select_click = on_select.clone();
        let options_click = options.clone();
        let id_click = id.clone();
        let text = cx.theme().colors.foreground;
        let muted = ui::text_muted(cx);
        let bg = ui::control_bg(cx);
        let border = ui::stroke_strong_bg(cx);
        let hover = ui::hover_bg(cx);
        let hover_border = ui::stroke_strong_bg(cx);
        div()
            .id(format!("select-{}", id))
            .relative()
            .flex()
            .flex_row()
            .items_center()
            .h(px(32.))
            .min_w(px(180.))
            .px(px(11.))
            .pr(px(8.))
            .gap(px(8.))
            .rounded(px(4.))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(text)
            .text_size(px(13.))
            .self_start()
            .cursor_pointer()
            .hover(move |st| st.bg(hover).border_color(hover_border))
            .child(div().flex_1().min_w(px(0.)).truncate().child(selected))
            .child(Icon::new(IconName::ChevronDown).small().text_color(muted))
            .child(
                canvas(
                    move |bounds, _, _| {
                        anchor_canvas.set(Some((
                            f32::from(bounds.left()),
                            f32::from(bounds.top()),
                            f32::from(bounds.size.width),
                            f32::from(bounds.size.height),
                        )));
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                if this.open_dropdown.as_ref().is_some_and(|d| d.id == id_click) {
                    this.open_dropdown = None;
                } else {
                    this.open_dropdown = Some(DropdownState {
                        id: id_click.clone(),
                        options: options_click.clone(),
                        anchor: anchor_cell.get(),
                        on_select: on_select_click.clone(),
                    });
                }
                cx.notify();
            }))
            .into_any_element()
    }

    fn stepper(
        &self,
        id: &str,
        value: f64,
        min: f64,
        max: f64,
        step: f64,
        suffix: &str,
        on_change: impl Fn(&mut SettingsWindow, f64, &mut Context<SettingsWindow>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors;
        let on_change = std::rc::Rc::new(on_change);
        let display = format!("{}{}", value.round() as i64, suffix);
        let cb_dec = on_change.clone();
        let cb_inc = on_change;
        let v_dec = (value - step).clamp(min, max);
        let v_inc = (value + step).clamp(min, max);
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.))
            .child(
                div()
                    .id(format!("{}-dec", id))
                    .w(px(24.))
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(colors.border)
                    .cursor_pointer()
                    .hover(|s| s.bg(colors.list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| cb_dec(this, v_dec, cx)))
                    .child("−"),
            )
            .child(div().w(px(56.)).text_size(px(13.)).text_align(TextAlign::Center).child(display))
            .child(
                div()
                    .id(format!("{}-inc", id))
                    .w(px(24.))
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(colors.border)
                    .cursor_pointer()
                    .hover(|s| s.bg(colors.list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| cb_inc(this, v_inc, cx)))
                    .child("+"),
            )
            .into_any_element()
    }

    fn render_page(&self, cx: &mut Context<Self>) -> AnyElement {
        match self.page {
            SettingsPage::General => self.render_general(cx),
            SettingsPage::Appearance => self.render_appearance(cx),
            SettingsPage::Data => self.render_data(cx),
            SettingsPage::Launcher => self.render_launcher(cx),
            SettingsPage::Todo => self.render_todo(cx),
            SettingsPage::Note => self.render_note(cx),
            SettingsPage::Clipboard => self.render_clipboard(cx),
            SettingsPage::Tools => self.render_tools(cx),
            SettingsPage::Wallpaper => self.render_wallpaper(cx),
            SettingsPage::About => self.render_about(cx),
        }
    }

    fn render_general(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = self.host.settings_snapshot();
        let colors = cx.theme().colors;
        let languages = crate::i18n::available_languages();
        let lang_options: Vec<(String, bool)> = languages
            .iter()
            .map(|l| (l.clone(), l == &s.language))
            .collect();
        let lang_row = Self::options_row(
            "language",
            lang_options,
            |this, idx, cx| {
                let langs = crate::i18n::available_languages();
                if let Some(name) = langs.get(idx) {
                    let name = name.clone();
                    this.host.set_language(&name);
                    cx.notify();
                }
            },
            cx,
        );
        let autostart_mode = Self::options_row(
            "autostart-mode",
            vec![
                (t("Settings.AutoStart.Registry"), s.auto_start_mode == AutoStartMode::Registry),
                (t("Settings.AutoStart.StartupFolder"), s.auto_start_mode == AutoStartMode::StartupFolder),
            ],
            |this, idx, cx| {
                this.host.update_settings(|st| {
                    st.auto_start_mode = if idx == 0 { AutoStartMode::Registry } else { AutoStartMode::StartupFolder };
                });
                this.apply_autostart_now();
                cx.notify();
            },
            cx,
        );
        let start_beh = Self::options_row(
            "start-beh",
            vec![(t("Settings.StartBehavior.Show"), s.start_behavior == StartBehavior::Show), (t("Settings.StartBehavior.Hide"), s.start_behavior == StartBehavior::Hide)],
            |this, idx, cx| {
                this.host.update_settings(|st| st.start_behavior = if idx == 0 { StartBehavior::Show } else { StartBehavior::Hide });
                cx.notify();
            },
            cx,
        );
        let proxy_mode = Self::options_row(
            "proxy-mode",
            vec![
                (t("Settings.Proxy.ModeNone"), s.proxy_mode == ProxyMode::None),
                (t("Settings.Proxy.ModeSystem"), s.proxy_mode == ProxyMode::System),
                (t("Settings.Proxy.ModeHttp"), s.proxy_mode == ProxyMode::Http),
                (t("Settings.Proxy.ModeSocks5"), s.proxy_mode == ProxyMode::Socks5),
            ],
            |this, idx, cx| {
                let mode = match idx { 0 => ProxyMode::None, 1 => ProxyMode::System, 2 => ProxyMode::Http, _ => ProxyMode::Socks5 };
                this.host.update_settings(|st| st.proxy_mode = mode);
                cx.notify();
            },
            cx,
        );
        let show_proxy_fields = matches!(s.proxy_mode, ProxyMode::Http | ProxyMode::Socks5);
        let proxy_fields = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .when(show_proxy_fields, |d| {
                d.child(
                    div().flex().flex_row().gap(px(6.))
                        .child(div().w(px(110.)).child(ui::text_label(t("Settings.Proxy.Host"), 13.0, 0.8, cx)))
                        .child(div().flex_1().child(Input::new(&self.proxy_host))),
                )
                .child(
                    div().flex().flex_row().gap(px(6.))
                        .child(div().w(px(110.)).child(ui::text_label(t("Settings.Proxy.Port"), 13.0, 0.8, cx)))
                        .child(div().w(px(120.)).child(Input::new(&self.proxy_port)))
                        .child(div().w(px(90.)).child(ui::text_label(t("Settings.Proxy.Username"), 13.0, 0.8, cx)))
                        .child(div().flex_1().child(Input::new(&self.proxy_user))),
                )
                .child(
                    div().flex().flex_row().gap(px(6.))
                        .child(div().w(px(110.)).child(ui::text_label(t("Settings.Proxy.Password"), 13.0, 0.8, cx)))
                        .child(div().flex_1().child(Input::new(&self.proxy_pass).mask_toggle())),
                )
            });
        let proxy_actions = div()
            .flex()
            .flex_row()
            .gap(px(8.))
            .child(
                ui::button("proxy-test", t("Settings.Proxy.Test"), ui::ButtonKind::Secondary, cx)
                    .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                        let host = this.host.settings_snapshot();
                        let mode = host.proxy_mode;
                        let host_text = this.proxy_host.read(cx).value().trim().to_string();
                        let port: i32 = this.proxy_port.read(cx).value().trim().parse().unwrap_or(0);
                        let user = this.proxy_user.read(cx).value().to_string();
                        let pass = this.proxy_pass.read(cx).value().to_string();
                        if matches!(mode, ProxyMode::Http | ProxyMode::Socks5)
                            && (host_text.is_empty() || !(1..=65535).contains(&port))
                        {
                            this.proxy_status = t("Settings.Proxy.HostInvalid");
                            this.proxy_test_ok = Some(false);
                            cx.notify();
                            return;
                        }
                        this.proxy_status = t("Settings.Proxy.Testing");
                        this.proxy_test_ok = None;
                        cx.notify();
                        let result = crate::services::proxy::test_proxy(mode, &host_text, port, &user, &pass);
                        match result {
                            Ok(()) => {
                                this.proxy_status = t("Settings.Proxy.TestOk");
                                this.proxy_test_ok = Some(true);
                            }
                            Err(e) => {
                                this.proxy_status = tf("Settings.Proxy.TestFailed", &[&e]);
                                this.proxy_test_ok = Some(false);
                            }
                        }
                        cx.notify();
                    })),
            )
            .child(
                ui::button("proxy-save", t("Settings.Proxy.Save"), ui::ButtonKind::Primary, cx)
                    .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                        let host_text = this.proxy_host.read(cx).value().trim().to_string();
                        let port: i32 = this.proxy_port.read(cx).value().trim().parse().unwrap_or(0);
                        let user = this.proxy_user.read(cx).value().trim().to_string();
                        let pass = this.proxy_pass.read(cx).value().to_string();
                        this.host.update_settings(|st| {
                            st.proxy_host = host_text;
                            st.proxy_port = port;
                            st.proxy_username = user;
                            st.proxy_password = pass;
                        });
                        this.proxy_status = t("Settings.Proxy.Saved");
                        this.proxy_test_ok = Some(true);
                        cx.notify();
                    })),
            );
        let aux = self.render_auxiliary_config(cx);
        let mut page = div().flex().flex_col().gap(px(2.));
        page = page
            .child(self.card("Settings.Language", "Settings.Language.Sub", lang_row, cx))
            .child(self.card(
                "Settings.AutoStart",
                "Settings.AutoStart.Sub",
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(self.checkbox_el("autostart-enable".into(), t("Settings.AutoStart.Enable"), s.auto_start, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                        let new_val = !this.host.settings_snapshot().auto_start;
                        this.host.update_settings(|st| st.auto_start = new_val);
                        this.apply_autostart_now();
                        cx.notify();
                    })))
                    .child(autostart_mode),
                cx,
            ))
            .child(self.card(
                "Settings.StartBehavior",
                "Settings.StartBehavior.Sub",
                start_beh,
                cx,
            ))
            .child(self.card(
                "Settings.Proxy",
                "Settings.Proxy.Sub",
                div().flex().flex_col().gap(px(6.))
                    .child(proxy_mode)
                    .child(proxy_fields)
                    .child(proxy_actions)
                    .when(!self.proxy_status.is_empty(), |d| {
                        let col = if self.proxy_test_ok == Some(false) { ui::hsla_u32(0xff6b6bff) } else { colors.foreground };
                        d.child(div().text_size(px(12.)).text_color(col).child(self.proxy_status.clone()))
                    }),
                cx,
            ))
            .child(self.card(
                "Settings.Update",
                "Settings.Update.Sub",
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(self.checkbox_el("update-autocheck".into(), t("Settings.Update.AutoCheck"), s.auto_check_update, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                        let v = !this.host.settings_snapshot().auto_check_update;
                        this.host.update_settings(|st| st.auto_check_update = v);
                        cx.notify();
                    })))
                    .child(self.checkbox_el("update-autodownload".into(), t("Settings.Update.AutoDownload"), s.auto_download_update, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                        let v = !this.host.settings_snapshot().auto_download_update;
                        this.host.update_settings(|st| st.auto_download_update = v);
                        cx.notify();
                    })))
                    .child(ui::text_label(t("Settings.Update.Channel"), 13.0, 0.8, cx))
                    .child(Self::options_row(
                        "update-channel",
                        vec![
                            (t("Settings.Update.Channel.Raw"), s.update_channel == UpdateChannel::GitHubRaw),
                            (t("Settings.Update.Channel.Proxy"), s.update_channel == UpdateChannel::GitHubProxy),
                        ],
                        |this, idx, cx| {
                            this.host.update_settings(|st| st.update_channel = if idx == 0 { UpdateChannel::GitHubRaw } else { UpdateChannel::GitHubProxy });
                            cx.notify();
                        },
                        cx,
                    )),
                cx,
            ))
            .child(self.card("Settings.Auxiliary", "Settings.Auxiliary.Sub", aux, cx));
        page.into_any_element()
    }

    fn render_auxiliary_config(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = self.host.settings_snapshot();
        let colors = cx.theme().colors;
        let mut col = div().flex().flex_col().gap(px(4.));
        col = col.child(div().text_size(px(12.)).text_color(colors.muted_foreground).child(t("Settings.Auxiliary.MaxHint")));
        // 已显示的功能按保存顺序在前，其余按注册顺序
        let mut ordered: Vec<&AuxiliaryFeature> = Vec::new();
        for id in &s.auxiliary_visible {
            if let Some(f) = AUXILIARY_FEATURES.iter().find(|f| f.id == id.as_str()) {
                ordered.push(f);
            }
        }
        for f in &AUXILIARY_FEATURES {
            if !ordered.iter().any(|o| o.id == f.id) {
                ordered.push(f);
            }
        }
        for (idx, feature) in ordered.iter().enumerate() {
            let visible_pos = s.auxiliary_visible.iter().position(|id| id == feature.id);
            let checked = visible_pos.is_some();
            let fid = feature.id.to_string();
            let name = t(feature.name_key);
            let mut row = div()
                .id(format!("aux-row-{}", feature.id))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .px(px(4.))
                .py(px(3.))
                .child(
                    self.checkbox_el(
                        format!("aux-check-{}", feature.id),
                        name,
                        checked,
                        cx,
                    )
                    .on_click(cx.listener({
                        let fid = fid.clone();
                        move |this, _: &ClickEvent, _w, cx| {
                            let mut st = this.host.settings_snapshot();
                            if let Some(pos) = st.auxiliary_visible.iter().position(|x| x == &fid) {
                                st.auxiliary_visible.remove(pos);
                            } else {
                                if st.auxiliary_visible.len() >= AUXILIARY_MAX_VISIBLE {
                                    this.message = Some((t("Dialog.Info"), t("Settings.Auxiliary.MaxReached")));
                                    cx.notify();
                                    return;
                                }
                                st.auxiliary_visible.push(fid.clone());
                            }
                            let list = st.auxiliary_visible.clone();
                            this.host.update_settings(|s| s.auxiliary_visible = list);
                            cx.notify();
                        }
                    })),
                );
            if let Some(pos) = visible_pos {
                let fid_up = fid.clone();
                let fid_down = fid.clone();
                let up_disabled = pos == 0;
                let down_disabled = pos + 1 >= s.auxiliary_visible.len();
                row = row
                    .child(
                        div()
                            .id(format!("aux-up-{}", feature.id))
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(colors.border)
                            .cursor_pointer()
                            .when(!up_disabled, |d| d.hover(|s| s.bg(colors.list_hover)))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                if up_disabled {
                                    return;
                                }
                                let mut st = this.host.settings_snapshot();
                                if let Some(p) = st.auxiliary_visible.iter().position(|x| x == &fid_up) {
                                    if p > 0 {
                                        st.auxiliary_visible.swap(p - 1, p);
                                    }
                                }
                                let list = st.auxiliary_visible.clone();
                                this.host.update_settings(|s| s.auxiliary_visible = list);
                                cx.notify();
                            }))
                            .child("↑"),
                    )
                    .child(
                        div()
                            .id(format!("aux-down-{}", feature.id))
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(colors.border)
                            .cursor_pointer()
                            .when(!down_disabled, |d| d.hover(|s| s.bg(colors.list_hover)))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                if down_disabled {
                                    return;
                                }
                                let mut st = this.host.settings_snapshot();
                                if let Some(p) = st.auxiliary_visible.iter().position(|x| x == &fid_down) {
                                    if p + 1 < st.auxiliary_visible.len() {
                                        st.auxiliary_visible.swap(p, p + 1);
                                    }
                                }
                                let list = st.auxiliary_visible.clone();
                                this.host.update_settings(|s| s.auxiliary_visible = list);
                                cx.notify();
                            }))
                            .child("↓"),
                    );
            }
            let _ = idx;
            col = col.child(row);
        }
        col.into_any_element()
    }

    fn render_appearance(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = self.host.settings_snapshot();
        let theme_row = Self::options_row(
            "theme",
            vec![
                (t("Settings.Theme.System"), s.theme == ThemeMode::System),
                (t("Settings.Theme.Light"), s.theme == ThemeMode::Light),
                (t("Settings.Theme.Dark"), s.theme == ThemeMode::Dark),
            ],
            |this, idx, cx| {
                this.host.update_settings(|st| st.theme = match idx { 0 => ThemeMode::System, 1 => ThemeMode::Light, _ => ThemeMode::Dark });
                cx.notify();
            },
            cx,
        );
        let backdrop_row = Self::options_row(
            "backdrop",
            vec![
                (t("Settings.Backdrop.Mica"), s.backdrop == BackdropKind::Mica),
                (t("Settings.Backdrop.MicaAlt"), s.backdrop == BackdropKind::MicaAlt),
                (t("Settings.Backdrop.Acrylic"), s.backdrop == BackdropKind::Acrylic),
                (t("Settings.Backdrop.Solid"), s.backdrop == BackdropKind::Solid),
            ],
            |this, idx, cx| {
                let material = match idx {
                    0 => BackdropKind::Mica,
                    1 => BackdropKind::MicaAlt,
                    2 => BackdropKind::Acrylic,
                    _ => BackdropKind::Solid,
                };
                this.host.update_settings(|st| st.backdrop = material);
                cx.notify();
            },
            cx,
        );
        let title_row = div()
            .flex()
            .flex_row()
            .gap(px(8.))
            .items_center()
            .child(div().flex_1().child(Input::new(&self.custom_title)))
            .child(ui::button("custom-title-ok", t("Dialog.Ok"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                let value = this.custom_title.read(cx).value().to_string();
                this.host.update_settings(|st| st.custom_title = value);
                crate::platform::tray::reload();
                cx.notify();
            })));
        div()
            .flex()
            .flex_col()
            .child(self.card("Settings.Theme", "Settings.Theme.Sub", theme_row, cx))
            .child(self.card("Settings.Backdrop", "Settings.Backdrop.Sub", backdrop_row, cx))
            .child(self.card("Settings.CustomTitle", "Settings.CustomTitle.Sub", title_row, cx))
            .into_any_element()
    }

    fn render_data(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let root = crate::store::data_root().to_string_lossy().to_string();
        let open_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().text_size(px(12.)).text_color(colors.muted_foreground).child(root))
            .child(ui::button("open-data-dir", t("Data.OpenFolder.Button"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                platform::open_folder(&crate::store::data_root().to_string_lossy());
                cx.notify();
            })));
        let export_items = [
            ("config", "Data.Item.Config"),
            ("launcher", "Data.Item.Launcher"),
            ("todo", "Data.Item.Todo"),
            ("note", "Data.Item.Note"),
            ("clipboard", "Data.Item.Clipboard"),
            ("wallpaper", "Data.Item.Wallpaper"),
            ("tools", "Data.Item.Tools"),
        ];
        let mut export_col = div().flex().flex_col().gap(px(4.));
        for (key, label_key) in export_items {
            let checked = *self.export_checks.get(key).unwrap_or(&false);
            let key = key.to_string();
            export_col = export_col.child(
                self.checkbox_list_el(format!("export-{}", key), t(label_key), checked, cx)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        let entry = this.export_checks.entry(key.clone()).or_insert(false);
                        *entry = !*entry;
                        cx.notify();
                    })),
            );
        }
        export_col = export_col.child(
            div().flex().flex_row().gap(px(8.)).child(
                ui::button("data-export", t("Data.Export.Button"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                    let selected: Vec<String> = this.export_checks.iter().filter(|(_, v)| **v).map(|(k, _)| k.clone()).collect();
                    if selected.is_empty() {
                        this.message = Some((t("Dialog.Info"), t("Data.NoSelection")));
                        cx.notify();
                        return;
                    }
                    let default_name = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
                    let Some(path) = platform::pick_save_file(&default_name, "zip") else { return };
                    let result = data_ops::export_data(&path, &selected);
                    match result {
                        Ok(()) => this.message = Some((t("Dialog.Info"), t("Data.Export.Done"))),
                        Err(e) => this.message = Some((t("Dialog.Error"), format!("{}\n{}", t("Data.Export.Failed"), e))),
                    }
                    cx.notify();
                })),
            ),
        );
        let mut import_col = div().flex().flex_col().gap(px(4.));
        import_col = import_col.child(
            div().flex().flex_row().gap(px(8.)).child(
                ui::button("data-import", t("Data.Import.Button"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                    let Some(path) = platform::pick_open_file(Some("zip")) else { return };
                    match data_ops::analyze_zip(&path) {
                        Ok(keys) => {
                            this.import_path = path;
                            this.import_available = keys.clone();
                            this.import_checks = keys.iter().map(|k| (k.clone(), true)).collect();
                            this.import_open = true;
                        }
                        Err(_) => {
                            this.message = Some((t("Dialog.Error"), t("Data.Import.InvalidZip")));
                        }
                    }
                    cx.notify();
                })),
            ),
        );
        if self.import_open {
            let mut checks = div().flex().flex_col().gap(px(4.)).mt(px(6.));
            for key in self.import_available.clone() {
                let checked = *self.import_checks.get(&key).unwrap_or(&false);
                let label = match key.as_str() {
                    "config" => t("Data.Item.Config"),
                    "launcher" => t("Data.Item.Launcher"),
                    "todo" => t("Data.Item.Todo"),
                    "note" => t("Data.Item.Note"),
                    "clipboard" => t("Data.Item.Clipboard"),
                    "wallpaper" => t("Data.Item.Wallpaper"),
                    "tools" => t("Data.Item.Tools"),
                    _ => key.clone(),
                };
                let k = key.clone();
                checks = checks.child(
                    self.checkbox_list_el(format!("import-{}", key), label, checked, cx)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            let entry = this.import_checks.entry(k.clone()).or_insert(false);
                            *entry = !*entry;
                            cx.notify();
                        })),
                );
            }
            import_col = import_col.child(checks).child(
                div().flex().flex_row().gap(px(8.)).child(
                    ui::button("import-confirm", t("Data.Import.Button"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                        let selected: Vec<String> = this.import_checks.iter().filter(|(_, v)| **v).map(|(k, _)| k.clone()).collect();
                        if selected.is_empty() {
                            this.import_open = false;
                            cx.notify();
                            return;
                        }
                        let path = this.import_path.clone();
                        match data_ops::import_data(&path, &selected) {
                            Ok(()) => {
                                this.import_open = false;
                                this.host.reload_all_after_import();
                                this.message = Some((t("Dialog.Info"), t("Data.Import.Done")));
                            }
                            Err(e) => {
                                this.import_open = false;
                                this.message = Some((t("Dialog.Error"), format!("{}\n{}", t("Data.Import.Failed"), e)));
                            }
                        }
                        cx.notify();
                    })),
                ),
            );
        }
        let delete_items = [
            ("config", "Data.Item.Config"),
            ("launcher", "Data.Item.Launcher"),
            ("todo", "Data.Item.Todo"),
            ("note", "Data.Item.Note"),
            ("clipboard", "Data.Item.Clipboard"),
            ("wallpaper", "Data.Item.Wallpaper"),
        ];
        let mut delete_col = div().flex().flex_col().gap(px(4.));
        for (key, label_key) in delete_items {
            let checked = *self.delete_checks.get(key).unwrap_or(&false);
            let key = key.to_string();
            delete_col = delete_col.child(
                self.checkbox_list_el(format!("delete-{}", key), t(label_key), checked, cx)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        let entry = this.delete_checks.entry(key.clone()).or_insert(false);
                        *entry = !*entry;
                        cx.notify();
                    })),
            );
        }
        delete_col = delete_col.child(
            div().flex().flex_row().gap(px(8.)).child(
                ui::button("data-delete", t("Data.Delete.Button"), ui::ButtonKind::Danger, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                    let selected: Vec<String> = this.delete_checks.iter().filter(|(_, v)| **v).map(|(k, _)| k.clone()).collect();
                    if selected.is_empty() {
                        this.message = Some((t("Dialog.Info"), t("Data.NoSelection")));
                        cx.notify();
                        return;
                    }
                    this.confirm = Some((
                        ConfirmKind::DeleteData,
                        t("Data.Delete.ConfirmTitle"),
                        t("Data.Delete.ConfirmContent"),
                    ));
                    cx.notify();
                })),
            ),
        );
        div()
            .flex()
            .flex_col()
            .child(self.card("Data.OpenFolder", "Data.OpenFolder.Sub", open_row, cx))
            .child(self.card("Data.Export", "Data.Export.Sub", export_col, cx))
            .child(self.card("Data.Import", "Data.Import.Sub", import_col, cx))
            .child(self.card("Data.Delete", "Data.Delete.Sub", delete_col, cx))
            .into_any_element()
    }

    fn hotkey_box(&self, label: &str, text: &str, target: HotkeyTarget, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let recording = self.recording_hotkey == Some(target);
        let display = if recording {
            t("Settings.Trigger.HotkeyRecording")
        } else {
            text.to_string()
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .child(ui::text_label(label, 13.0, 0.85, cx))
            .child(
                div()
                    .id(format!("hotkey-box-{:?}", target as u8))
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if recording { colors.primary } else { colors.border })
                    .bg(colors.background)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.recording_hotkey = Some(target);
                        cx.notify();
                    }))
                    .child(display),
            )
            .into_any_element()
    }

    fn render_launcher(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = self.host.settings_snapshot();
        let colors = cx.theme().colors;
        let cat_icon_pos = Self::options_row(
            "cat-icon-pos",
            vec![
                (t("Settings.CategoryIconPosition.Left"), s.category_icon_position == CategoryIconPosition::Left),
                (t("Settings.CategoryIconPosition.Right"), s.category_icon_position == CategoryIconPosition::Right),
            ],
            |this, idx, cx| {
                this.host.update_settings(|st| st.category_icon_position = if idx == 0 { CategoryIconPosition::Left } else { CategoryIconPosition::Right });
                cx.notify();
            },
            cx,
        );
        let cat_align = Self::options_row(
            "cat-align",
            vec![
                (t("Settings.CategoryAlignment.Left"), s.category_alignment == ItemHorizontalAlignment::Left),
                (t("Settings.CategoryAlignment.Center"), s.category_alignment == ItemHorizontalAlignment::Center),
                (t("Settings.CategoryAlignment.Right"), s.category_alignment == ItemHorizontalAlignment::Right),
            ],
            |this, idx, cx| {
                this.host.update_settings(|st| st.category_alignment = align_from_idx(idx));
                cx.notify();
            },
            cx,
        );
        let sub_style = Self::options_row(
            "sub-style",
            vec![
                (t("Settings.SubCategoryStyle.Tab"), s.sub_category_style == SubCategoryStyle::Tab),
                (t("Settings.SubCategoryStyle.Card"), s.sub_category_style == SubCategoryStyle::Card),
            ],
            |this, idx, cx| {
                this.host.update_settings(|st| st.sub_category_style = if idx == 0 { SubCategoryStyle::Tab } else { SubCategoryStyle::Card });
                cx.notify();
            },
            cx,
        );
        let tab_visual = if s.sub_category_style == SubCategoryStyle::Tab {
            Some(Self::options_row(
                "tab-visual",
                vec![
                    (t("Settings.TabVisual.Classic"), s.sub_category_tab_visual == SubCategoryTabVisualStyle::Classic),
                    (t("Settings.TabVisual.Highlight"), s.sub_category_tab_visual == SubCategoryTabVisualStyle::Highlight),
                ],
                |this, idx, cx| {
                    this.host.update_settings(|st| st.sub_category_tab_visual = if idx == 0 { SubCategoryTabVisualStyle::Classic } else { SubCategoryTabVisualStyle::Highlight });
                    cx.notify();
                },
                cx,
            ))
        } else {
            None
        };
        let triggers = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(self.checkbox_el("trig-side".into(), t("Settings.Trigger.SideButton"), s.trigger_side_button, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                let v = !this.host.settings_snapshot().trigger_side_button;
                this.host.update_settings(|st| st.trigger_side_button = v);
                platform::tray::reload();
                cx.notify();
            })))
            .child(Self::options_row(
                "side-btn",
                vec![
                    (t("Settings.Trigger.SideBack"), s.side_button == SideMouseButton::Back),
                    (t("Settings.Trigger.SideForward"), s.side_button == SideMouseButton::Forward),
                ],
                |this, idx, cx| {
                    this.host.update_settings(|st| st.side_button = if idx == 0 { SideMouseButton::Back } else { SideMouseButton::Forward });
                    platform::tray::reload();
                    cx.notify();
                },
                cx,
            ))
            .child(self.checkbox_el("trig-middle".into(), t("Settings.Trigger.MiddleButton"), s.trigger_middle_button, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                let v = !this.host.settings_snapshot().trigger_middle_button;
                this.host.update_settings(|st| st.trigger_middle_button = v);
                platform::tray::reload();
                cx.notify();
            })))
            .child(
                div().flex().flex_row().items_center().gap(px(6.)).opacity(0.45)
                    .child("☐")
                    .child(div().text_size(px(13.)).child(t("Settings.Trigger.DesktopDouble"))),
            )
            .child(
                div().flex().flex_row().items_center().gap(px(6.)).opacity(0.45)
                    .child("☐")
                    .child(div().text_size(px(13.)).child(t("Settings.Trigger.TaskbarDouble"))),
            )
            .child(self.checkbox_el("trig-ctrl".into(), t("Settings.Trigger.CtrlTwice"), s.trigger_ctrl_twice, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                let v = !this.host.settings_snapshot().trigger_ctrl_twice;
                this.host.update_settings(|st| st.trigger_ctrl_twice = v);
                platform::tray::reload();
                cx.notify();
            })))
            .child(self.checkbox_el("trig-alt".into(), t("Settings.Trigger.AltTwice"), s.trigger_alt_twice, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                let v = !this.host.settings_snapshot().trigger_alt_twice;
                this.host.update_settings(|st| st.trigger_alt_twice = v);
                platform::tray::reload();
                cx.notify();
            })))
            .child(self.checkbox_el("trig-hotkey".into(), t("Settings.Trigger.Hotkey"), s.trigger_hotkey, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                let v = !this.host.settings_snapshot().trigger_hotkey;
                this.host.update_settings(|st| st.trigger_hotkey = v);
                platform::tray::reload();
                cx.notify();
            })))
            .child(self.hotkey_box(&t("Settings.Trigger.Hotkey"), &s.hotkey_text, HotkeyTarget::Main, cx))
            .child(div().text_size(px(12.)).text_color(colors.muted_foreground).child(t("Settings.Trigger.HotkeyHint")));
        let behavior_top = self.checkbox_el("always-top".into(), t("Common.Enable"), s.always_on_top, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
            let v = !this.host.settings_snapshot().always_on_top;
            this.host.update_settings(|st| st.always_on_top = v);
            cx.notify();
        }));
        let behavior_lock_size = self.checkbox_el("lock-size".into(), t("Common.Enable"), s.lock_size, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
            let v = !this.host.settings_snapshot().lock_size;
            this.host.update_settings(|st| st.lock_size = v);
            cx.notify();
        }));
        let behavior_lock_icons = self.checkbox_el("lock-icons".into(), t("Common.Enable"), s.lock_icons, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
            let v = !this.host.settings_snapshot().lock_icons;
            this.host.update_settings(|st| st.lock_icons = v);
            cx.notify();
        }));
        let show_pos_opts: Vec<(String, bool)> = ShowPosition::ALL
            .iter()
            .map(|p| (t(p.label_key()), s.show_position == *p))
            .collect();
        let show_pos = Self::options_row("show-pos", show_pos_opts, |this, idx, cx| {
            this.host.update_settings(|st| st.show_position = ShowPosition::ALL[idx]);
            cx.notify();
        }, cx);
        let activate = Self::options_row(
            "activate",
            vec![
                (t("Settings.Activate.Single"), s.item_activate_mode == ItemActivateMode::SingleClick),
                (t("Settings.Activate.Double"), s.item_activate_mode == ItemActivateMode::DoubleClick),
            ],
            |this, idx, cx| {
                this.host.update_settings(|st| st.item_activate_mode = if idx == 0 { ItemActivateMode::SingleClick } else { ItemActivateMode::DoubleClick });
                cx.notify();
            },
            cx,
        );
        let after_launch = Self::options_row(
            "after-launch",
            vec![
                (t("Settings.AfterLaunch.Hide"), s.after_launch == AfterLaunchBehavior::Hide),
                (t("Settings.AfterLaunch.Show"), s.after_launch == AfterLaunchBehavior::Show),
            ],
            |this, idx, cx| {
                this.host.update_settings(|st| st.after_launch = if idx == 0 { AfterLaunchBehavior::Hide } else { AfterLaunchBehavior::Show });
                cx.notify();
            },
            cx,
        );
        let size_card = self.render_size_settings(&s, cx);
        let layout_card = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(ui::text_label(t("Settings.Layout"), 13.0, 0.85, cx))
            .child(Self::options_row(
                "item-layout",
                vec![
                    (t("Settings.Layout.Grid"), s.item_layout == ItemLayoutMode::Grid),
                    (t("Settings.Layout.List"), s.item_layout == ItemLayoutMode::List),
                ],
                |this, idx, cx| {
                    this.host.update_settings(|st| st.item_layout = if idx == 0 { ItemLayoutMode::Grid } else { ItemLayoutMode::List });
                    cx.notify();
                },
                cx,
            ))
            .child(ui::text_label(t("Settings.ContentPosition"), 13.0, 0.85, cx))
            .child(Self::options_row(
                "content-pos",
                vec![
                    (t("Settings.ContentPosition.Left"), s.item_content_alignment == ItemHorizontalAlignment::Left),
                    (t("Settings.ContentPosition.Center"), s.item_content_alignment == ItemHorizontalAlignment::Center),
                    (t("Settings.ContentPosition.Right"), s.item_content_alignment == ItemHorizontalAlignment::Right),
                ],
                |this, idx, cx| {
                    this.host.update_settings(|st| st.item_content_alignment = align_from_idx(idx));
                    cx.notify();
                },
                cx,
            ))
            .child(ui::text_label(t("Settings.TextPosition"), 13.0, 0.85, cx))
            .child(Self::options_row(
                "text-pos",
                vec![
                    (t("Settings.TextPosition.Below"), s.item_text_position == ItemTextPosition::Below),
                    (t("Settings.TextPosition.Left"), s.item_text_position == ItemTextPosition::Left),
                    (t("Settings.TextPosition.Right"), s.item_text_position == ItemTextPosition::Right),
                ],
                |this, idx, cx| {
                    this.host.update_settings(|st| st.item_text_position = match idx { 0 => ItemTextPosition::Below, 1 => ItemTextPosition::Left, _ => ItemTextPosition::Right });
                    cx.notify();
                },
                cx,
            ));

        div()
            .flex()
            .flex_col()
            .child(self.card(
                "Settings.CategoryCard",
                "Settings.CategoryCard.Sub",
                div().flex().flex_col().gap(px(6.))
                    .child(ui::text_label(t("Settings.CategoryIconPosition"), 13.0, 0.85, cx))
                    .child(cat_icon_pos)
                    .child(ui::text_label(t("Settings.CategoryAlignment"), 13.0, 0.85, cx))
                    .child(cat_align),
                cx,
            ))
            .child(self.card(
                "Settings.SubCategoryStyle",
                "Settings.SubCategoryStyle.Sub",
                div().flex().flex_col().gap(px(6.)).child(sub_style).when_some(tab_visual, |d, v| {
                    d.child(ui::text_label(t("Settings.TabVisual"), 13.0, 0.85, cx)).child(v)
                }),
                cx,
            ))
            .child(self.card("Settings.Trigger", "Settings.Trigger.Sub", triggers, cx))
            .child(self.card("Settings.AlwaysOnTop", "Settings.AlwaysOnTop.Sub", behavior_top, cx))
            .child(self.card("Settings.LockSize", "Settings.LockSize.Sub", behavior_lock_size, cx))
            .child(self.card("Settings.LockIcons", "Settings.LockIcons.Sub", behavior_lock_icons, cx))
            .child(self.card("Settings.ShowPosition", "Settings.ShowPosition.Sub", show_pos, cx))
            .child(self.card("Settings.Activate", "Settings.Activate.Sub", activate, cx))
            .child(self.card("Settings.AfterLaunch", "Settings.AfterLaunch.Sub", after_launch, cx))
            .child(self.card("Settings.Size", "Settings.Size.Sub", size_card, cx))
            .child(self.card("Settings.LayoutCard", "Settings.LayoutCard.Sub", layout_card, cx))
            .into_any_element()
    }

    fn render_size_settings(&self, s: &AppSettings, cx: &mut Context<Self>) -> AnyElement {
        let row = |label: String, control: AnyElement, cx: &Context<Self>| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(div().w(px(190.)).child(ui::text_label(label, 13.0, 0.85, cx)))
                .child(control)
        };
        let with_value = |slider: AnyElement, value: String, cx: &Context<Self>| -> AnyElement {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(slider)
                .child(div().w(px(40.)).text_size(px(12.)).child(value))
                .into_any_element()
        };
        let mut col = div().flex().flex_col().gap(px(6.));
        col = col
            .child(row(
                t("Settings.Size.CategoryIcon"),
                with_value(Slider::new(&self.slider_category_icon).w(px(220.)).into_any_element(), format!("{}", s.category_icon_size.round() as i64), cx),
                cx,
            ))
            .child(row(
                t("Settings.Size.CategoryText"),
                with_value(Slider::new(&self.slider_category_text).w(px(220.)).into_any_element(), format!("{}", s.category_text_size.round() as i64), cx),
                cx,
            ))
            .child(row(
                t("Settings.Size.SubIcon"),
                with_value(Slider::new(&self.slider_sub_icon).w(px(220.)).into_any_element(), format!("{}", s.sub_category_icon_size.round() as i64), cx),
                cx,
            ))
            .child(row(
                t("Settings.Size.SubText"),
                with_value(Slider::new(&self.slider_sub_text).w(px(220.)).into_any_element(), format!("{}", s.sub_category_text_size.round() as i64), cx),
                cx,
            ))
            .child(row(
                t("Settings.Size.ItemIcon"),
                with_value(Slider::new(&self.slider_item_icon).w(px(220.)).into_any_element(), format!("{}", s.item_icon_size.round() as i64), cx),
                cx,
            ))
            .child(row(
                t("Settings.Size.ItemText"),
                with_value(Slider::new(&self.slider_item_text).w(px(220.)).into_any_element(), format!("{}", s.item_text_size.round() as i64), cx),
                cx,
            ))
            .child(row(
                t("Settings.Size.HSpacing"),
                with_value(Slider::new(&self.slider_h_spacing).w(px(220.)).into_any_element(), format!("{}", s.item_horizontal_spacing.round() as i64), cx),
                cx,
            ))
            .child(row(
                t("Settings.Size.VSpacing"),
                with_value(Slider::new(&self.slider_v_spacing).w(px(220.)).into_any_element(), format!("{}", s.item_vertical_spacing.round() as i64), cx),
                cx,
            ))
            .child(row(
                t("Settings.Size.ItemCellChars"),
                with_value(Slider::new(&self.slider_cell_chars).w(px(220.)).into_any_element(), format!("{}", s.item_cell_text_chars.round() as i64), cx),
                cx,
            ))
            .child(row(
                t("Settings.Size.ItemMaxLines"),
                Self::options_row(
                    "item-lines",
                    (1..=3)
                        .map(|n| (t(&format!("Settings.Size.Lines{}", n)), s.item_text_max_lines == n))
                        .collect(),
                    |this, idx, cx| {
                        this.host.update_settings(|st| st.item_text_max_lines = (idx + 1) as i32);
                        cx.notify();
                    },
                    cx,
                ),
                cx,
            ))
            .child(
                div().flex().flex_row().gap(px(8.)).pt(px(4.)).child(
                    ui::button("size-restore", t("Common.RestoreDefault"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        let (cat_icon, cat_text, sub_icon, sub_text, item_icon, item_text, chars, hsp, vsp) =
                            (20.0f64, 14.0f64, 18.0f64, 14.0f64, 32.0f64, 14.0f64, 6.0f64, 12.0f64, 8.0f64);
                        this.host.update_settings(|st| {
                            st.category_icon_size = cat_icon;
                            st.category_text_size = cat_text;
                            st.sub_category_icon_size = sub_icon;
                            st.sub_category_text_size = sub_text;
                            st.item_icon_size = item_icon;
                            st.item_text_size = item_text;
                            st.item_cell_text_chars = chars;
                            st.item_text_max_lines = 1;
                            st.item_horizontal_spacing = hsp;
                            st.item_vertical_spacing = vsp;
                        });
                        let sliders = [
                            (&this.slider_category_icon, cat_icon),
                            (&this.slider_category_text, cat_text),
                            (&this.slider_sub_icon, sub_icon),
                            (&this.slider_sub_text, sub_text),
                            (&this.slider_item_icon, item_icon),
                            (&this.slider_item_text, item_text),
                            (&this.slider_cell_chars, chars),
                            (&this.slider_h_spacing, hsp),
                            (&this.slider_v_spacing, vsp),
                        ];
                        for (slider, value) in sliders {
                            slider.update(cx, |state, cx| state.set_value(value as f32, window, cx));
                        }
                        cx.notify();
                    })),
                ),
            );
        col.into_any_element()
    }

    fn sync_config_card(
        &self,
        is_todo: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = self.host.settings_snapshot();
        let enabled = if is_todo { s.todo_cloud_sync_enabled } else { s.note_cloud_sync_enabled };
        let name = if is_todo { &self.todo_name } else { &self.note_name };
        let pwd = if is_todo { &self.todo_pwd } else { &self.note_pwd };
        let title_key = if is_todo { "Settings.TodoSync" } else { "Settings.NoteSync" };
        let enable_key = if is_todo { "Settings.TodoSync.Enable" } else { "Settings.NoteSync.Enable" };
        let disable_key = if is_todo { "Settings.TodoSync.Disable" } else { "Settings.NoteSync.Disable" };
        let name_key = if is_todo { "Settings.TodoSync.NoteName" } else { "Settings.NoteSync.NoteName" };
        let pwd_key = if is_todo { "Settings.TodoSync.NotePwd" } else { "Settings.NoteSync.NotePwd" };
        let sub_key = if is_todo { "Settings.TodoSync.Sub" } else { "Settings.NoteSync.Sub" };
        let success_key = if is_todo { "Settings.TodoSync.Success" } else { "Settings.NoteSync.Success" };
        let warning_key = if is_todo { "Settings.TodoSync.Warning" } else { "Settings.NoteSync.Warning" };
        let colors = cx.theme().colors;
        let mut col = div().flex().flex_col().gap(px(6.));
        col = col.child(Self::options_row(
            if is_todo { "todo-sync-mode" } else { "note-sync-mode" },
            vec![(t(disable_key), !enabled), (t(enable_key), enabled)],
            move |this, idx, cx| {
                if idx == 0 && enabled {
                    this.host.update_settings(|st| {
                        if is_todo {
                            st.todo_cloud_sync_enabled = false;
                        } else {
                            st.note_cloud_sync_enabled = false;
                        }
                    });
                    if is_todo {
                        this.host.todo_disable_cloud();
                    } else {
                        this.host.note_disable_cloud();
                    }
                    this.sync_status = String::new();
                }
                cx.notify();
            },
            cx,
        ));
        // 始终显示配置输入框（简化：启用后继续可见）
        col = col
            .child(div().flex().flex_row().items_center().gap(px(8.))
                .child(div().w(px(110.)).child(ui::text_label(t(name_key), 13.0, 0.85, cx)))
                .child(div().flex_1().child(Input::new(name))))
            .child(div().flex().flex_row().items_center().gap(px(8.))
                .child(div().w(px(110.)).child(ui::text_label(t(pwd_key), 13.0, 0.85, cx)))
                .child(div().flex_1().child(Input::new(pwd).mask_toggle())))
            .child(
                div().flex().flex_row().gap(px(8.)).child(
                    ui::button(
                        if is_todo { "todo-sync-save" } else { "note-sync-save" },
                        t("Dialog.Save"),
                        ui::ButtonKind::Primary,
                        cx,
                    ).on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        let name_val = if is_todo {
                            this.todo_name.read(cx).value().trim().to_string()
                        } else {
                            this.note_name.read(cx).value().trim().to_string()
                        };
                        let pwd_val = if is_todo {
                            this.todo_pwd.read(cx).value().to_string()
                        } else {
                            this.note_pwd.read(cx).value().to_string()
                        };
                        if name_val.is_empty() || pwd_val.is_empty() {
                            return;
                        }
                        // 与 C# 版一致：随手记先查重再弹警告；待办先弹警告、确认后再查重
                        if !is_todo {
                            let settings = this.host.settings_snapshot();
                            if settings.todo_note_name.trim().eq_ignore_ascii_case(&name_val) {
                                this.sync_status = t("Settings.NoteSync.NameDuplicate");
                                cx.notify();
                                return;
                            }
                        }
                        let warning_title = if is_todo {
                            t("Settings.TodoSync.WarningTitle")
                        } else {
                            t("Settings.NoteSync.WarningTitle")
                        };
                        let warning = if is_todo {
                            t("Settings.TodoSync.Warning")
                        } else {
                            t("Settings.NoteSync.Warning")
                        };
                        this.confirm = Some((ConfirmKind::EnableCloud(is_todo, name_val, pwd_val), warning_title, warning));
                        cx.notify();
                    }))
                ),
            );
        let _ = colors;
        if !self.sync_status.is_empty() {
            col = col.child(div().text_size(px(12.)).text_color(cx.theme().colors.foreground).child(self.sync_status.clone()));
        }
        self.card(title_key, sub_key, col, cx).into_any_element()
    }

    fn aux_behavior_cards(&self, aux: AuxWindow, cx: &mut Context<Self>) -> AnyElement {
        let s = self.host.settings_snapshot();
        let (prefix, trig_key, trigger, text, top, lock, pos) = match aux {
            AuxWindow::Todo => (
                "todo", "Settings.TodoTrigger", s.todo_trigger_hotkey, s.todo_hotkey_text.clone(),
                s.todo_always_on_top, s.todo_lock_size, s.todo_show_position,
            ),
            AuxWindow::Note => (
                "note", "Settings.NoteTrigger", s.note_trigger_hotkey, s.note_hotkey_text.clone(),
                s.note_always_on_top, s.note_lock_size, s.note_show_position,
            ),
            AuxWindow::Clipboard => (
                "clipboard", "Settings.ClipboardTrigger", s.clipboard_trigger_hotkey, s.clipboard_hotkey_text.clone(),
                s.clipboard_always_on_top, s.clipboard_lock_size, s.clipboard_show_position,
            ),
            AuxWindow::Tools => (
                "tools", "Settings.ToolsTrigger", s.tools_trigger_hotkey, s.tools_hotkey_text.clone(),
                s.tools_always_on_top, s.tools_lock_size, s.tools_show_position,
            ),
            AuxWindow::Wallpaper => (
                "wallpaper", "Settings.WallpaperTrigger", s.wallpaper_trigger_hotkey, s.wallpaper_hotkey_text.clone(),
                s.wallpaper_always_on_top, s.wallpaper_lock_size, s.wallpaper_show_position,
            ),
        };
        let target = match aux {
            AuxWindow::Todo => HotkeyTarget::Todo,
            AuxWindow::Note => HotkeyTarget::Note,
            AuxWindow::Clipboard => HotkeyTarget::Clipboard,
            AuxWindow::Tools => HotkeyTarget::Tools,
            AuxWindow::Wallpaper => HotkeyTarget::Wallpaper,
        };
        let top_key = match aux {
            AuxWindow::Todo => "Settings.TodoAlwaysOnTop",
            AuxWindow::Note => "Settings.NoteAlwaysOnTop",
            AuxWindow::Clipboard => "Settings.ClipboardAlwaysOnTop",
            AuxWindow::Tools => "Settings.ToolsAlwaysOnTop",
            AuxWindow::Wallpaper => "Settings.WallpaperAlwaysOnTop",
        };
        let lock_key = match aux {
            AuxWindow::Todo => "Settings.TodoLockSize",
            AuxWindow::Note => "Settings.NoteLockSize",
            AuxWindow::Clipboard => "Settings.ClipboardLockSize",
            AuxWindow::Tools => "Settings.ToolsLockSize",
            AuxWindow::Wallpaper => "Settings.WallpaperLockSize",
        };
        let trig_sub = format!("{}.Sub", trig_key);
        let trig_card = self.card(
            trig_key,
            &trig_sub,
            div().flex().flex_col().gap(px(6.))
                .child(self.checkbox_el(format!("{}-trig-check", prefix), t("Settings.Trigger.Hotkey"), trigger, cx).on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    let v = match aux {
                        AuxWindow::Todo => !this.host.settings_snapshot().todo_trigger_hotkey,
                        AuxWindow::Note => !this.host.settings_snapshot().note_trigger_hotkey,
                        AuxWindow::Clipboard => !this.host.settings_snapshot().clipboard_trigger_hotkey,
                        AuxWindow::Tools => !this.host.settings_snapshot().tools_trigger_hotkey,
                        AuxWindow::Wallpaper => !this.host.settings_snapshot().wallpaper_trigger_hotkey,
                    };
                    this.host.update_settings(|st| match aux {
                        AuxWindow::Todo => st.todo_trigger_hotkey = v,
                        AuxWindow::Note => st.note_trigger_hotkey = v,
                        AuxWindow::Clipboard => st.clipboard_trigger_hotkey = v,
                        AuxWindow::Tools => st.tools_trigger_hotkey = v,
                        AuxWindow::Wallpaper => st.wallpaper_trigger_hotkey = v,
                    });
                    platform::tray::reload();
                    cx.notify();
                })))
                .child(self.hotkey_box(&t("Settings.Trigger.Hotkey"), &text, target, cx)),
            cx,
        );
        let top_sub = format!("{}.Sub", top_key);
        let top_card = self.card(
            top_key,
            &top_sub,
            self.checkbox_el(format!("{}-top", prefix), t("Common.Enable"), top, cx).on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                let s = this.host.settings_snapshot();
                let v = match aux {
                    AuxWindow::Todo => !s.todo_always_on_top,
                    AuxWindow::Note => !s.note_always_on_top,
                    AuxWindow::Clipboard => !s.clipboard_always_on_top,
                    AuxWindow::Tools => !s.tools_always_on_top,
                    AuxWindow::Wallpaper => !s.wallpaper_always_on_top,
                };
                this.host.update_settings(|st| match aux {
                    AuxWindow::Todo => st.todo_always_on_top = v,
                    AuxWindow::Note => st.note_always_on_top = v,
                    AuxWindow::Clipboard => st.clipboard_always_on_top = v,
                    AuxWindow::Tools => st.tools_always_on_top = v,
                    AuxWindow::Wallpaper => st.wallpaper_always_on_top = v,
                });
                cx.notify();
            })),
            cx,
        );
        let lock_sub = format!("{}.Sub", lock_key);
        let lock_card = self.card(
            lock_key,
            &lock_sub,
            self.checkbox_el(format!("{}-lock", prefix), t("Common.Enable"), lock, cx).on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                let s = this.host.settings_snapshot();
                let v = match aux {
                    AuxWindow::Todo => !s.todo_lock_size,
                    AuxWindow::Note => !s.note_lock_size,
                    AuxWindow::Clipboard => !s.clipboard_lock_size,
                    AuxWindow::Tools => !s.tools_lock_size,
                    AuxWindow::Wallpaper => !s.wallpaper_lock_size,
                };
                this.host.update_settings(|st| match aux {
                    AuxWindow::Todo => st.todo_lock_size = v,
                    AuxWindow::Note => st.note_lock_size = v,
                    AuxWindow::Clipboard => st.clipboard_lock_size = v,
                    AuxWindow::Tools => st.tools_lock_size = v,
                    AuxWindow::Wallpaper => st.wallpaper_lock_size = v,
                });
                cx.notify();
            })),
            cx,
        );
        let pos_key = match aux {
            AuxWindow::Todo => "Settings.TodoShowPosition",
            AuxWindow::Note => "Settings.NoteShowPosition",
            AuxWindow::Clipboard => "Settings.ClipboardShowPosition",
            AuxWindow::Tools => "Settings.ToolsShowPosition",
            AuxWindow::Wallpaper => "Settings.WallpaperShowPosition",
        };
        let pos_sub = format!("{}.Sub", pos_key);
        let pos_opts: Vec<(String, bool)> = ShowPosition::ALL
            .iter()
            .map(|p| (t(p.label_key()), pos == *p))
            .collect();
        let pos_card = self.card(
            pos_key,
            &pos_sub,
            Self::options_row(&format!("{}-pos", prefix), pos_opts, move |this, idx, cx| {
                this.host.update_settings(|st| match aux {
                    AuxWindow::Todo => st.todo_show_position = ShowPosition::ALL[idx],
                    AuxWindow::Note => st.note_show_position = ShowPosition::ALL[idx],
                    AuxWindow::Clipboard => st.clipboard_show_position = ShowPosition::ALL[idx],
                    AuxWindow::Tools => st.tools_show_position = ShowPosition::ALL[idx],
                    AuxWindow::Wallpaper => st.wallpaper_show_position = ShowPosition::ALL[idx],
                });
                cx.notify();
            }, cx),
            cx,
        );
        div().flex().flex_col().child(trig_card).child(top_card).child(lock_card).child(pos_card).into_any_element()
    }

    fn render_todo(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = self.host.settings_snapshot();
        let colors = cx.theme().colors;
        let sync = self.sync_config_card(true, cx);
        let mut colors_row = div().flex().flex_row().flex_wrap().gap(px(4.));
        for marker in std::iter::once(TodoColors::NONE).chain(TodoColors::ALL) {
            let selected = s.todo_important_color == marker;
            let label = if marker.is_empty() { t("Todo.Color.None") } else if selected { "✓".into() } else { " ".into() };
            let marker_string = marker.to_string();
            let bg = if marker.is_empty() { colors.group_box } else { ui::hsla_u32(parse_hex(TodoColors::hex(marker))) };
            colors_row = colors_row.child(
                div()
                    .id(format!("important-color-{}", marker))
                    .w(px(30.))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if selected { colors.primary } else { colors.border })
                    .bg(bg)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        let m = marker_string.clone();
                        this.host.update_settings(|st| st.todo_important_color = m.clone());
                        cx.notify();
                    }))
                    .child(div().text_size(px(12.)).child(label)),
            );
        }
        let important_card = self.card("Settings.TodoImportantColor", "Settings.TodoImportantColor.Sub", colors_row, cx);
        div().flex().flex_col().child(sync).child(self.aux_behavior_cards(AuxWindow::Todo, cx)).child(important_card).into_any_element()
    }

    fn render_note(&self, cx: &mut Context<Self>) -> AnyElement {
        let sync = self.sync_config_card(false, cx);
        div().flex().flex_col().child(sync).child(self.aux_behavior_cards(AuxWindow::Note, cx)).into_any_element()
    }

    fn render_clipboard(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = self.host.settings_snapshot();
        let enable_card = self.card(
            "Settings.ClipboardEnable",
            "Settings.ClipboardEnable.Sub",
            self.checkbox_el("clipboard-enable".into(), t("Common.Enable"), s.clipboard_enabled, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                let v = !this.host.settings_snapshot().clipboard_enabled;
                this.host.update_settings(|st| st.clipboard_enabled = v);
                cx.notify();
            })),
            cx,
        );
        let max_card = self.card(
            "Settings.ClipboardMaxRecords",
            "Settings.ClipboardMaxRecords.Sub",
            self.stepper("clipboard-max", s.clipboard_max_records as f64, 10.0, 1000.0, 10.0, "", |this, v, cx| {
                this.host.update_settings(|st| st.clipboard_max_records = v.round() as i32);
                this.host.clipboard_trim_to_max();
                cx.notify();
            }, cx),
            cx,
        );
        div().flex().flex_col().child(enable_card).child(max_card).child(self.aux_behavior_cards(AuxWindow::Clipboard, cx)).into_any_element()
    }

    fn render_tools(&self, cx: &mut Context<Self>) -> AnyElement {
        div().flex().flex_col().child(self.aux_behavior_cards(AuxWindow::Tools, cx)).into_any_element()
    }

    fn render_wallpaper(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = self.host.settings_snapshot();
        let size_card = self.card(
            "Settings.WallpaperSize",
            "Settings.WallpaperSize.Sub",
            Self::options_row(
                "wp-size",
                vec![
                    (t("Settings.WallpaperSize.1080P"), s.wallpaper_size == WallpaperConstants::SIZE_1080P),
                    (t("Settings.WallpaperSize.4K"), s.wallpaper_size == WallpaperConstants::SIZE_4K),
                ],
                |this, idx, cx| {
                    this.host.update_settings(|st| st.wallpaper_size = if idx == 0 { WallpaperConstants::SIZE_1080P } else { WallpaperConstants::SIZE_4K }.into());
                    cx.notify();
                },
                cx,
            ),
            cx,
        );
        let style_card = self.card(
            "Settings.WallpaperStyle",
            "Settings.WallpaperStyle.Sub",
            Self::options_row(
                "wp-style",
                vec![
                    (t("Settings.WallpaperStyle.Stretch"), s.wallpaper_style == WallpaperConstants::STYLE_STRETCH),
                    (t("Settings.WallpaperStyle.Fit"), s.wallpaper_style == WallpaperConstants::STYLE_FIT),
                    (t("Settings.WallpaperStyle.Fill"), s.wallpaper_style == WallpaperConstants::STYLE_FILL),
                    (t("Settings.WallpaperStyle.Tile"), s.wallpaper_style == WallpaperConstants::STYLE_TILE),
                    (t("Settings.WallpaperStyle.Center"), s.wallpaper_style == WallpaperConstants::STYLE_CENTER),
                    (t("Settings.WallpaperStyle.Span"), s.wallpaper_style == WallpaperConstants::STYLE_SPAN),
                ],
                |this, idx, cx| {
                    let style = [WallpaperConstants::STYLE_STRETCH, WallpaperConstants::STYLE_FIT, WallpaperConstants::STYLE_FILL, WallpaperConstants::STYLE_TILE, WallpaperConstants::STYLE_CENTER, WallpaperConstants::STYLE_SPAN][idx];
                    this.host.update_settings(|st| st.wallpaper_style = style.into());
                    cx.notify();
                },
                cx,
            ),
            cx,
        );
        let source_card = self.card(
            "Settings.WallpaperSource",
            "Settings.WallpaperSource.Sub",
            Self::options_row(
                "wp-source",
                vec![
                    (t("Settings.WallpaperSource.Official"), s.wallpaper_source == WallpaperConstants::SOURCE_OFFICIAL),
                    (t("Settings.WallpaperSource.Biturl"), s.wallpaper_source == WallpaperConstants::SOURCE_BITURL),
                ],
                |this, idx, cx| {
                    this.host.update_settings(|st| st.wallpaper_source = if idx == 0 { WallpaperConstants::SOURCE_OFFICIAL } else { WallpaperConstants::SOURCE_BITURL }.into());
                    cx.notify();
                },
                cx,
            ),
            cx,
        );
        let host_card = self.card(
            "Settings.WallpaperHost",
            "Settings.WallpaperHost.Sub",
            Self::options_row(
                "wp-host",
                vec![
                    (t("Settings.WallpaperHost.General"), s.wallpaper_download_host == WallpaperConstants::HOST_GENERAL),
                    (t("Settings.WallpaperHost.China"), s.wallpaper_download_host == WallpaperConstants::HOST_CHINA),
                    (t("Settings.WallpaperHost.Global"), s.wallpaper_download_host == WallpaperConstants::HOST_GLOBAL),
                ],
                |this, idx, cx| {
                    let host = [WallpaperConstants::HOST_GENERAL, WallpaperConstants::HOST_CHINA, WallpaperConstants::HOST_GLOBAL][idx];
                    this.host.update_settings(|st| st.wallpaper_download_host = host.into());
                    cx.notify();
                },
                cx,
            ),
            cx,
        );
        let auto_card = self.card(
            "Settings.WallpaperAutoChange",
            "Settings.WallpaperAutoChange.Sub",
            self.checkbox_el("wp-auto".into(), t("Common.Enable"), s.wallpaper_auto_change_daily, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                let v = !this.host.settings_snapshot().wallpaper_auto_change_daily;
                this.host.update_settings(|st| st.wallpaper_auto_change_daily = v);
                cx.notify();
            })),
            cx,
        );
        let save_enabled = s.wallpaper_save_local;
        let save_card = self.card(
            "Settings.WallpaperSaveLocal",
            "Settings.WallpaperSaveLocal.Sub",
            div().flex().flex_col().gap(px(6.))
                .child(self.checkbox_el("wp-save-local".into(), t("Common.Enable"), s.wallpaper_save_local, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                    let v = !this.host.settings_snapshot().wallpaper_save_local;
                    this.host.update_settings(|st| st.wallpaper_save_local = v);
                    cx.notify();
                })))
                .child(
                    div().flex().flex_row().items_center().gap(px(6.)).opacity(if save_enabled { 1.0 } else { 0.45 })
                        .child(div().flex_1().child(Input::new(&self.wallpaper_dir).disabled(!save_enabled)))
                        .child(ui::button("wp-dir-browse", t("Settings.WallpaperSaveDir.Browse"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            if !this.host.settings_snapshot().wallpaper_save_local {
                                return;
                            }
                            let start = this.wallpaper_dir.read(cx).value().to_string();
                            if let Some(dir) = platform::pick_folder(Some(&start)) {
                                this.wallpaper_dir.update(cx, |st, cx| st.set_value(dir.clone(), window, cx));
                                this.host.update_settings(|st| st.wallpaper_save_dir = dir.clone());
                            }
                            cx.notify();
                        })))
                        .child(ui::button("wp-dir-apply", t("Dialog.Ok"), ui::ButtonKind::Primary, cx).on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            if !this.host.settings_snapshot().wallpaper_save_local {
                                return;
                            }
                            let value = this.wallpaper_dir.read(cx).value().trim().to_string();
                            let default_path = wallpaper_service::resolve_save_dir(&AppSettings::default()).to_string_lossy().to_string();
                            let stored = if value.is_empty() { String::new() } else if value.eq_ignore_ascii_case(&default_path) { default_path.clone() } else { value };
                            this.host.update_settings(|st| st.wallpaper_save_dir = stored);
                            cx.notify();
                        }))),
                ),
            cx,
        );
        div().flex().flex_col().child(size_card).child(style_card).child(source_card).child(host_card)
            .child(auto_card).child(save_card).child(self.aux_behavior_cards(AuxWindow::Wallpaper, cx)).into_any_element()
    }

    fn render_about(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let config = &self.host.inner.config;
        let update = self.host.update_view();
        let version = env!("CARGO_PKG_VERSION");
        let mut col = div().flex().flex_col().child(
            self.card(
                "About.Website",
                "About.Website.Sub",
                div().flex().flex_row().items_center().gap(px(8.))
                    .child(ui::button("about-website", t("About.OpenWebsite"), ui::ButtonKind::Secondary, cx).on_click(cx.listener({
                        let url = config.website_url.clone();
                        move |_this, _: &ClickEvent, _w, _cx| {
                            let _ = platform::open_url(&url);
                        }
                    }))),
                cx,
            ),
        );
        let mut header = div().flex().flex_row().items_center().gap(px(12.)).pb(px(10.));
        header = header
            .child(img(ui::logo_large_image()).w(px(48.)).h(px(48.)))
            .child(
                div().flex().flex_col().child(
                    div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(config.app_name.clone()),
                ).child(div().text_size(px(13.)).text_color(colors.muted_foreground).child(format!("v{version}"))),
            );
        col = col.child(header);
        col = col.child(
            self.card(
                "About.OpenSourceCard",
                "About.OpenSourceCard.Sub",
                ui::button("about-source", t("About.OpenSource"), ui::ButtonKind::Secondary, cx).on_click(cx.listener({
                    let url = config.open_source_url.clone();
                    move |_this, _: &ClickEvent, _w, _cx| {
                        let _ = platform::open_url(&url);
                    }
                })),
                cx,
            ),
        );
        // 更新卡片
        let mut update_col = div().flex().flex_col().gap(px(6.))
            .child(div().text_size(px(13.)).child(tf("About.Update.Current", &[&format!("v{version}")])));
        let latest = update.latest.clone();
        if update.checking {
            update_col = update_col.child(div().text_size(px(12.)).text_color(colors.muted_foreground).child(t("About.Update.Checking")));
        }
        if !update.checking && update.error.is_none() && !update.releases.is_empty() && latest.is_none() {
            update_col = update_col.child(div().text_size(px(12.)).text_color(colors.muted_foreground).child(t("About.Update.Latest")));
        }
        if let Some(err) = &update.error {
            update_col = update_col.child(div().text_size(px(12.)).text_color(ui::hsla_u32(0xff6b6bff)).child(format!("{}: {}", t("About.Update.Failed"), err)));
        }
        if let Some(latest) = &latest {
            update_col = update_col.child(
                div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(tf("About.Update.FoundTitle", &[&format!("v{}", latest.version_text)])),
            );
            let notes = update_service::build_release_notes(&update.releases);
            let notes = if notes.trim().is_empty() { t("About.Update.NoNotes") } else { notes };
            update_col = update_col.child(
                div().id("about-notes").max_h(px(160.)).overflow_y_scroll().p(px(8.)).rounded(px(6.)).border_1().border_color(colors.border).bg(colors.background)
                    .text_size(px(12.)).child(notes),
            );
        }
        if update.downloading {
            let pct = if update.progress >= 0.0 { update.progress * 100.0 } else { 0.0 };
            update_col = update_col.child(div().text_size(px(12.)).child(tf("About.Update.Downloading", &[&format!("{pct:.0}")])));
        }
        if update_downloaded_path(self).is_some() {
            update_col = update_col.child(div().text_size(px(12.)).child(t("About.Update.Downloaded")));
        }
        let can_update = latest.is_some();
        let downloaded = self.update_downloaded.clone();
        if downloaded.is_some() {
            update_col = update_col.child(
                ui::button("update-restart", t("About.Update.RestartNow"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                    if let Some(path) = this.update_downloaded.clone() {
                        let version = this.host.update_view().latest.map(|l| l.version_text).unwrap_or_default();
                        if update_service::apply_and_restart(&path, "Manual", &version).is_ok() {
                            crate::app::exit_app(cx);
                        }
                    }
                })),
            );
        } else {
            let version_text = latest.as_ref().map(|l| l.version_text.clone()).unwrap_or_default();
            update_col = update_col.child(
                div().flex().flex_row().gap(px(8.))
                    .child(ui::button("update-check", t("About.Update.Check"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                        this.host.check_updates_async();
                        cx.notify();
                    })))
                    .when(can_update, |d| {
                        let vtext = version_text.clone();
                        d.child(
                            ui::button("update-download", t("About.Update.UpdateNow"), ui::ButtonKind::Primary, cx).on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                let Some(latest) = this.host.update_view().latest else { return };
                                if this.update_downloading_path.is_some() {
                                    return;
                                }
                                let flag = std::sync::Arc::new(std::sync::Mutex::new(None));
                                this.update_downloading_path = Some(flag.clone());
                                this.host.set_update_downloading(true, -1.0, &vtext);
                                let host = this.host.clone();
                                let settings = this.host.settings_snapshot();
                                let version = latest.version_text.clone();
                                std::thread::spawn(move || {
                                    let result = update_service::download_update(&settings, &latest, |done, total| {
                                        let p = if total > 0 { done as f64 / total as f64 } else { -1.0 };
                                        host.set_update_downloading(true, p, &version);
                                    });
                                    host.set_update_downloading(false, -1.0, "");
                                    if let Ok(path) = result {
                                        host.emit(HostEvent::UpdateDownloaded(path.to_string_lossy().to_string()));
                                    }
                                });
                                cx.notify();
                            })),
                        )
                    }),
            );
        }
        if let Some(msg) = &update.error {
            let _ = msg;
        }
        let mut recently = self.card("About.Update", "About.Update.Sub", update_col, cx);
        let _ = &mut recently;
        col = col.child(recently);
        col = col.child(self.card(
            "About.QQGroup",
            "About.QQGroup.Sub",
            div().text_size(px(13.)).child(tf("About.QQGroup.Content", &[&config.qq_group])),
            cx,
        ));
        col.into_any_element()
    }
}

fn update_downloaded_path(this: &SettingsWindow) -> Option<&PathBuf> {
    this.update_downloaded.as_ref()
}

fn align_from_idx(idx: usize) -> ItemHorizontalAlignment {
    match idx {
        0 => ItemHorizontalAlignment::Left,
        1 => ItemHorizontalAlignment::Center,
        _ => ItemHorizontalAlignment::Right,
    }
}

fn slider_event_value(event: &SliderEvent) -> f32 {
    let value = match event {
        SliderEvent::Change(value) | SliderEvent::Release(value) => value,
    };
    match value {
        SliderValue::Single(v) => *v,
        SliderValue::Range(_, end) => *end,
    }
}

fn parse_hex(hex: &str) -> u32 {
    let s = hex.trim_start_matches('#');
    let mut value = u32::from_str_radix(s, 16).unwrap_or(0x8A8F98);
    value |= 0xff000000;
    // gpui rgba() 接受 0xRRGGBBAA
    ((value & 0xff) << 24) | ((value >> 24) & 0xff) | (value & 0x00ffff00)
}

fn key_display(key: &str) -> String {
    if key.len() == 1 {
        key.to_uppercase()
    } else {
        let mut chars = key.chars();
        match chars.next() {
            Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
            None => key.to_string(),
        }
    }
}

fn key_to_vk(key: &str) -> Option<i32> {
    if key.len() == 1 {
        let b = key.as_bytes()[0];
        if b.is_ascii_digit() {
            return Some(0x30 + (b - b'0') as i32);
        }
        if b.is_ascii_lowercase() {
            return Some(0x41 + (b - b'a') as i32);
        }
    }
    if key.starts_with('f') && key.len() >= 2 && key.len() <= 3 {
        if let Ok(n) = key[1..].parse::<i32>() {
            if (1..=12).contains(&n) {
                return Some(0x70 + n - 1);
            }
        }
    }
    match key {
        "space" => Some(0x20),
        "enter" => Some(0x0D),
        "tab" => Some(0x09),
        "backspace" => Some(0x08),
        "delete" => Some(0x2E),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" => Some(0x21),
        "pagedown" => Some(0x22),
        "up" => Some(0x26),
        "down" => Some(0x28),
        "left" => Some(0x25),
        "right" => Some(0x27),
        "-" => Some(0xBD),
        "=" => Some(0xBB),
        "[" => Some(0xDB),
        "]" => Some(0xDD),
        "\\" => Some(0xDC),
        ";" => Some(0xBA),
        "'" => Some(0xDE),
        "," => Some(0xBC),
        "." => Some(0xBE),
        "/" => Some(0xBF),
        "`" => Some(0xC0),
        _ => None,
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let viewport = window.viewport_size();
        let pages = [
            (SettingsPage::General, "Settings.General"),
            (SettingsPage::Appearance, "Settings.Appearance"),
            (SettingsPage::Data, "Settings.Data"),
            (SettingsPage::Launcher, "Settings.Launcher"),
            (SettingsPage::Todo, "Settings.Todo"),
            (SettingsPage::Note, "Settings.Note"),
            (SettingsPage::Clipboard, "Settings.Clipboard"),
            (SettingsPage::Tools, "Settings.Tools"),
            (SettingsPage::Wallpaper, "Settings.Wallpaper"),
            (SettingsPage::About, "Settings.About"),
        ];
        let selected_idx = pages
            .iter()
            .position(|(p, _)| *p == self.page)
            .unwrap_or(0);
        // 参照 Argus `section_rail`：选中背景卡片 + 蓝色 3×18 竖条，随页面切换在
        // Fluent move 曲线上滑动（250ms）；图标 + 文本与 Argus 侧边导航一致。
        let nav_item_h = 36.0f32;
        let nav_gap = 2.0f32;
        let mark_y = gpui_kit::base::motion::transition(
            SharedString::from("settings-nav-mark"),
            selected_idx as f32 * (nav_item_h + nav_gap),
            gpui_kit::base::motion::Transition::new(Duration::from_millis(250)),
            window,
            cx,
        );
        let accent = ui::accent_color(cx);
        let hover = ui::hover_bg(cx);
        let nav_mark_bg = ui::layer_strong(cx);
        let nav_mark_border = ui::stroke_strong_bg(cx);
        let nav_text = colors.foreground;
        let nav_muted = ui::text_muted(cx);
        let mut nav = div()
            .id("settings-nav")
            .relative()
            .w(px(208.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(nav_gap))
            .p(px(8.))
            .border_r_1()
            .border_color(ui::stroke_bg(cx))
            .child(
                div()
                    .absolute()
                    .left(px(6.))
                    .right(px(6.))
                    .top(px(8. + mark_y))
                    .h(px(nav_item_h))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(nav_mark_border)
                    .bg(nav_mark_bg)
                    .child(
                        div()
                            .absolute()
                            .left(px(0.))
                            .top(px(9.))
                            .w(px(3.))
                            .h(px(18.))
                            .rounded(px(1.5))
                            .bg(accent),
                    ),
            );
        for (page, label_key) in pages {
            let selected = self.page == page;
            let icon = settings_page_icon(page);
            nav = nav.child(
                div()
                    .id(format!("nav-{:?}", page as u8))
                    .relative()
                    .h(px(nav_item_h))
                    .px(px(12.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(6.))
                    .text_size(px(13.))
                    .text_color(if selected { nav_text } else { nav_muted })
                    .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .when(!selected, |d| d.hover(move |st| st.bg(hover).text_color(nav_text)))
                    .cursor_pointer()
                    .child(img(icon).w(px(18.)).h(px(18.)).flex_shrink_0())
                    .child(t(label_key))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.page = page;
                        this.message = None;
                        this.open_dropdown = None;
                        cx.notify();
                    })),
            );
        }

        let content = div()
            .id("settings-content")
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .my(px(8.))
            .mr(px(8.))
            .rounded(px(8.))
            .bg(ui::paper_bg(cx))
            .overflow_y_scroll()
            .p(px(16.))
            .child(self.render_page(cx));

        let mut root = div()
            .id("settings-root")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(ui::window_bg(cx))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                this.on_key_down(event, cx);
            }))
            .children(ui::frame_layer(cx))
            .child(ui::title_bar(&self.title(), ui::TitleButtons::Full, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h(px(0.))
                    .child(nav)
                    .child(content),
            );

        // 下拉框浮层（窗口级，位于内容之上、弹窗之下）
        if let Some(dropdown) = &self.open_dropdown {
            let (ax, ay, aw, ah) = dropdown.anchor.unwrap_or((60.0, 90.0, 180.0, 32.0));
            let width = aw.max(180.0);
            let vw = f32::from(viewport.width);
            let vh = f32::from(viewport.height);
            let list_h = dropdown.options.len() as f32 * 32.0 + 12.0;
            let below = ay + ah + 4.0;
            let x = ax.min(vw - width - 8.0).max(8.0);
            let y = if below + list_h > vh - 8.0 {
                (ay - 4.0 - list_h).max(8.0)
            } else {
                below
            };
            let list_bg = ui::flyout_bg(cx);
            let list_border = ui::stroke_strong_bg(cx);
            let item_hover = ui::hover_bg(cx);
            let item_selected_bg = ui::hover_bg(cx);
            let option_text = colors.foreground;
            root = root.child(
                div()
                    .id("settings-dropdown-backdrop")
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w(viewport.width)
                    .h(viewport.height)
                    .occlude()
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                        this.open_dropdown = None;
                        cx.notify();
                    })),
            );
            let mut list = div()
                .id("settings-dropdown-list")
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(width))
                .bg(list_bg)
                .border_1()
                .border_color(list_border)
                .rounded(px(6.))
                .p(px(4.))
                .flex()
                .flex_col()
                .gap(px(1.))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            for (idx, (label, selected)) in dropdown.options.iter().enumerate() {
                list = list.child(
                    div()
                        .id(format!("settings-dropdown-option-{}", idx))
                        .relative()
                        .h(px(32.))
                        .px(px(12.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .rounded(px(4.))
                        .text_size(px(13.))
                        .text_color(option_text)
                        .when(*selected, move |d| d.bg(item_selected_bg))
                        .hover(move |st| st.bg(item_hover))
                        .cursor_pointer()
                        .when(*selected, move |d| {
                            d.child(
                                div()
                                    .w(px(3.))
                                    .h(px(16.))
                                    .rounded(px(1.5))
                                    .bg(accent),
                            )
                        })
                        .child(label.clone())
                        .on_click(cx.listener({
                            let on_select = dropdown.on_select.clone();
                            let idx = idx;
                            move |this, _: &ClickEvent, _window, cx| {
                                this.open_dropdown = None;
                                on_select(this, idx, cx);
                                cx.notify();
                            }
                        })),
                );
            }
            root = root.child(list);
        }

        // 消息弹窗
        if let Some((title, message)) = &self.message {
            root = root.child(
                div()
                    .id("msg-modal")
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
                            .w(px(420.))
                            .p(px(16.))
                            .rounded(px(10.))
                            .bg(colors.popover)
                            .border_1()
                            .border_color(colors.border)
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .child(ui::section_title(title.clone(), cx))
                            .child(div().text_size(px(13.)).child(message.clone()))
                            .child(
                                div().flex().flex_row().justify_end().child(
                                    ui::button("msg-ok", t("Dialog.Ok"), ui::ButtonKind::Primary, cx)
                                        .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                            let restart = this.message.as_ref().map(|(_, m)| m.contains(&t("Data.Import.Done"))).unwrap_or(false);
                                            this.message = None;
                                            if restart {
                                                this.confirm = Some((
                                                    ConfirmKind::Restart,
                                                    t("Dialog.RestartTitle"),
                                                    t("Dialog.RestartContent"),
                                                ));
                                            }
                                            cx.notify();
                                        })),
                                ),
                            ),
                    ),
            );
        }

        // 确认弹窗
        if let Some((_kind, title, message)) = &self.confirm {
            let confirm_label = match _kind {
                ConfirmKind::DeleteData => t("Dialog.Delete"),
                ConfirmKind::ImportData => t("Dialog.Ok"),
                ConfirmKind::Restart => t("Dialog.RestartNow"),
                ConfirmKind::EnableCloud(..) => t("Dialog.Ok"),
            };
            root = root.child(
                div()
                    .id("confirm-modal")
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
                            .w(px(420.))
                            .p(px(16.))
                            .rounded(px(10.))
                            .bg(colors.popover)
                            .border_1()
                            .border_color(colors.border)
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .child(ui::section_title(title.clone(), cx))
                            .child(div().text_size(px(13.)).child(message.clone()))
                            .child(
                                div().flex().flex_row().justify_end().gap(px(8.))
                                    .child(ui::button("confirm-cancel", t("Dialog.Cancel"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                        this.confirm = None;
                                        cx.notify();
                                    })))
                                    .child(ui::button("confirm-ok", confirm_label, ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        let Some((kind, _, _)) = this.confirm.take() else { return };
                                        match kind {
                                            ConfirmKind::DeleteData => {
                                                let selected: Vec<String> = this.delete_checks.iter().filter(|(_, v)| **v).map(|(k, _)| k.clone()).collect();
                                                let config_selected = selected.iter().any(|k| k == "config");
                                                data_ops::delete_data(&selected);
                                                this.host.reload_all_after_import();
                                                this.message = Some((t("Dialog.Info"), t("Data.Delete.Done")));
                                                if config_selected {
                                                    this.confirm = Some((ConfirmKind::Restart, t("Dialog.RestartTitle"), t("Dialog.RestartContent")));
                                                }
                                            }
                                            ConfirmKind::ImportData => {}
                                            ConfirmKind::EnableCloud(is_todo, name_val, pwd_val) => {
                                                if is_todo {
                                                    let settings = this.host.settings_snapshot();
                                                    if settings.note_sync_name.trim().eq_ignore_ascii_case(&name_val) {
                                                        this.sync_status = t("Settings.NoteSync.NameDuplicate");
                                                        cx.notify();
                                                        return;
                                                    }
                                                }
                                                let host = this.host.clone();
                                                let _ = &host;
                                                cx.spawn_in(window, async move |this, cx| {
                                                    let name_bg = name_val.clone();
                                                    let pwd_bg = pwd_val.clone();
                                                    let verify = cx.background_executor().spawn(async move {
                                                        if is_todo {
                                                            Host::todo_verify_cloud(&name_bg, &pwd_bg)
                                                        } else {
                                                            Host::note_verify_cloud(&name_bg, &pwd_bg)
                                                        }
                                                    }).await;
                                                    let _ = this.update_in(cx, |this, _w, cx| {
                                                        match verify {
                                                            Ok(()) => {
                                                                let name_c = name_val.clone();
                                                                let pwd_c = pwd_val.clone();
                                                                this.host.update_settings(|st| {
                                                                    if is_todo {
                                                                        st.todo_note_name = name_c;
                                                                        st.todo_note_pwd = pwd_c;
                                                                        st.todo_cloud_sync_enabled = true;
                                                                    } else {
                                                                        st.note_sync_name = name_c;
                                                                        st.note_sync_pwd = pwd_c;
                                                                        st.note_cloud_sync_enabled = true;
                                                                    }
                                                                });
                                                                if is_todo {
                                                                    this.host.todo_enable_cloud(&name_val, &pwd_val);
                                                                    this.sync_status = t("Settings.TodoSync.Success");
                                                                } else {
                                                                    this.host.note_enable_cloud(&name_val, &pwd_val);
                                                                    this.sync_status = t("Settings.NoteSync.Success");
                                                                }
                                                            }
                                                            Err(e) => {
                                                                this.sync_status = e.message();
                                                            }
                                                        }
                                                        cx.notify();
                                                    });
                                                }).detach();
                                            }
                                            ConfirmKind::Restart => {
                                                if platform::restart_self() {
                                                    crate::app::exit_app(cx);
                                                }
                                            }
                                        }
                                        cx.notify();
                                    }))),
                            ),
                    ),
            );
        }
        root
    }
}
