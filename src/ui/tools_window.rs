//! 常用工具窗口：加解密、文本处理、格式化、其他常用。

use std::{
    cell::Cell,
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use chrono::{DateTime, Local, Utc};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::InteractiveElement as _;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::*;
use windows::Win32::Foundation::HWND;

use crate::{
    app::spawn_geometry_watcher,
    i18n::{t, tf},
    models::CryptoConfig,
    platform,
    services::{time_sync, wifi, wifi::WifiProfile},
    state::{Host, HostEvent},
    tools::{
        color::{color_output_text, hsv_to_rgb, rgb_to_hsv, Hsv, Rgb},
        crypto::{
            self, CipherMode, CryptoRequest, Encoding, OutputEncoding,
        },
        format as fmt,
        misc::{self, QrErrorLevel},
        text,
    },
    ui,
};

const CATEGORIES: [(&str, &str, &[(&str, &str)]); 4] = [
    (
        "crypto",
        "Tools.Cat.Crypto",
        &[("sm4", "Tools.Sm4"), ("aes", "Tools.Aes")],
    ),
    (
        "text",
        "Tools.Cat.Text",
        &[
            ("md5", "Tools.Md5"),
            ("url", "Tools.Url"),
            ("base64", "Tools.Base64"),
            ("newlineQuote", "Tools.NewlineQuote"),
            ("lineDedup", "Tools.LineDedup"),
            ("replace", "Tools.Replace"),
            ("case", "Tools.Case"),
            ("reverse", "Tools.Reverse"),
            ("camelSnake", "Tools.CamelSnake"),
            ("sort", "Tools.Sort"),
            ("trim", "Tools.Trim"),
            ("removeBlankLines", "Tools.RemoveBlankLines"),
        ],
    ),
    (
        "format",
        "Tools.Cat.Format",
        &[
            ("json", "Tools.Json"),
            ("xml", "Tools.Xml"),
            ("sql", "Tools.Sql"),
        ],
    ),
    (
        "misc",
        "Tools.Cat.Misc",
        &[
            ("lineSum", "Tools.LineSum"),
            ("curl", "Tools.Curl"),
            ("fileNames", "Tools.FileNames"),
            ("password", "Tools.Password"),
            ("uuid", "Tools.Uuid"),
            ("timestamp", "Tools.Timestamp"),
            ("colorPicker", "Tools.ColorPicker"),
            ("wifiPassword", "Tools.WifiPassword"),
            ("timeSync", "Tools.TimeSync"),
            ("qrCode", "Tools.QrCode"),
        ],
    ),
];

/// 工具页下拉框浮层状态（参照 Argus select）。
struct ToolsDropdownState {
    labels: Vec<String>,
    selected: usize,
    anchor: Option<(f32, f32, f32, f32)>,
    on_select: Rc<dyn Fn(&mut ToolsWindow, usize)>,
}

pub struct ToolsWindow {
    host: Host,
    hwnd: HWND,
    category: &'static str,
    tool: &'static str,
    tool_input: Entity<TextareaState>,
    tool_output: Entity<TextareaState>,
    pending_live_compute: bool,
    saved_inputs: HashMap<&'static str, String>,
    saved_outputs: HashMap<&'static str, String>,
    _subs: Vec<Subscription>,
    focus_handle: FocusHandle,

    // crypto
    key_input: Entity<InputState>,
    iv_input: Entity<InputState>,
    crypto_text_format: usize,
    crypto_mode: usize,
    crypto_key_format: usize,
    crypto_iv_format: usize,
    crypto_padding: usize,
    crypto_output_format: usize,
    crypto_upper: bool,
    crypto_multiline: bool,
    crypto_tab_field: bool,
    crypto_config_id: Option<String>,
    save_config_open: bool,
    config_name_input: Entity<InputState>,
    manage_config_open: bool,
    tool_message: Option<String>,

    // text
    md5_fmt: usize,
    quote_mode: usize,
    dedup_ignore_spaces: bool,
    replace_find_mode: usize,
    replace_with_mode: usize,
    replace_find_custom: Entity<InputState>,
    replace_with_custom: Entity<InputState>,
    case_mode: usize,
    reverse_mode: usize,
    camel_mode: usize,
    sort_mode: usize,

    // format
    xml_keep_decl: bool,

    // misc
    curl_url: Entity<InputState>,
    curl_headers: Entity<TextareaState>,
    curl_body: Entity<TextareaState>,
    curl_method: usize,
    curl_use_proxy: bool,
    curl_proxy_socks5: bool,
    curl_proxy_host: Entity<InputState>,
    curl_proxy_port: Entity<InputState>,
    curl_proxy_user: Entity<InputState>,
    curl_proxy_pass: Entity<InputState>,

    file_names_paths: Vec<String>,
    fn_keep_path: bool,
    fn_keep_ext: bool,
    fn_recurse: bool,

    pw_digits: bool,
    pw_lower: bool,
    pw_upper: bool,
    pw_symbols: bool,
    pw_length: usize,
    pw_count: usize,

    uuid_keep_hyphen: bool,
    uuid_upper: bool,
    uuid_count: usize,

    ts_direction: usize,
    ts_precision: usize,
    ts_format: usize,

    color_hsv: Hsv,
    color_rgb: Rgb,
    color_picking: bool,
    color_pick_result: Option<(u8, u8, u8)>,
    color_pad_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    color_hue_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    color_drag: u8,

    wifi_profiles: Vec<WifiProfile>,
    wifi_loading: bool,
    wifi_error: Option<String>,
    wifi_loaded_once: bool,
    wifi_dialog: Option<WifiProfile>,
    wifi_qr_png: Option<Vec<u8>>,
    wifi_qr_error: bool,
    wifi_menu: Option<(Point<Pixels>, WifiProfile)>,

    time_method: usize,
    time_server: usize,
    time_utc: Option<DateTime<Utc>>,
    time_fetched_at: Option<Instant>,
    time_status: String,
    time_status_error: bool,
    time_loading: bool,
    time_loaded_once: bool,

    qr_ecc: usize,
    qr_png: Option<Vec<u8>>,
    qr_status: String,
    qr_status_error: bool,
    open_dropdown: Option<ToolsDropdownState>,
}

impl ToolsWindow {
    pub fn new(host: Host, hwnd: HWND, window: &mut Window, cx: &mut Context<Self>) -> Self {
        ui::install_destroy_on_close(window, cx, crate::app::WindowKind::Tools);
        window.set_window_title(&format!("{} {}", crate::state::display_title(), t("Main.Tools")));
        let tool_input = cx.new(|cx| TextareaState::new(window, cx));
        let tool_output = cx.new(|cx| TextareaState::new(window, cx));
        let key_input = ui::new_input(window, cx, &t("Tools.Enc.KeyPlaceholder"), "");
        let iv_input = ui::new_input(window, cx, "IV", "");
        let config_name_input = ui::new_input(window, cx, &t("Tools.Enc.ConfigNamePlaceholder"), "");
        let replace_find_custom = ui::new_input(window, cx, "", "");
        let replace_with_custom = ui::new_input(window, cx, "", "");
        let curl_url = ui::new_input(window, cx, &t("Tools.Curl.UrlPlaceholder"), "");
        let curl_headers = cx.new(|cx| TextareaState::new(window, cx).placeholder(t("Tools.Curl.HeadersPlaceholder")));
        let curl_body = cx.new(|cx| TextareaState::new(window, cx).placeholder(t("Tools.Curl.BodyPlaceholder")));
        let curl_proxy_host = ui::new_input(window, cx, "127.0.0.1", "");
        let curl_proxy_port = ui::new_input(window, cx, "7890", "");
        let curl_proxy_user = ui::new_input(window, cx, "", "");
        let curl_proxy_pass = ui::new_input(window, cx, "", "");
        let focus_handle = cx.focus_handle();
        let mut subs = Vec::new();
        subs.push(cx.subscribe(&tool_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.pending_live_compute = true;
                cx.notify();
            }
        }));
        for input in [
            key_input.clone(),
            iv_input.clone(),
            replace_find_custom.clone(),
            replace_with_custom.clone(),
            curl_proxy_host.clone(),
            curl_proxy_port.clone(),
        ] {
            subs.push(cx.subscribe(&input, |_this, _, _: &InputEvent, cx| cx.notify()));
        }
        let this = Self {
            host: host.clone(),
            hwnd,
            category: "crypto",
            tool: "sm4",
            tool_input: tool_input.clone(),
            tool_output,
            pending_live_compute: false,
            saved_inputs: HashMap::new(),
            saved_outputs: HashMap::new(),
            _subs: subs,
            focus_handle,
            key_input,
            iv_input,
            crypto_text_format: 0,
            crypto_mode: 0,
            crypto_key_format: 0,
            crypto_iv_format: 0,
            crypto_padding: 0,
            crypto_output_format: 0,
            crypto_upper: false,
            crypto_multiline: false,
            crypto_tab_field: false,
            crypto_config_id: None,
            save_config_open: false,
            config_name_input,
            manage_config_open: false,
            tool_message: None,
            md5_fmt: 0,
            quote_mode: 0,
            dedup_ignore_spaces: false,
            replace_find_mode: 0,
            replace_with_mode: 0,
            replace_find_custom,
            replace_with_custom,
            case_mode: 0,
            reverse_mode: 0,
            camel_mode: 0,
            sort_mode: 0,
            xml_keep_decl: true,
            curl_url,
            curl_headers,
            curl_body,
            curl_method: 0,
            curl_use_proxy: false,
            curl_proxy_socks5: false,
            curl_proxy_host,
            curl_proxy_port,
            curl_proxy_user,
            curl_proxy_pass,
            file_names_paths: Vec::new(),
            fn_keep_path: true,
            fn_keep_ext: true,
            fn_recurse: true,
            pw_digits: true,
            pw_lower: true,
            pw_upper: true,
            pw_symbols: true,
            pw_length: 16,
            pw_count: 5,
            uuid_keep_hyphen: true,
            uuid_upper: false,
            uuid_count: 5,
            ts_direction: 0,
            ts_precision: 0,
            ts_format: 0,
            color_hsv: Hsv { h: 0.0, s: 1.0, v: 1.0 },
            color_rgb: Rgb { r: 255, g: 0, b: 0 },
            color_picking: false,
            color_pick_result: None,
            color_pad_bounds: Rc::new(Cell::new(None)),
            color_hue_bounds: Rc::new(Cell::new(None)),
            color_drag: 0,
            wifi_profiles: Vec::new(),
            wifi_loading: false,
            wifi_error: None,
            wifi_loaded_once: false,
            wifi_dialog: None,
            wifi_qr_png: None,
            wifi_qr_error: false,
            wifi_menu: None,
            time_method: 0,
            time_server: 0,
            time_utc: None,
            time_fetched_at: None,
            time_status: String::new(),
            time_status_error: false,
            time_loading: false,
            time_loaded_once: false,
            qr_ecc: 1,
            qr_png: None,
            qr_status: String::new(),
            qr_status_error: false,
            open_dropdown: None,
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
        spawn_geometry_watcher(crate::app::WindowKind::Tools, hwnd, window, cx);
        // 每秒刷新时间显示
        cx.spawn_in(window, async move |this, cx| loop {
            smol::Timer::after(Duration::from_millis(1000)).await;
            if this
                .update_in(cx, |_this, _window, cx| cx.notify())
                .is_err()
            {
                break;
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            smol::Timer::after(Duration::from_millis(60)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                window.focus(&this.focus_handle, cx);
            });
        })
        .detach();
        this
    }

    fn output_text(&self, cx: &App) -> String {
        self.tool_output.read(cx).value().to_string()
    }

    fn set_output(&mut self, window: &mut Window, cx: &mut Context<Self>, text: &str) {
        let normalized = text::normalize_output(text);
        self.tool_output
            .update(cx, |state, cx| state.set_value(normalized, window, cx));
        cx.notify();
    }

    fn set_output_error(&mut self, window: &mut Window, cx: &mut Context<Self>, err: &str) {
        let text = if err.starts_with('✗') {
            err.to_string()
        } else {
            format!("✗ {err}")
        };
        self.tool_output
            .update(cx, |state, cx| state.set_value(text, window, cx));
        cx.notify();
    }

    fn select_tool(&mut self, tool: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if self.tool == tool {
            return;
        }
        let input_val = self.tool_input.read(cx).value().to_string();
        let output_val = self.tool_output.read(cx).value().to_string();
        self.saved_inputs.insert(self.tool, input_val);
        self.saved_outputs.insert(self.tool, output_val);
        self.tool = tool;
        self.open_dropdown = None;
        self.category = CATEGORIES
            .iter()
            .find(|(_, _, tools)| tools.iter().any(|(id, _)| *id == tool))
            .map(|(cat, _, _)| *cat)
            .unwrap_or("crypto");
        let saved_in = self.saved_inputs.get(tool).cloned().unwrap_or_default();
        let saved_out = self.saved_outputs.get(tool).cloned().unwrap_or_default();
        self.tool_input.update(cx, |s, cx| s.set_value(saved_in, window, cx));
        self.tool_output.update(cx, |s, cx| s.set_value(saved_out, window, cx));
        if tool == "md5" || tool == "colorPicker" {
            self.pending_live_compute = true;
        }
        if tool == "wifiPassword" && !self.wifi_loaded_once {
            self.load_wifi(window, cx);
        }
        if tool == "timeSync" && !self.time_loaded_once {
            self.time_loaded_once = true;
            self.fetch_beijing_time(window, cx, true);
        }
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            if self.open_dropdown.is_some() {
                self.open_dropdown = None;
                cx.notify();
            } else if self.wifi_menu.is_some() {
                self.wifi_menu = None;
                cx.notify();
            } else if self.wifi_dialog.is_some() {
                self.wifi_dialog = None;
                cx.notify();
            } else if self.save_config_open || self.manage_config_open {
                self.save_config_open = false;
                self.manage_config_open = false;
                cx.notify();
            } else {
                platform::request_close_window(self.hwnd);
            }
        }
    }

    fn load_wifi(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.wifi_loading {
            return;
        }
        self.wifi_loading = true;
        self.wifi_error = None;
        self.wifi_loaded_once = true;
        cx.spawn_in(window, async move |this, cx| {
            let task = cx.background_executor().spawn(async move { wifi::get_all_profiles() });
            let result = task.await;
            let _ = this.update_in(cx, |this, _window, cx| {
                this.wifi_loading = false;
                match result {
                    Ok(list) => this.wifi_profiles = list,
                    Err(e) => {
                        this.wifi_error = Some(e);
                        this.wifi_profiles.clear();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_wifi_dialog(&mut self, profile: WifiProfile, cx: &mut Context<Self>) {
        let payload = misc::wifi_qr_payload(&profile.name, &profile.password, &profile.authentication, profile.is_hidden);
        match misc::qr_png_bytes(&payload, 260, QrErrorLevel::M) {
            Ok(png) => {
                self.wifi_qr_png = Some(png);
                self.wifi_qr_error = false;
            }
            Err(_) => {
                self.wifi_qr_png = None;
                self.wifi_qr_error = true;
            }
        }
        self.wifi_dialog = Some(profile);
        cx.notify();
    }

    fn fetch_beijing_time(&mut self, window: &mut Window, cx: &mut Context<Self>, silent: bool) {
        if self.time_loading {
            return;
        }
        self.time_loading = true;
        if !silent {
            self.time_status = t("Tools.Time.Fetching");
            self.time_status_error = false;
        }
        let (method, target) = self.time_target();
        let settings = self.host.settings_snapshot();
        cx.spawn_in(window, async move |this, cx| {
            let task = cx.background_executor().spawn(async move {
                time_sync::get_beijing_time(&settings, method, &target)
            });
            let result = task.await;
            let _ = this.update_in(cx, |this, _window, cx| {
                this.time_loading = false;
                match result {
                    Ok(res) => {
                        if !silent {
                            this.time_status = tf("Tools.Time.Fetched", &[&res.source]);
                            this.time_status_error = false;
                        }
                        this.time_utc = Some(res.utc);
                        this.time_fetched_at = Some(Instant::now());
                    }
                    Err(e) => {
                        if !silent {
                            this.time_status = e;
                            this.time_status_error = true;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn time_target(&self) -> (time_sync::SyncMethod, String) {
        if self.time_method == 0 {
            let idx = self.time_server.min(time_sync::NTP_SERVERS.len() - 1);
            (
                time_sync::SyncMethod::Ntp,
                time_sync::NTP_SERVERS[idx].1.to_string(),
            )
        } else {
            let idx = self.time_server.min(time_sync::HTTP_APIS.len() - 1);
            (
                time_sync::SyncMethod::Http,
                time_sync::HTTP_APIS[idx].1.to_string(),
            )
        }
    }

    fn sync_beijing_time(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.time_loading {
            return;
        }
        self.time_loading = true;
        self.time_status = t("Tools.Time.Fetching");
        self.time_status_error = false;
        let (method, target) = self.time_target();
        let settings = self.host.settings_snapshot();
        cx.spawn_in(window, async move |this, cx| {
            let task = cx.background_executor().spawn(async move {
                let res = match time_sync::get_beijing_time(&settings, method, &target) {
                    Ok(res) => res,
                    Err(e) => return Err((false, e)),
                };
                match time_sync::apply_system_time(res.utc) {
                    Ok(()) => Ok(res),
                    Err(e) => Err((true, e)),
                }
            });
            let result = task.await;
            let _ = this.update_in(cx, |this, _window, cx| {
                this.time_loading = false;
                match result {
                    Ok(res) => {
                        this.time_utc = Some(res.utc);
                        this.time_fetched_at = Some(Instant::now());
                        this.time_status = t("Tools.Time.SyncSuccess");
                        this.time_status_error = false;
                    }
                    Err((is_apply, e)) => {
                        this.time_status = if is_apply {
                            tf("Tools.Time.SyncFailed", &[&e])
                        } else {
                            e
                        };
                        this.time_status_error = true;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn update_color_from_pointer(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        if self.color_drag == 1 {
            if let Some(bounds) = self.color_pad_bounds.get() {
                let w = f32::from(bounds.size.width).max(1.0);
                let h = f32::from(bounds.size.height).max(1.0);
                let x = (f32::from(pos.x) - f32::from(bounds.origin.x)) / w;
                let y = (f32::from(pos.y) - f32::from(bounds.origin.y)) / h;
                let mut hsv = self.color_hsv;
                hsv.s = x.clamp(0.0, 1.0) as f64;
                hsv.v = (1.0 - y).clamp(0.0, 1.0) as f64;
                self.color_hsv = hsv;
                self.color_rgb = hsv_to_rgb(hsv);
                self.pending_live_compute = true;
                cx.notify();
            }
        } else if self.color_drag == 2 {
            if let Some(bounds) = self.color_hue_bounds.get() {
                let w = f32::from(bounds.size.width).max(1.0);
                let x = (f32::from(pos.x) - f32::from(bounds.origin.x)) / w;
                let mut hsv = self.color_hsv;
                hsv.h = (x.clamp(0.0, 1.0) as f64) * 360.0;
                self.color_hsv = hsv;
                self.color_rgb = hsv_to_rgb(hsv);
                self.pending_live_compute = true;
                cx.notify();
            }
        }
    }

    fn run_current_tool(&mut self, window: &mut Window, cx: &mut Context<Self>, action: usize) {
        match self.tool {
            "sm4" | "aes" => {
                let algo = if self.tool == "aes" { crypto::Algo::Aes } else { crypto::Algo::Sm4 };
                let formats = [Encoding::Utf8, Encoding::Hex, Encoding::Base64];
                let modes = [
                    CipherMode::Cbc,
                    CipherMode::Ecb,
                    CipherMode::Cfb,
                    CipherMode::Ofb,
                    CipherMode::Ctr,
                    CipherMode::Gcm,
                ];
                let pad_labels = [
                    "Tools.Enc.Pkcs5",
                    "Tools.Enc.Pkcs7",
                    "Tools.Enc.Zeros",
                    "Tools.Enc.Iso10126",
                    "Tools.Enc.AnsiX923",
                    "Tools.Enc.Iso7816",
                    "Tools.Enc.NoPadding",
                ];
                let input = self.tool_input.read(cx).value().to_string();
                let key_text = self.key_input.read(cx).value().to_string();
                let iv_text = self.iv_input.read(cx).value().to_string();
                let text_format = formats[self.crypto_text_format.min(2)];
                let key_format = formats[self.crypto_key_format.min(2)];
                let iv_format = formats[self.crypto_iv_format.min(2)];
                let mode = modes[self.crypto_mode.min(5)];
                let padding = crypto::Padding::from_label(pad_labels[self.crypto_padding.min(6)]);
                let output_format = if self.crypto_output_format == 1 {
                    OutputEncoding::Base64
                } else {
                    OutputEncoding::Hex
                };
                let encrypt = action == 0;
                let req = CryptoRequest {
                    algo,
                    mode,
                    padding,
                    text_format,
                    key_format,
                    iv_format,
                    output_format,
                    input_text: String::new(),
                    key_text: key_text.clone(),
                    iv_text: iv_text.clone(),
                    upper: self.crypto_upper,
                    encrypt,
                };
                let transform_one = |text: &str| -> Result<String, String> {
                    let mut r = req.clone();
                    r.input_text = text.to_string();
                    crypto::transform(&r)
                };
                if self.crypto_multiline {
                    let lines = text::split_lines_owned(&input);
                    let mut out_lines = Vec::new();
                    for (idx, raw) in lines.iter().enumerate() {
                        let line = raw.trim();
                        if line.is_empty() {
                            out_lines.push(String::new());
                            continue;
                        }
                        if self.crypto_tab_field && line.contains('\t') {
                            let fields: Vec<&str> = line.split('\t').collect();
                            let mut out_fields = Vec::new();
                            let mut failed = None;
                            for field in fields {
                                match transform_one(field) {
                                    Ok(v) => out_fields.push(v),
                                    Err(e) => {
                                        failed = Some(format!(
                                            "[第{}行失败: {}]",
                                            idx + 1,
                                            e
                                        ));
                                        break;
                                    }
                                }
                            }
                            if let Some(err) = failed {
                                out_lines.push(err);
                            } else {
                                out_lines.push(out_fields.join("\t"));
                            }
                        } else {
                            match transform_one(line) {
                                Ok(v) => out_lines.push(v),
                                Err(e) => out_lines.push(format!("[第{}行失败: {}]", idx + 1, e)),
                            }
                        }
                    }
                    let result = out_lines.join("\r\n");
                    self.tool_output.update(cx, |s, cx| s.set_value(result, window, cx));
                    cx.notify();
                } else {
                    match transform_one(&input) {
                        Ok(v) => self.set_output(window, cx, &v),
                        Err(e) => self.set_output_error(window, cx, &e),
                    }
                }
            }
            "md5" => {
                let input = self.tool_input.read(cx).value().to_string();
                if input.is_empty() {
                    self.set_output(window, cx, "");
                } else {
                    let out = text::md5_format(&input, self.md5_fmt as u32);
                    self.set_output(window, cx, &out);
                }
            }
            "url" => {
                let input = self.tool_input.read(cx).value().to_string();
                let out = if action == 0 {
                    text::url_encode(&input)
                } else {
                    text::url_decode(&input)
                };
                self.set_output(window, cx, &out);
            }
            "base64" => {
                let input = self.tool_input.read(cx).value().to_string();
                if action == 0 {
                    self.set_output(window, cx, &text::base64_encode(&input));
                } else {
                    match text::base64_decode(&input) {
                        Ok(v) => self.set_output(window, cx, &v),
                        Err(e) => self.set_output_error(window, cx, &e),
                    }
                }
            }
            "newlineQuote" => {
                let input = self.tool_input.read(cx).value().to_string();
                let out = if self.quote_mode == 0 {
                    text::quote_to_quoted(&input)
                } else {
                    text::quote_to_lines(&input)
                };
                self.set_output(window, cx, &out);
            }
            "lineDedup" => {
                let input = self.tool_input.read(cx).value().to_string();
                let out = text::line_dedup(&input, self.dedup_ignore_spaces);
                self.set_output(window, cx, &out);
            }
            "replace" => {
                let input = self.tool_input.read(cx).value().to_string();
                let find_mode = match self.replace_find_mode {
                    0 => text::ReplaceMode::NewLine,
                    1 => text::ReplaceMode::Space,
                    _ => text::ReplaceMode::Custom,
                };
                let with_mode = match self.replace_with_mode {
                    0 => text::ReplaceMode::NewLine,
                    1 => text::ReplaceMode::Space,
                    2 => text::ReplaceMode::Delete,
                    _ => text::ReplaceMode::Custom,
                };
                let find_custom = self.replace_find_custom.read(cx).value().to_string();
                let with_custom = self.replace_with_custom.read(cx).value().to_string();
                match text::string_replace(&input, find_mode, &find_custom, with_mode, &with_custom) {
                    Ok(v) => self.set_output(window, cx, &v),
                    Err(e) => self.set_output_error(window, cx, &e),
                }
            }
            "case" => {
                let input = self.tool_input.read(cx).value().to_string();
                let out = if self.case_mode == 0 {
                    text::case_upper(&input)
                } else {
                    text::case_lower(&input)
                };
                self.set_output(window, cx, &out);
            }
            "reverse" => {
                let input = self.tool_input.read(cx).value().to_string();
                let out = if self.reverse_mode == 0 {
                    text::reverse_all(&input)
                } else {
                    text::reverse_per_line(&input)
                };
                self.set_output(window, cx, &out);
            }
            "camelSnake" => {
                let input = self.tool_input.read(cx).value().to_string();
                let out = if self.camel_mode == 0 {
                    text::to_snake(&input)
                } else {
                    text::to_camel(&input)
                };
                self.set_output(window, cx, &out);
            }
            "sort" => {
                let input = self.tool_input.read(cx).value().to_string();
                let mode = match self.sort_mode {
                    0 => text::SortMode::AlphaAsc,
                    1 => text::SortMode::AlphaDesc,
                    2 => text::SortMode::NumAsc,
                    3 => text::SortMode::NumDesc,
                    4 => text::SortMode::LenAsc,
                    5 => text::SortMode::LenDesc,
                    _ => text::SortMode::Random,
                };
                self.set_output(window, cx, &text::sort_lines(&input, mode));
            }
            "trim" => {
                let input = self.tool_input.read(cx).value().to_string();
                self.set_output(window, cx, &text::trim_lines(&input));
            }
            "removeBlankLines" => {
                let input = self.tool_input.read(cx).value().to_string();
                self.set_output(window, cx, &text::remove_blank_lines(&input));
            }
            "json" => {
                let input = self.tool_input.read(cx).value().to_string();
                match action {
                    0 | 1 => match fmt::json_format(&input, action == 0) {
                        Ok(v) => self.set_output(window, cx, &v),
                        Err(e) if e == "EMPTY" => self.set_output(window, cx, &t("Tools.Json.ErrEmpty")),
                        Err(e) => self.set_output_error(window, cx, &e),
                    },
                    2 => self.set_output(window, cx, &fmt::json_escape(&input)),
                    _ => self.set_output(window, cx, &fmt::json_unescape(&input)),
                }
            }
            "xml" => {
                let input = self.tool_input.read(cx).value().to_string();
                match action {
                    0 => match fmt::xml_format(&input) {
                        Ok(v) => self.set_output(window, cx, &v),
                        Err(e) => self.set_output_error(window, cx, &e),
                    },
                    1 => match fmt::xml_compress(&input, self.xml_keep_decl) {
                        Ok(v) => self.set_output(window, cx, &v),
                        Err(e) => self.set_output_error(window, cx, &e),
                    },
                    2 => self.set_output(window, cx, &fmt::xml_escape_entities(&input)),
                    _ => self.set_output(window, cx, &fmt::xml_unescape_entities(&input)),
                }
            }
            "sql" => {
                let input = self.tool_input.read(cx).value().to_string();
                let out = if action == 0 {
                    fmt::sql_format(&input)
                } else {
                    fmt::sql_compress(&input)
                };
                self.set_output(window, cx, &out);
            }
            "lineSum" => {
                let input = self.tool_input.read(cx).value().to_string();
                let res = misc::line_sum(&input);
                self.set_output(window, cx, &format!(
                    "{}\r\n{}",
                    res.sum_text,
                    tf("Tools.LineSum.Info", &[&res.parsed.to_string(), &res.skipped.to_string()])
                ));
            }
            "curl" => {
                let methods = ["GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS"];
                let params = misc::CurlParams {
                    url: self.curl_url.read(cx).value().to_string(),
                    method: methods[self.curl_method.min(6)].to_string(),
                    headers: self.curl_headers.read(cx).value().to_string(),
                    body: self.curl_body.read(cx).value().to_string(),
                    use_proxy: self.curl_use_proxy,
                    proxy_socks5: self.curl_proxy_socks5,
                    proxy_host: self.curl_proxy_host.read(cx).value().to_string(),
                    proxy_port: self.curl_proxy_port.read(cx).value().to_string(),
                    proxy_user: self.curl_proxy_user.read(cx).value().to_string(),
                    proxy_password: self.curl_proxy_pass.read(cx).value().to_string(),
                };
                self.set_output(window, cx, &misc::generate_curl(&params));
            }
            "fileNames" => {
                let paths = self.file_names_paths.clone();
                let files = misc::collect_file_names(
                    &paths,
                    self.fn_keep_path,
                    self.fn_keep_ext,
                    self.fn_recurse,
                );
                self.set_output(window, cx, &files.join("\r\n"));
            }
            "password" => match misc::generate_passwords(
                self.pw_digits,
                self.pw_lower,
                self.pw_upper,
                self.pw_symbols,
                self.pw_length,
                self.pw_count,
            ) {
                Ok(list) => self.set_output(window, cx, &list.join("\r\n")),
                Err(key) => self.set_output_error(window, cx, &t(&key)),
            },
            "uuid" => {
                let list = misc::generate_uuids(self.uuid_count, self.uuid_keep_hyphen, self.uuid_upper);
                self.set_output(window, cx, &list.join("\r\n"));
            }
            "timestamp" => {
                let input = self.tool_input.read(cx).value().to_string();
                let format_key = misc::TIME_FORMATS[self.ts_format.min(5)];
                let result = if self.ts_direction == 0 {
                    misc::timestamp_to_time(&input, format_key)
                } else {
                    misc::time_to_timestamp(&input, self.ts_precision == 1)
                };
                match result {
                    Ok(v) => self.set_output(window, cx, &v),
                    Err(e) => {
                        let msg = if e.starts_with("Tools.") { t(&e) } else { e };
                        self.set_output_error(window, cx, &msg);
                    }
                }
            }
            "qrCode" => {
                let content = self.tool_input.read(cx).value().to_string();
                if content.is_empty() {
                    self.qr_png = None;
                    self.qr_status = t("Tools.Qr.ErrEmpty");
                    self.qr_status_error = true;
                } else {
                    let level = [QrErrorLevel::L, QrErrorLevel::M, QrErrorLevel::Q, QrErrorLevel::H]
                        [self.qr_ecc.min(3)];
                    match misc::qr_png_bytes(&content, 320, level) {
                        Ok(png) => {
                            self.qr_png = Some(png);
                            self.qr_status = tf("Tools.Qr.Generated", &[&content.chars().count().to_string()]);
                            self.qr_status_error = false;
                        }
                        Err(_) => {
                            self.qr_png = None;
                            self.qr_status = t("Tools.Qr.ErrTooLong");
                            self.qr_status_error = true;
                        }
                    }
                }
                cx.notify();
            }
            _ => {}
        }
    }
}

fn option_chips(
    id_prefix: &str,
    labels: Vec<String>,
    selected: usize,
    on_select: impl Fn(&mut ToolsWindow, usize) + 'static,
    cx: &mut Context<ToolsWindow>,
) -> AnyElement {
    let text = cx.theme().colors.foreground;
    let muted = ui::text_muted(cx);
    let bg = ui::control_bg(cx);
    let border = ui::stroke_strong_bg(cx);
    let hover = ui::hover_bg(cx);
    let hover_border = ui::stroke_strong_bg(cx);
    let display = labels.get(selected).cloned().unwrap_or_default();
    let anchor_cell: Rc<Cell<Option<(f32, f32, f32, f32)>>> = Rc::new(Cell::new(None));
    let anchor_canvas = anchor_cell.clone();
    let on_select: Rc<dyn Fn(&mut ToolsWindow, usize)> = Rc::new(on_select);
    let on_select_click = on_select.clone();
    let labels_click = labels.clone();
    let selected_click = selected;
    div()
        .id(format!("select-{}", id_prefix))
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .h(px(30.))
        .min_w(px(170.))
        .px(px(10.))
        .pr(px(8.))
        .gap(px(8.))
        .rounded(px(4.))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(text)
        .text_size(px(12.))
        .self_start()
        .cursor_pointer()
        .hover(move |st| st.bg(hover).border_color(hover_border))
        .child(div().flex_1().min_w(px(0.)).truncate().child(display))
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
        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
            this.open_dropdown = Some(ToolsDropdownState {
                labels: labels_click.clone(),
                selected: selected_click,
                anchor: anchor_cell.get(),
                on_select: on_select_click.clone(),
            });
            cx.notify();
        }))
        .into_any_element()
}

fn check_chip(
    id: &str,
    label: String,
    checked: bool,
    on_click: impl Fn(&mut ToolsWindow, &mut Context<ToolsWindow>) + 'static,
    cx: &mut Context<ToolsWindow>,
) -> AnyElement {
    let accent = ui::accent_color(cx);
    let on_accent = ui::on_accent(cx);
    let border = if checked { accent } else { ui::stroke_strong_bg(cx) };
    let bg = if checked { accent } else { ui::control_bg(cx) };
    let hover = ui::hover_bg(cx);
    div()
        .id(id.to_string())
        .flex()
        .flex_row()
        .items_center()
        .gap(px(7.))
        .px(px(4.))
        .py(px(3.))
        .rounded(px(4.))
        .hover(move |st| st.bg(hover))
        .cursor_pointer()
        .text_size(px(12.))
        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
            on_click(this, cx);
            cx.notify();
        }))
        .child(
            div()
                .size(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .border_1()
                .border_color(border)
                .bg(bg)
                .text_size(px(11.))
                .text_color(on_accent)
                .child(if checked { "✓" } else { "" }),
        )
        .child(label)
        .into_any_element()
}

impl ToolsWindow {
    fn copy_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        ui::button("tool-copy", t("Tools.CopyResult"), ui::ButtonKind::Secondary, cx)
            .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                this.copy_output(cx);
                cx.notify();
            }))
    }

    fn copy_output(&mut self, cx: &mut Context<Self>) {
        let text = if self.tool == "qrCode" {
            self.tool_input.read(cx).value().to_string()
        } else {
            self.tool_output.read(cx).value().to_string()
        };
        if !text.is_empty() {
            platform::clipboard::set_text(&text);
        }
    }

    fn render_tool_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let title_key = CATEGORIES
            .iter()
            .flat_map(|(_, _, tools)| tools.iter())
            .find(|(id, _)| *id == self.tool)
            .map(|(_, key)| *key)
            .unwrap_or("Tools.Sm4");
        let section_title = ui::section_title(t(title_key), cx);
        let input_area = div().child(Textarea::new(&self.tool_input).h(px(110.)).w_full());
        let output_area = div().child(Textarea::new(&self.tool_output).h(px(110.)).w_full().readonly(true));
        let copy_btn = || ui::button("tool-copy", t("Tools.CopyResult"), ui::ButtonKind::Secondary, cx)
            .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                this.copy_output(cx);
                cx.notify();
            }));
        let out_section = div().flex().flex_col().gap(px(4.))
            .child(ui::section_title(t("Tools.Enc.Output"), cx))
            .child(output_area)
            .child(div().flex().flex_row().justify_end().child(self.copy_button(cx)));

        let mut page = div().flex().flex_col().gap(px(6.)).w_full().max_w(px(860.));
        match self.tool {
            "sm4" | "aes" => {
                let algo = if self.tool == "aes" { "aes" } else { "sm4" };
                let configs = self.host.crypto_configs_for_algo(algo);
                let mut config_row = div().flex().flex_row().flex_wrap().gap(px(4.)).items_center();
                config_row = config_row.child(
                    div()
                        .id("crypto-config-none")
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(5.))
                        .border_1()
                        .border_color(if self.crypto_config_id.is_none() { colors.primary } else { colors.border })
                        .cursor_pointer()
                        .text_size(px(12.))
                        .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                            this.crypto_config_id = None;
                            cx.notify();
                        }))
                        .child(t("Tools.Enc.ConfigNone")),
                );
                for cfg in &configs {
                    let selected = self.crypto_config_id.as_deref() == Some(cfg.id.as_str());
                    let cfg_id = cfg.id.clone();
                    config_row = config_row.child(
                        div()
                            .id(format!("crypto-config-{}", cfg.id))
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(5.))
                            .border_1()
                            .border_color(if selected { colors.primary } else { colors.border })
                            .cursor_pointer()
                            .text_size(px(12.))
                            .child(cfg.name.clone())
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                if let Some(cfg) = this
                                    .host
                                    .crypto_configs_snapshot()
                                    .configs
                                    .into_iter()
                                    .find(|c| c.id == cfg_id)
                                {
                                    this.crypto_text_format = ["Tools.Enc.Utf8", "Tools.Enc.Hex", "Tools.Enc.Base64"]
                                        .iter()
                                        .position(|k| *k == cfg.text_format)
                                        .unwrap_or(0);
                                    this.crypto_mode = ["Tools.Enc.CBC", "Tools.Enc.ECB", "Tools.Enc.CFB", "Tools.Enc.OFB", "Tools.Enc.CTR", "Tools.Enc.GCM"]
                                        .iter()
                                        .position(|k| *k == cfg.mode)
                                        .unwrap_or(0);
                                    this.crypto_key_format = ["Tools.Enc.Utf8", "Tools.Enc.Hex", "Tools.Enc.Base64"]
                                        .iter()
                                        .position(|k| *k == cfg.key_format)
                                        .unwrap_or(0);
                                    this.crypto_iv_format = ["Tools.Enc.Utf8", "Tools.Enc.Hex", "Tools.Enc.Base64"]
                                        .iter()
                                        .position(|k| *k == cfg.iv_format)
                                        .unwrap_or(0);
                                    this.crypto_padding = [
                                        "Tools.Enc.Pkcs5",
                                        "Tools.Enc.Pkcs7",
                                        "Tools.Enc.Zeros",
                                        "Tools.Enc.Iso10126",
                                        "Tools.Enc.AnsiX923",
                                        "Tools.Enc.Iso7816",
                                        "Tools.Enc.NoPadding",
                                    ]
                                    .iter()
                                    .position(|k| *k == cfg.padding)
                                    .unwrap_or(0);
                                    this.crypto_output_format = if cfg.output_format == "Tools.Enc.Base64" { 1 } else { 0 };
                                    this.crypto_upper = cfg.upper;
                                    let key = cfg.key.clone();
                                    let iv = cfg.iv.clone();
                                    this.key_input.update(cx, |s, cx| s.set_value(key.clone(), window, cx));
                                    this.iv_input.update(cx, |s, cx| s.set_value(iv.clone(), window, cx));
                                    this.crypto_config_id = Some(cfg.id.clone());
                                }
                                cx.notify();
                            })),
                    );
                }
                config_row = config_row
                    .child(
                        ui::button("crypto-save-cfg", t("Tools.Enc.SaveConfig"), ui::ButtonKind::Secondary, cx)
                            .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                this.save_config_open = true;
                                cx.notify();
                            })),
                    )
                    .child(
                        ui::button("crypto-manage-cfg", t("Tools.Enc.ManageConfig"), ui::ButtonKind::Secondary, cx)
                            .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                this.manage_config_open = true;
                                cx.notify();
                            })),
                    );
                let text_formats = vec![t("Tools.Enc.Utf8"), t("Tools.Enc.Hex"), t("Tools.Enc.Base64")];
                let modes = vec![
                    t("Tools.Enc.CBC"),
                    t("Tools.Enc.ECB"),
                    t("Tools.Enc.CFB"),
                    t("Tools.Enc.OFB"),
                    t("Tools.Enc.CTR"),
                    t("Tools.Enc.GCM"),
                ];
                let paddings = vec![
                    t("Tools.Enc.Pkcs5"),
                    t("Tools.Enc.Pkcs7"),
                    t("Tools.Enc.Zeros"),
                    t("Tools.Enc.Iso10126"),
                    t("Tools.Enc.AnsiX923"),
                    t("Tools.Enc.Iso7816"),
                    t("Tools.Enc.NoPadding"),
                ];
                let output_formats = vec![t("Tools.Enc.Hex"), t("Tools.Enc.Base64")];
                page = page
                    .child(section_title)
                    .child(div().flex().flex_row().gap(px(6.)).items_center().child(ui::text_label(t("Tools.Enc.Config"), 12.0, 0.85, cx)).child(config_row))
                    .child(ui::section_title(t("Tools.Enc.Input"), cx))
                    .child(input_area)
                    .child(ui::text_label(t("Tools.Enc.TextFormat"), 12.0, 0.85, cx))
                    .child(option_chips("crypto-textfmt", text_formats, self.crypto_text_format, |this, i| this.crypto_text_format = i, cx))
                    .child(ui::text_label(t("Tools.Enc.Mode"), 12.0, 0.85, cx))
                    .child(option_chips("crypto-mode", modes, self.crypto_mode, |this, i| this.crypto_mode = i, cx))
                    .child(ui::text_label(t("Tools.Enc.Padding"), 12.0, 0.85, cx))
                    .child(option_chips("crypto-padding", paddings, self.crypto_padding, |this, i| this.crypto_padding = i, cx))
                    .child(ui::text_label(t("Tools.Enc.OutputFormat"), 12.0, 0.85, cx))
                    .child(option_chips("crypto-outfmt", output_formats, self.crypto_output_format, |this, i| this.crypto_output_format = i, cx))
                    .child(
                        div().flex().flex_row().gap(px(6.)).items_center()
                            .child(div().w(px(70.)).child(ui::text_label(t("Tools.Enc.Key"), 12.0, 0.85, cx)))
                            .child(div().flex_1().child(Input::new(&self.key_input)))
                            .child(option_chips("crypto-keyfmt", vec![t("Tools.Enc.Utf8"), t("Tools.Enc.Hex"), t("Tools.Enc.Base64")], self.crypto_key_format, |this, i| this.crypto_key_format = i, cx)),
                    )
                    .when(self.crypto_mode != 1, |d| {
                        d.child(
                            div().flex().flex_row().gap(px(6.)).items_center()
                                .child(div().w(px(70.)).child(ui::text_label(t("Tools.Enc.Iv"), 12.0, 0.85, cx)))
                                .child(div().flex_1().child(Input::new(&self.iv_input)))
                                .child(option_chips("crypto-ivfmt", vec![t("Tools.Enc.Utf8"), t("Tools.Enc.Hex"), t("Tools.Enc.Base64")], self.crypto_iv_format, |this, i| this.crypto_iv_format = i, cx)),
                        )
                    })
                    .child(
                        div().flex().flex_row().gap(px(12.)).flex_wrap()
                            .child(check_chip("crypto-upper", t("Tools.Enc.Uppercase"), self.crypto_upper, |this, _cx| this.crypto_upper = !this.crypto_upper, cx))
                            .child(check_chip("crypto-multiline", t("Tools.Enc.MultiLine"), self.crypto_multiline, |this, _cx| this.crypto_multiline = !this.crypto_multiline, cx))
                            .child(check_chip("crypto-tabfield", t("Tools.Enc.TabField"), self.crypto_tab_field, |this, _cx| this.crypto_tab_field = !this.crypto_tab_field, cx)),
                    )
                    .child(
                        div().flex().flex_row().gap(px(8.))
                            .child(ui::button("crypto-encrypt", t("Tools.Enc.Encrypt"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                            .child(ui::button("crypto-decrypt", t("Tools.Enc.Decrypt"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 1)))),
                    )
                    .child(out_section);
            }
            "md5" => {
                let formats = vec![
                    t("Tools.Md5.Fmt32Upper"),
                    t("Tools.Md5.Fmt32Lower"),
                    t("Tools.Md5.Fmt16Upper"),
                    t("Tools.Md5.Fmt16Lower"),
                ];
                page = page
                    .child(section_title)
                    .child(input_area)
                    .child(ui::text_label(t("Tools.Md5.OutputFormat"), 12.0, 0.85, cx))
                    .child(option_chips("md5-fmt", formats, self.md5_fmt, |this, i| {
                        this.md5_fmt = i;
                        this.pending_live_compute = true;
                    }, cx))
                    .child(out_section);
            }
            "url" => {
                page = page
                    .child(section_title)
                    .child(input_area)
                    .child(
                        div().flex().flex_row().gap(px(8.))
                            .child(ui::button("url-encode", t("Tools.Url.Encode"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                            .child(ui::button("url-decode", t("Tools.Url.Decode"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 1)))),
                    )
                    .child(out_section);
            }
            "base64" => {
                page = page
                    .child(section_title)
                    .child(input_area)
                    .child(
                        div().flex().flex_row().gap(px(8.))
                            .child(ui::button("b64-encode", t("Tools.Base64.Encode"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                            .child(ui::button("b64-decode", t("Tools.Base64.Decode"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 1)))),
                    )
                    .child(out_section);
            }
            "newlineQuote" => {
                let modes = vec![t("Tools.Quote.ToQuoted"), t("Tools.Quote.ToLines")];
                page = page
                    .child(section_title)
                    .child(input_area)
                    .child(ui::text_label(t("Tools.ConvertMode"), 12.0, 0.85, cx))
                    .child(option_chips("quote-mode", modes, self.quote_mode, |this, i| this.quote_mode = i, cx))
                    .child(ui::button("quote-run", t("Tools.Btn.Convert"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                    .child(out_section);
            }
            "lineDedup" => {
                page = page
                    .child(section_title)
                    .child(input_area)
                    .child(check_chip("dedup-ignore", t("Tools.Dedup.IgnoreSpaces"), self.dedup_ignore_spaces, |this, _cx| this.dedup_ignore_spaces = !this.dedup_ignore_spaces, cx))
                    .child(ui::button("dedup-run", t("Tools.Dedup.Run"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                    .child(out_section);
            }
            "replace" => {
                let modes = vec![t("Tools.Replace.Newline"), t("Tools.Replace.Space"), t("Tools.Replace.Custom")];
                let with_modes = vec![t("Tools.Replace.Newline"), t("Tools.Replace.Space"), t("Tools.Replace.Delete"), t("Tools.Replace.Custom")];
                page = page
                    .child(section_title)
                    .child(input_area)
                    .child(ui::text_label(t("Tools.Replace.Find"), 12.0, 0.85, cx))
                    .child(
                        div().flex().flex_row().gap(px(6.)).items_center()
                            .child(option_chips("rep-find", modes, self.replace_find_mode, |this, i| this.replace_find_mode = i, cx))
                            .when(self.replace_find_mode == 2, |d| d.child(div().w(px(160.)).child(Input::new(&self.replace_find_custom)))),
                    )
                    .child(ui::text_label(t("Tools.Replace.With"), 12.0, 0.85, cx))
                    .child(
                        div().flex().flex_row().gap(px(6.)).items_center()
                            .child(option_chips("rep-with", with_modes, self.replace_with_mode, |this, i| this.replace_with_mode = i, cx))
                            .when(self.replace_with_mode == 3, |d| d.child(div().w(px(160.)).child(Input::new(&self.replace_with_custom)))),
                    )
                    .child(div().text_size(px(11.)).text_color(colors.muted_foreground).child(t("Tools.Replace.Hint")))
                    .child(ui::button("replace-run", t("Tools.Btn.Replace"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                    .child(out_section);
            }
            "case" => {
                let modes = vec![t("Tools.Case.Upper"), t("Tools.Case.Lower")];
                page = page
                    .child(section_title)
                    .child(input_area)
                    .child(option_chips("case-mode", modes, self.case_mode, |this, i| this.case_mode = i, cx))
                    .child(ui::button("case-run", t("Tools.Btn.Convert"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                    .child(out_section);
            }
            "reverse" => {
                let modes = vec![t("Tools.Reverse.All"), t("Tools.Reverse.PerLine")];
                page = page
                    .child(section_title)
                    .child(input_area)
                    .child(option_chips("rev-mode", modes, self.reverse_mode, |this, i| this.reverse_mode = i, cx))
                    .child(ui::button("rev-run", t("Tools.Btn.Convert"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                    .child(out_section);
            }
            "camelSnake" => {
                let modes = vec![t("Tools.Naming.ToSnake"), t("Tools.Naming.ToCamel")];
                page = page
                    .child(section_title)
                    .child(input_area)
                    .child(option_chips("camel-mode", modes, self.camel_mode, |this, i| this.camel_mode = i, cx))
                    .child(ui::button("camel-run", t("Tools.Btn.Convert"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                    .child(out_section);
            }
            "sort" => {
                let modes = vec![
                    t("Tools.Sort.AlphaAsc"),
                    t("Tools.Sort.AlphaDesc"),
                    t("Tools.Sort.NumAsc"),
                    t("Tools.Sort.NumDesc"),
                    t("Tools.Sort.LenAsc"),
                    t("Tools.Sort.LenDesc"),
                    t("Tools.Sort.Random"),
                ];
                page = page
                    .child(section_title)
                    .child(input_area)
                    .child(option_chips("sort-mode", modes, self.sort_mode, |this, i| this.sort_mode = i, cx))
                    .child(ui::button("sort-run", t("Tools.Sort.Run"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                    .child(out_section);
            }
            "trim" | "removeBlankLines" => {
                let label = if self.tool == "trim" { t("Tools.Trim.Run") } else { t("Tools.RemoveBlank.Run") };
                page = page
                    .child(section_title)
                    .child(input_area)
                    .child(ui::button("trim-run", label, ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                    .child(out_section);
            }
            "json" => {
                page = page
                    .child(section_title)
                    .child(input_area)
                    .child(
                        div().flex().flex_row().gap(px(8.)).flex_wrap()
                            .child(ui::button("json-fmt", t("Tools.Btn.Format"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                            .child(ui::button("json-min", t("Tools.Btn.Compress"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 1))))
                            .child(ui::button("json-esc", t("Tools.Btn.Escape"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 2))))
                            .child(ui::button("json-unesc", t("Tools.Btn.Unescape"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 3)))),
                    )
                    .child(out_section);
            }
            "xml" => {
                page = page
                    .child(section_title)
                    .child(input_area)
                    .child(check_chip("xml-keep-decl", t("Tools.Xml.KeepDecl"), self.xml_keep_decl, |this, _cx| this.xml_keep_decl = !this.xml_keep_decl, cx))
                    .child(
                        div().flex().flex_row().gap(px(8.)).flex_wrap()
                            .child(ui::button("xml-fmt", t("Tools.Btn.Format"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                            .child(ui::button("xml-min", t("Tools.Btn.Compress"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 1))))
                            .child(ui::button("xml-esc", t("Tools.Btn.Escape"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 2))))
                            .child(ui::button("xml-unesc", t("Tools.Xml.Unescape"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 3)))),
                    )
                    .child(out_section);
            }
            "sql" => {
                page = page
                    .child(section_title)
                    .child(input_area)
                    .child(
                        div().flex().flex_row().gap(px(8.))
                            .child(ui::button("sql-fmt", t("Tools.Btn.Format"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                            .child(ui::button("sql-min", t("Tools.Btn.Compress"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 1)))),
                    )
                    .child(out_section);
            }
            "lineSum" => {
                page = page
                    .child(section_title)
                    .child(input_area)
                    .child(ui::button("linesum-run", t("Tools.LineSum.Run"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                    .child(div().child(Textarea::new(&self.tool_output).h(px(50.)).w_full().readonly(true)))
                    .child(self.copy_button(cx));
            }
            "curl" => {
                let methods = ["GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS"].map(|s| s.to_string()).to_vec();
                page = page
                    .child(section_title)
                    .child(ui::text_label(t("Tools.Curl.Url"), 12.0, 0.85, cx))
                    .child(Input::new(&self.curl_url))
                    .child(ui::text_label(t("Tools.Curl.Method"), 12.0, 0.85, cx))
                    .child(option_chips("curl-method", methods, self.curl_method, |this, i| this.curl_method = i, cx))
                    .child(ui::text_label(t("Tools.Curl.Headers"), 12.0, 0.85, cx))
                    .child(Textarea::new(&self.curl_headers).h(px(80.)))
                    .child(ui::text_label(t("Tools.Curl.Body"), 12.0, 0.85, cx))
                    .child(Textarea::new(&self.curl_body).h(px(80.)))
                    .child(check_chip("curl-proxy", t("Tools.Curl.UseProxy"), self.curl_use_proxy, |this, _cx| this.curl_use_proxy = !this.curl_use_proxy, cx))
                    .when(self.curl_use_proxy, |d| {
                        d.child(option_chips("curl-proxy-type", vec![t("Tools.Curl.ProxyHTTP"), t("Tools.Curl.ProxySocks5")], if self.curl_proxy_socks5 { 1 } else { 0 }, |this, i| this.curl_proxy_socks5 = i == 1, cx))
                            .child(
                                div().flex().flex_row().gap(px(6.)).items_center()
                                    .child(div().flex_1().child(Input::new(&self.curl_proxy_host)))
                                    .child(div().w(px(80.)).child(Input::new(&self.curl_proxy_port))),
                            )
                            .child(
                                div().flex().flex_row().gap(px(6.)).items_center()
                                    .child(div().flex_1().child(Input::new(&self.curl_proxy_user)))
                                    .child(div().flex_1().child(Input::new(&self.curl_proxy_pass))),
                            )
                    })
                    .child(ui::button("curl-run", t("Tools.Btn.Generate"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                    .child(out_section);
            }
            "fileNames" => {
                let paths_count = self.file_names_paths.len();
                page = page
                    .child(section_title)
                    .child(
                        div().flex().flex_row().gap(px(12.)).flex_wrap()
                            .child(check_chip("fn-keep-path", t("Tools.FileNames.KeepPath"), self.fn_keep_path, |this, _cx| this.fn_keep_path = !this.fn_keep_path, cx))
                            .child(check_chip("fn-keep-ext", t("Tools.FileNames.KeepExtension"), self.fn_keep_ext, |this, _cx| this.fn_keep_ext = !this.fn_keep_ext, cx))
                            .child(check_chip("fn-recurse", t("Tools.FileNames.Recurse"), self.fn_recurse, |this, _cx| this.fn_recurse = !this.fn_recurse, cx)),
                    )
                    .child(
                        div()
                            .p(px(10.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(colors.border)
                            .text_size(px(12.))
                            .text_color(colors.muted_foreground)
                            .child(if paths_count == 0 {
                                t("Tools.FileNames.Placeholder")
                            } else {
                                format!("{} ({})", t("Tools.FileNames.Placeholder"), paths_count)
                            }),
                    )
                    .child(
                        div().flex().flex_row().gap(px(8.))
                            .child(ui::button("fn-run", t("Tools.Btn.Generate"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                            .child(ui::button("fn-pick-files", t("Tools.FileNames.PickFiles"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                if let Some(paths) = rfd::FileDialog::new().pick_files() {
                                    this.file_names_paths.extend(paths.iter().map(|p| p.to_string_lossy().to_string()));
                                }
                                cx.notify();
                            })))
                            .child(ui::button("fn-pick-folder", t("Tools.FileNames.PickFolder"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                                    this.file_names_paths.push(path.to_string_lossy().to_string());
                                }
                                cx.notify();
                            }))),
                    )
                    .child(ui::section_title(t("Tools.Enc.Output"), cx))
                    .child(Textarea::new(&self.tool_output).h(px(120.)).w_full().readonly(true))
                    .child(self.copy_button(cx));
            }
            "password" => {
                page = page
                    .child(section_title)
                    .child(
                        div().flex().flex_row().gap(px(10.)).flex_wrap()
                            .child(check_chip("pw-digits", t("Tools.Pw.Digits"), self.pw_digits, |this, _cx| this.pw_digits = !this.pw_digits, cx))
                            .child(check_chip("pw-lower", t("Tools.Pw.Lower"), self.pw_lower, |this, _cx| this.pw_lower = !this.pw_lower, cx))
                            .child(check_chip("pw-upper", t("Tools.Pw.Upper"), self.pw_upper, |this, _cx| this.pw_upper = !this.pw_upper, cx))
                            .child(check_chip("pw-symbols", t("Tools.Pw.Symbols"), self.pw_symbols, |this, _cx| this.pw_symbols = !this.pw_symbols, cx)),
                    )
                    .child(stepper_row("pw-length", t("Tools.Pw.Length"), self.pw_length as f64, 4.0, 128.0, |this, v| this.pw_length = v as usize, cx))
                    .child(stepper_row("pw-count", t("Tools.Pw.Count"), self.pw_count as f64, 1.0, 200.0, |this, v| this.pw_count = v as usize, cx))
                    .child(ui::button("pw-run", t("Tools.Btn.Generate"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                    .child(ui::section_title(t("Tools.Enc.Output"), cx))
                    .child(Textarea::new(&self.tool_output).h(px(120.)).w_full().readonly(true))
                    .child(self.copy_button(cx));
            }
            "uuid" => {
                page = page
                    .child(section_title)
                    .child(
                        div().flex().flex_row().gap(px(10.)).items_center().flex_wrap()
                            .child(check_chip("uuid-hyphen", t("Tools.Uuid.KeepHyphen"), self.uuid_keep_hyphen, |this, _cx| this.uuid_keep_hyphen = !this.uuid_keep_hyphen, cx))
                            .child(option_chips("uuid-case", vec![t("Tools.Uuid.Lower"), t("Tools.Uuid.Upper")], if self.uuid_upper { 1 } else { 0 }, |this, i| this.uuid_upper = i == 1, cx))
                            .child(stepper_row("uuid-count", t("Tools.Pw.Count"), self.uuid_count as f64, 1.0, 500.0, |this, v| this.uuid_count = v as usize, cx)),
                    )
                    .child(ui::button("uuid-run", t("Tools.Btn.Generate"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                    .child(ui::section_title(t("Tools.Enc.Output"), cx))
                    .child(Textarea::new(&self.tool_output).h(px(120.)).w_full().readonly(true))
                    .child(self.copy_button(cx));
            }
            "timestamp" => {
                let now = chrono::Local::now();
                let ts = now.timestamp();
                let current_lines = [
                    tf("Tools.Ts.NowSeconds", &[&ts.to_string()]),
                    tf("Tools.Ts.NowMilliseconds", &[&(ts * 1000 + now.timestamp_subsec_millis() as i64).to_string()]),
                ];
                page = page
                    .child(section_title)
                    .child(div().flex().flex_col().gap(px(2.)).child(div().text_size(px(13.)).child(current_lines[0].clone())).child(div().text_size(px(13.)).child(current_lines[1].clone())))
                    .child(
                        div().flex().flex_row().gap(px(6.)).flex_wrap()
                            .child(ui::button("ts-copy-s", t("Tools.Ts.CopySeconds"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|_this, _: &ClickEvent, _w, _cx| {
                                platform::clipboard::set_text(&chrono::Local::now().timestamp().to_string());
                            })))
                            .child(ui::button("ts-copy-ms", t("Tools.Ts.CopyMilliseconds"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|_this, _: &ClickEvent, _w, _cx| {
                                platform::clipboard::set_text(&chrono::Local::now().timestamp_millis().to_string());
                            })))
                            .child(ui::button("ts-copy-time", t("Tools.Ts.CopyTime"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                let fmt = misc::TIME_FORMATS[this.ts_format.min(5)];
                                let now = chrono::Local::now();
                                platform::clipboard::set_text(&misc::format_local_time(now, fmt));
                                cx.notify();
                            }))),
                    )
                    .child(ui::text_label(t("Tools.Ts.TimeFormat"), 12.0, 0.85, cx))
                    .child(option_chips("ts-format", misc::TIME_FORMATS.iter().map(|s| (*s).to_string()).collect(), self.ts_format, |this, i| this.ts_format = i, cx))
                    .child(ui::text_label(t("Tools.Ts.Input"), 12.0, 0.85, cx))
                    .child(Textarea::new(&self.tool_input).h(px(60.)).w_full())
                    .child(ui::text_label(t("Tools.Ts.Direction"), 12.0, 0.85, cx))
                    .child(option_chips("ts-dir", vec![t("Tools.Ts.ToTime"), t("Tools.Ts.ToTimestamp")], self.ts_direction, |this, i| this.ts_direction = i, cx))
                    .child(ui::text_label(t("Tools.Ts.Precision"), 12.0, 0.85, cx))
                    .child(option_chips("ts-prec", vec![t("Tools.Ts.Seconds"), t("Tools.Ts.Milliseconds")], self.ts_precision, |this, i| this.ts_precision = i, cx))
                    .child(ui::button("ts-run", t("Tools.Btn.Convert"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                    .child(ui::section_title(t("Tools.Enc.Output"), cx))
                    .child(Textarea::new(&self.tool_output).h(px(50.)).w_full().readonly(true))
                    .child(self.copy_button(cx));
            }
            "colorPicker" => {
                let preview = format!("#{:02X}{:02X}{:02X}", self.color_rgb.r, self.color_rgb.g, self.color_rgb.b);
                let hsv = self.color_hsv;
                let pure = hsv_to_rgb(Hsv { h: hsv.h, s: 1.0, v: 1.0 });
                let pure_hsla = Hsla::from(rgba(((pure.r as u32) << 24) | ((pure.g as u32) << 16) | ((pure.b as u32) << 8) | 0xff));
                let white = Hsla::from(rgba(0xffffffff));
                let transparent = Hsla::from(rgba(0x00000000));
                let black = Hsla::from(rgba(0x000000ff));
                let pad_bounds_store = self.color_pad_bounds.clone();
                let hue_bounds_store = self.color_hue_bounds.clone();
                let sv_pad = div()
                    .id("color-sv-pad")
                    .relative()
                    .w(px(260.))
                    .h(px(170.))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(colors.border)
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _w, cx| {
                        this.color_drag = 1;
                        this.update_color_from_pointer(event.position, cx);
                    }))
                    .child(div().absolute().left(px(0.)).top(px(0.)).size_full().bg(linear_gradient(90., linear_color_stop(white, 0.), linear_color_stop(pure_hsla, 1.))))
                    .child(div().absolute().left(px(0.)).top(px(0.)).size_full().bg(linear_gradient(180., linear_color_stop(transparent, 0.), linear_color_stop(black, 1.))))
                    .child(
                        div()
                            .absolute()
                            .left(px((hsv.s as f32) * 260.0 - 8.0))
                            .top(px(((1.0 - hsv.v) as f32) * 170.0 - 8.0))
                            .w(px(16.))
                            .h(px(16.))
                            .rounded_full()
                            .border_2()
                            .border_color(white),
                    )
                    .child(
                        canvas(
                            move |bounds, _window, _cx| {
                                pad_bounds_store.set(Some(bounds));
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .size_full(),
                    );
                let mut hue_bar = div()
                    .id("color-hue-bar")
                    .relative()
                    .w(px(260.))
                    .h(px(14.))
                    .rounded(px(7.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(colors.border)
                    .flex()
                    .flex_row()
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _w, cx| {
                        this.color_drag = 2;
                        this.update_color_from_pointer(event.position, cx);
                    }));
                for seg in 0..6 {
                    let h0 = seg as f64 * 60.0;
                    let h1 = (seg as f64 + 1.0) * 60.0;
                    let c0 = hsv_to_rgb(Hsv { h: h0, s: 1.0, v: 1.0 });
                    let c1 = hsv_to_rgb(Hsv { h: h1, s: 1.0, v: 1.0 });
                    let s0 = Hsla::from(rgba(((c0.r as u32) << 24) | ((c0.g as u32) << 16) | ((c0.b as u32) << 8) | 0xff));
                    let s1 = Hsla::from(rgba(((c1.r as u32) << 24) | ((c1.g as u32) << 16) | ((c1.b as u32) << 8) | 0xff));
                    hue_bar = hue_bar.child(div().flex_1().h_full().bg(linear_gradient(90., linear_color_stop(s0, 0.), linear_color_stop(s1, 1.))));
                }
                hue_bar = hue_bar.child(
                    canvas(
                        move |bounds, _window, _cx| {
                            hue_bounds_store.set(Some(bounds));
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .size_full(),
                );
                let output = color_output_text(self.color_hsv, self.color_rgb);
                let _ = (preview, output);
                let rgb_preview = format!("#{:02X}{:02X}{:02X}", self.color_rgb.r, self.color_rgb.g, self.color_rgb.b);
                page = page
                    .child(section_title)
                    .child(
                        div().flex().flex_row().gap(px(12.)).items_center()
                            .child(div().w(px(100.)).h(px(50.)).rounded(px(6.)).border_1().border_color(colors.border).bg(Hsla::from(rgba(((self.color_rgb.r as u32) << 24) | ((self.color_rgb.g as u32) << 16) | ((self.color_rgb.b as u32) << 8) | 0xff))))
                            .child(div().text_size(px(13.)).child(rgb_preview))
                            .child(ui::button("color-pick", if self.color_picking { t("Tools.Color.Picking") } else { t("Tools.Color.Pick") }, ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                if this.color_picking {
                                    return;
                                }
                                this.color_picking = true;
                                cx.notify();
                                cx.spawn_in(window, async move |this, cx| {
                                    let task = cx.background_executor().spawn(async move {
                                        platform::pick_screen_color()
                                    });
                                    let color = task.await;
                                    let _ = this.update_in(cx, |this, _w, cx| {
                                        this.color_picking = false;
                                        if let Some((r, g, b)) = color {
                                            let rgb = Rgb { r, g, b };
                                            this.color_rgb = rgb;
                                            this.color_hsv = rgb_to_hsv(rgb);
                                            this.color_pick_result = Some((r, g, b));
                                            this.pending_live_compute = true;
                                        }
                                        cx.notify();
                                    });
                                }).detach();
                            }))),
                    )
                    .child(sv_pad)
                    .child(hue_bar)
                    .child(
                        div().flex().flex_row().gap(px(16.)).flex_wrap()
                            .child(
                                div().flex().flex_row().gap(px(6.)).items_center()
                                    .child(div().w(px(16.)).text_size(px(12.)).child("S"))
                                    .child(stepper_bar("color-s", self.color_hsv.s * 100.0, 0.0, 100.0, 1.0, |this, v| {
                                        let mut h = this.color_hsv;
                                        h.s = (v / 100.0).clamp(0.0, 1.0);
                                        this.color_hsv = h;
                                        this.color_rgb = hsv_to_rgb(h);
                                        this.pending_live_compute = true;
                                    }, cx)),
                            )
                            .child(
                                div().flex().flex_row().gap(px(6.)).items_center()
                                    .child(div().w(px(16.)).text_size(px(12.)).child("V"))
                                    .child(stepper_bar("color-v", self.color_hsv.v * 100.0, 0.0, 100.0, 1.0, |this, v| {
                                        let mut h = this.color_hsv;
                                        h.v = (v / 100.0).clamp(0.0, 1.0);
                                        this.color_hsv = h;
                                        this.color_rgb = hsv_to_rgb(h);
                                        this.pending_live_compute = true;
                                    }, cx)),
                            )
                            .child(
                                div().flex().flex_row().gap(px(6.)).items_center()
                                    .child(div().w(px(16.)).text_size(px(12.)).child("H"))
                                    .child(stepper_bar("color-h", self.color_hsv.h, 0.0, 360.0, 5.0, |this, v| {
                                        let mut h = this.color_hsv;
                                        h.h = v.clamp(0.0, 360.0);
                                        this.color_hsv = h;
                                        this.color_rgb = hsv_to_rgb(h);
                                        this.pending_live_compute = true;
                                    }, cx)),
                            ),
                    )
                    .child(ui::section_title(t("Tools.Enc.Output"), cx))
                    .child(div().child(Textarea::new(&self.tool_output).h(px(150.)).w_full().readonly(true)))
                    .child(self.copy_button(cx));
            }
            "wifiPassword" => {
                let status = if self.wifi_loading {
                    t("Tools.Wifi.Loading")
                } else if let Some(err) = &self.wifi_error {
                    format!("✗ {err}")
                } else if self.wifi_loaded_once && self.wifi_profiles.is_empty() {
                    t("Tools.Wifi.ErrEmpty")
                } else if self.wifi_loaded_once {
                    tf("Tools.Wifi.Count", &[&self.wifi_profiles.len().to_string()])
                } else {
                    String::new()
                };
                let mut col = div().flex().flex_col().gap(px(6.))
                    .child(div().flex().flex_row().gap(px(8.)).child(ui::button("wifi-refresh", t("Tools.Wifi.Refresh"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.load_wifi(window, cx)))))
                    .child(div().text_size(px(12.)).text_color(if self.wifi_error.is_some() { ui::hsla_u32(0xff6b6bff) } else { colors.muted_foreground }).child(status));
                for profile in &self.wifi_profiles {
                    let p = profile.clone();
                    let detail = if profile.authentication.trim().is_empty() { t("Tools.Wifi.Open") } else { profile.authentication.clone() };
                    let p = profile.clone();
                    let row = div()
                        .id(format!("wifi-row-{}", profile.name))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .p(px(8.))
                        .rounded(px(6.))
                        .bg(colors.secondary.opacity(0.65))
                        .border_1()
                        .border_color(colors.border)
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _w, cx| {
                            this.wifi_menu = Some((event.position, p.clone()));
                            cx.notify();
                        }))
                        .child(div().flex().flex_col().flex_1().child(div().text_size(px(13.)).child(profile.name.clone())).child(div().text_size(px(11.)).text_color(colors.muted_foreground).child(detail)));
                    col = col.child(row);
                }
                page = page.child(section_title).child(col);
            }
            "timeSync" => {
                let now_local = chrono::Local::now();
                let local_text = now_local.format("%Y-%m-%d %H:%M:%S").to_string();
                let beijing_text = match (self.time_utc, self.time_fetched_at) {
                    (Some(utc), Some(at)) => {
                        let elapsed = at.elapsed().as_secs_f64();
                        let bj = utc + chrono::Duration::milliseconds((elapsed * 1000.0) as i64);
                        bj.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S").to_string()
                    }
                    _ => t("Tools.Time.NotFetched"),
                };
                let diff_text = match (self.time_utc, self.time_fetched_at) {
                    (Some(utc), Some(at)) => {
                        let elapsed = at.elapsed().as_secs_f64();
                        let bj = utc + chrono::Duration::milliseconds((elapsed * 1000.0) as i64);
                        let diff = (bj - Utc::now()).num_milliseconds() as f64 / 1000.0;
                        if diff.abs() < 1.0 {
                            t("Tools.Time.DiffAccurate")
                        } else {
                            let direction = if diff > 0.0 { t("Tools.Time.Fast") } else { t("Tools.Time.Slow") };
                            tf("Tools.Time.Diff", &[&direction, &format!("{:.1}", diff.abs())])
                        }
                    }
                    _ => String::new(),
                };
                let server_names: Vec<String> = if self.time_method == 0 {
                    time_sync::NTP_SERVERS.iter().map(|(k, _)| t(k)).collect()
                } else {
                    time_sync::HTTP_APIS.iter().map(|(k, _)| t(k)).collect()
                };
                page = page
                    .child(section_title)
                    .child(
                        div().flex().flex_row().gap(px(24.))
                            .child(div().flex().flex_col().child(div().text_size(px(11.)).text_color(colors.muted_foreground).child(t("Tools.Time.LocalTime"))).child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(local_text)))
                            .child(div().flex().flex_col().child(div().text_size(px(11.)).text_color(colors.muted_foreground).child(t("Tools.Time.BeijingTime"))).child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(beijing_text))),
                    )
                    .child(div().text_size(px(12.)).child(diff_text))
                    .child(ui::text_label(t("Tools.Time.Method"), 12.0, 0.85, cx))
                    .child(option_chips("time-method", vec![t("Tools.Time.Method.Ntp"), t("Tools.Time.Method.Http")], self.time_method, |this, i| {
                        this.time_method = i;
                        this.time_server = 0;
                    }, cx))
                    .child(ui::text_label(t("Tools.Time.Server"), 12.0, 0.85, cx))
                    .child(option_chips("time-server", server_names, self.time_server, |this, i| this.time_server = i, cx))
                    .child(
                        div().flex().flex_row().gap(px(8.))
                            .child(ui::button("time-sync", t("Tools.Time.Sync"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.sync_beijing_time(window, cx)))),
                    )
                    .child(div().text_size(px(12.)).text_color(if self.time_status_error { ui::hsla_u32(0xff6b6bff) } else { colors.muted_foreground }).child(self.time_status.clone()));
            }
            "qrCode" => {
                let mut col = div().flex().flex_col().gap(px(6.));
                col = col
                    .child(ui::section_title(t("Tools.Qr.Input"), cx))
                    .child(Textarea::new(&self.tool_input).h(px(90.)).w_full())
                    .child(ui::text_label(t("Tools.Qr.ErrorLevel"), 12.0, 0.85, cx))
                    .child(option_chips("qr-ecc", vec![t("Tools.Qr.Ecc.L"), t("Tools.Qr.Ecc.M"), t("Tools.Qr.Ecc.Q"), t("Tools.Qr.Ecc.H")], self.qr_ecc, |this, i| this.qr_ecc = i, cx))
                    .child(
                        div().flex().flex_row().gap(px(8.))
                            .child(ui::button("qr-generate", t("Tools.Btn.Generate"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run_current_tool(window, cx, 0))))
                            .child(ui::button("qr-save", t("Tools.Qr.Save"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                let Some(png) = this.qr_png.clone() else { return };
                                if let Some(path) = platform::pick_save_file("qrcode", "png") {
                                    match std::fs::write(&path, &png) {
                                        Ok(()) => {
                                            this.qr_status = tf("Tools.Qr.Saved", &[&path]);
                                            this.qr_status_error = false;
                                        }
                                        Err(e) => {
                                            this.qr_status = tf("Tools.Qr.ErrSaveFailedWith", &[&e.to_string()]);
                                            this.qr_status_error = true;
                                        }
                                    }
                                }
                                cx.notify();
                            }))),
                    )
                    .child(div().text_size(px(12.)).text_color(if self.qr_status_error { ui::hsla_u32(0xff6b6bff) } else { colors.muted_foreground }).child(self.qr_status.clone()));
                if let Some(png) = &self.qr_png {
                    col = col.child(
                        div()
                            .p(px(10.))
                            .rounded(px(8.))
                            .bg(ui::hsla_u32(0xffffffff))
                            .w(px(340.))
                            .h(px(340.))
                            .child(img(ui::png_image(png)).w(px(320.)).h(px(320.))),
                    );
                }
                page = page.child(section_title).child(col);
            }
            _ => {}
        }
        page.into_any_element()
    }

    fn render_dialogs(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let _ = colors;
        let mut col = div().flex().flex_col().gap(px(8.));
        if self.save_config_open {
            let algo = if self.tool == "aes" { "aes" } else { "sm4" };
            let algo = algo.to_string();
            let dialog = div().flex().flex_col().gap(px(8.))
                .child(ui::section_title(t("Tools.Enc.ConfigNameTitle"), cx))
                .child(Input::new(&self.config_name_input).w_full())
                .child(
                    div().flex().flex_row().justify_end().gap(px(8.))
                        .child(ui::button("cfg-cancel", t("Dialog.Cancel"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                            this.save_config_open = false;
                            cx.notify();
                        })))
                        .child(ui::button("cfg-save", t("Dialog.Save"), ui::ButtonKind::Primary, cx).on_click(cx.listener({
                            let algo = algo.clone();
                            move |this, _: &ClickEvent, _w, cx| {
                                let name = this.config_name_input.read(cx).value().trim().to_string();
                                if name.is_empty() {
                                    return;
                                }
                                let formats = ["Tools.Enc.Utf8", "Tools.Enc.Hex", "Tools.Enc.Base64"];
                                let modes = ["Tools.Enc.CBC", "Tools.Enc.ECB", "Tools.Enc.CFB", "Tools.Enc.OFB", "Tools.Enc.CTR", "Tools.Enc.GCM"];
                                let paddings = ["Tools.Enc.Pkcs5", "Tools.Enc.Pkcs7", "Tools.Enc.Zeros", "Tools.Enc.Iso10126", "Tools.Enc.AnsiX923", "Tools.Enc.Iso7816", "Tools.Enc.NoPadding"];
                                let out_formats = ["Tools.Enc.Hex", "Tools.Enc.Base64"];
                                let cfg = CryptoConfig {
                                    id: crate::store::new_id_simple(),
                                    name,
                                    algo: algo.clone(),
                                    text_format: formats[this.crypto_text_format.min(2)].into(),
                                    mode: modes[this.crypto_mode.min(5)].into(),
                                    key: this.key_input.read(cx).value().to_string(),
                                    key_format: formats[this.crypto_key_format.min(2)].into(),
                                    iv: this.iv_input.read(cx).value().to_string(),
                                    iv_format: formats[this.crypto_iv_format.min(2)].into(),
                                    padding: paddings[this.crypto_padding.min(6)].into(),
                                    output_format: out_formats[this.crypto_output_format.min(1)].into(),
                                    upper: this.crypto_upper,
                                };
                                match this.host.crypto_add_config(cfg) {
                                    Ok(()) => {
                                        this.save_config_open = false;
                                        this.tool_message = Some(t("Tools.Enc.ConfigSaved"));
                                    }
                                    Err(key) => {
                                        this.tool_message = Some(t(&key));
                                    }
                                }
                                cx.notify();
                            }
                        }))),
                );
            col = col.child(dialog);
        }
        if self.manage_config_open {
            let data = self.host.crypto_configs_snapshot();
            let mut dialog = div().flex().flex_col().gap(px(6.))
                .child(ui::section_title(t("Tools.Enc.ManageTitle"), cx))
                .child(div().text_size(px(11.)).text_color(cx.theme().colors.muted_foreground).child(t("Tools.Enc.ManageHint")));
            if data.configs.is_empty() {
                dialog = dialog.child(div().text_size(px(12.)).child(t("Tools.Enc.ManageEmpty")));
            }
            for cfg in &data.configs {
                let id = cfg.id.clone();
                let badge = if cfg.algo == "aes" { t("Tools.Aes") } else { t("Tools.Sm4") };
                dialog = dialog.child(
                    div().flex().flex_row().items_center().gap(px(8.)).p(px(6.)).rounded(px(6.)).bg(cx.theme().colors.group_box)
                        .child(div().px(px(6.)).py(px(2.)).rounded(px(4.)).bg(cx.theme().colors.primary).text_color(cx.theme().colors.primary_foreground).text_size(px(11.)).child(badge))
                        .child(div().flex_1().text_size(px(13.)).child(cfg.name.clone()))
                        .child(ui::button(format!("cfg-del-{}", cfg.id), t("Tools.Enc.DeleteConfig"), ui::ButtonKind::Danger, cx).on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            this.host.crypto_delete_config(&id);
                            cx.notify();
                        }))),
                );
            }
            dialog = dialog.child(
                div().flex().flex_row().justify_end().child(
                    ui::button("cfg-manage-close", t("Dialog.Close"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                        this.manage_config_open = false;
                        cx.notify();
                    })),
                ),
            );
            col = col.child(dialog);
        }
        if let Some(msg) = &self.tool_message {
            let msg = msg.clone();
            col = col.child(
                div().flex().flex_row().items_center().gap(px(8.)).p(px(8.)).rounded(px(6.)).bg(cx.theme().colors.secondary)
                    .child(div().flex_1().text_size(px(12.)).child(msg))
                    .child(ui::button("tool-msg-ok", t("Dialog.Ok"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                        this.tool_message = None;
                        cx.notify();
                    }))),
            );
        }
        col.into_any_element()
    }
}

fn stepper_row(
    id: &str,
    label: String,
    value: f64,
    min: f64,
    max: f64,
    on_change: impl Fn(&mut ToolsWindow, f64) + 'static,
    cx: &mut Context<ToolsWindow>,
) -> AnyElement {
    let colors = cx.theme().colors;
    let cb = std::rc::Rc::new(on_change);
    let dec_val = (value - 1.0).clamp(min, max);
    let inc_val = (value + 1.0).clamp(min, max);
    let dec_cb = cb.clone();
    let inc_cb = cb;
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .child(div().w(px(90.)).text_size(px(12.)).child(label))
        .child(
            div()
                .id(format!("{}-dec", id))
                .w(px(22.))
                .h(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .border_1()
                .border_color(colors.border)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    dec_cb(this, dec_val);
                    cx.notify();
                }))
                .child("−"),
        )
        .child(div().w(px(42.)).text_size(px(12.)).text_align(TextAlign::Center).child(format!("{}", value.round() as i64)))
        .child(
            div()
                .id(format!("{}-inc", id))
                .w(px(22.))
                .h(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .border_1()
                .border_color(colors.border)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    inc_cb(this, inc_val);
                    cx.notify();
                }))
                .child("+"),
        )
        .into_any_element()
}

fn stepper_bar(
    id: &str,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    on_change: impl Fn(&mut ToolsWindow, f64) + 'static,
    cx: &mut Context<ToolsWindow>,
) -> AnyElement {
    let colors = cx.theme().colors;
    let cb = std::rc::Rc::new(on_change);
    let dec_val = (value - step).clamp(min, max);
    let inc_val = (value + step).clamp(min, max);
    let dec_cb = cb.clone();
    let inc_cb = cb;
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.))
        .child(
            div().id(format!("{}-dec", id)).w(px(22.)).h(px(20.)).flex().items_center().justify_center().rounded(px(4.)).border_1().border_color(colors.border).cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    dec_cb(this, dec_val);
                    cx.notify();
                }))
                .child("−"),
        )
        .child(div().w(px(46.)).text_size(px(12.)).text_align(TextAlign::Center).child(format!("{:.0}", value)))
        .child(
            div().id(format!("{}-inc", id)).w(px(22.)).h(px(20.)).flex().items_center().justify_center().rounded(px(4.)).border_1().border_color(colors.border).cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    inc_cb(this, inc_val);
                    cx.notify();
                }))
                .child("+"),
        )
        .into_any_element()
}

fn parse_hex_u32(hex: &str, alpha: f32) -> u32 {
    let s = hex.trim_start_matches('#');
    let value = u32::from_str_radix(s, 16).unwrap_or(0);
    let a = (alpha.clamp(0.0, 1.0) * 255.0) as u32;
    (value << 8) | a
}

impl Render for ToolsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending_live_compute {
            self.pending_live_compute = false;
            match self.tool {
                "md5" => {
                    let input = self.tool_input.read(cx).value().to_string();
                    let out = if input.is_empty() {
                        String::new()
                    } else {
                        text::md5_format(&input, self.md5_fmt as u32)
                    };
                    self.tool_output.update(cx, |s, cx| s.set_value(out, window, cx));
                }
                "colorPicker" => {
                    let out = color_output_text(self.color_hsv, self.color_rgb);
                    self.tool_output.update(cx, |s, cx| s.set_value(out, window, cx));
                }
                _ => {}
            }
        }
        let colors = cx.theme().colors;
        let viewport = window.viewport_size();
        let title = format!("{} {}", crate::state::display_title(), t("Main.Tools"));

        // 左侧分类
        let mut left = div().id("tools-cats").w(px(170.)).flex_shrink_0().flex().flex_col().gap(px(2.)).p(px(6.));
        for (cat_id, cat_name, _) in CATEGORIES {
            let selected = self.category == cat_id;
            left = left.child(
                div()
                    .id(format!("tool-cat-{}", cat_id))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(6.))
                    .text_size(px(13.))
                    .cursor_pointer()
                    .when(selected, |d| d.bg(colors.secondary).font_weight(FontWeight::SEMIBOLD))
                    .hover(|s| s.bg(colors.list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        let first_tool = CATEGORIES
                            .iter()
                            .find(|(id, _, _)| *id == cat_id)
                            .and_then(|(_, _, tools)| tools.first())
                            .map(|(id, _)| *id)
                            .unwrap_or("sm4");
                        let same_cat_tool = CATEGORIES
                            .iter()
                            .find(|(id, _, _)| *id == cat_id)
                            .and_then(|(_, _, tools)| tools.iter().find(|(id, _)| *id == this.tool))
                            .map(|(id, _)| *id);
                        let target = same_cat_tool.unwrap_or(first_tool);
                        this.select_tool(target, window, cx);
                    }))
                    .child(t(cat_name)),
            );
        }
        // 右侧子工具
        let tools_of_cat: &[(&str, &str)] = CATEGORIES
            .iter()
            .find(|(id, _, _)| *id == self.category)
            .map(|(_, _, tools)| *tools)
            .unwrap_or(&[]);
        let mut right = div().id("tools-nav").w(px(180.)).flex_shrink_0().flex().flex_col().gap(px(2.)).p(px(6.)).border_l_1().border_color(colors.border);
        for (tool_id, tool_key) in tools_of_cat {
            let selected = self.tool == *tool_id;
            let tool_id = *tool_id;
            right = right.child(
                div()
                    .id(format!("tool-nav-{}", tool_id))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .text_size(px(13.))
                    .cursor_pointer()
                    .when(selected, |d| d.bg(colors.secondary).font_weight(FontWeight::SEMIBOLD))
                    .hover(|s| s.bg(colors.list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.select_tool(tool_id, window, cx);
                    }))
                    .child(t(tool_key)),
            );
        }

        let mut center = div()
            .id("tool-center")
            .flex()
            .flex_col()
            .gap(px(6.))
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .my(px(8.))
            .mr(px(8.))
            .rounded(px(8.))
            .bg(ui::paper_bg(cx))
            .overflow_y_scroll()
            .p(px(12.));
        let dialogs = self.render_dialogs(cx);
        let tool_page = self.render_tool_page(cx);
        center = center.child(dialogs).child(tool_page);

        let mut root = div()
            .id("tools-root")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(ui::window_bg(cx))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _w, cx| this.on_key_down(event, cx)))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _w, cx| {
                if this.color_drag != 0 && event.dragging() {
                    this.update_color_from_pointer(event.position, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _w, _cx| {
                this.color_drag = 0;
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _window, cx| {
                if this.tool == "fileNames" {
                    for p in paths.paths() {
                        this.file_names_paths.push(p.to_string_lossy().to_string());
                    }
                    cx.notify();
                }
            }))
            .children(ui::frame_layer(cx))
            .child(ui::title_bar(&title, ui::TitleButtons::Full, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h(px(0.))
                    .child(left)
                    .child(center)
                    .child(right),
            );

        // 工具页下拉框浮层
        if let Some(d) = &self.open_dropdown {
            let (ax, ay, aw, ah) = d.anchor.unwrap_or((230.0, 120.0, 170.0, 30.0));
            let width = aw.max(170.0);
            let vw = f32::from(viewport.width);
            let vh = f32::from(viewport.height);
            let list_h = d.labels.len() as f32 * 30.0 + 12.0;
            let below = ay + ah + 4.0;
            let x = ax.min(vw - width - 8.0).max(8.0);
            let y = if below + list_h > vh - 8.0 {
                (ay - 4.0 - list_h).max(8.0)
            } else {
                below
            };
            let item_hover = ui::hover_bg(cx);
            let item_selected = ui::layer_strong(cx);
            let accent = ui::accent_color(cx);
            let option_text = colors.foreground;
            root = root.child(
                div()
                    .id("tools-dropdown-backdrop")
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
                .id("tools-dropdown-list")
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(width))
                .bg(ui::flyout_bg(cx))
                .border_1()
                .border_color(ui::stroke_strong_bg(cx))
                .rounded(px(6.))
                .p(px(4.))
                .flex()
                .flex_col()
                .gap(px(1.))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            for (idx, label) in d.labels.iter().enumerate() {
                let selected = idx == d.selected;
                list = list.child(
                    div()
                        .id(format!("tools-dropdown-option-{}", idx))
                        .relative()
                        .h(px(30.))
                        .px(px(10.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .rounded(px(4.))
                        .text_size(px(12.))
                        .text_color(option_text)
                        .when(selected, move |st| st.bg(item_selected))
                        .hover(move |st| st.bg(item_hover))
                        .cursor_pointer()
                        .when(selected, move |st| {
                            st.child(
                                div()
                                    .w(px(3.))
                                    .h(px(15.))
                                    .rounded(px(1.5))
                                    .bg(accent),
                            )
                        })
                        .child(label.clone())
                        .on_click(cx.listener({
                            let on_select = d.on_select.clone();
                            move |this, _: &ClickEvent, _w, cx| {
                                let state = this.open_dropdown.take();
                                if let Some(st) = state {
                                    (st.on_select)(this, idx);
                                }
                                let _ = &on_select;
                                cx.notify();
                            }
                        })),
                );
            }
            root = root.child(list);
        }

        // WiFi 右键菜单：查看密码和二维码 / 复制密码
        if let Some((pos, profile)) = self.wifi_menu.clone() {
            if self.wifi_dialog.is_none() {
                root = root.child(
                    div()
                        .id("wifi-menu-backdrop")
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w(viewport.width)
                        .h(viewport.height)
                        .occlude()
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                            this.wifi_menu = None;
                            cx.notify();
                        })),
                );
                let p_view = profile.clone();
                let p_copy = profile.clone();
                let has_pwd = profile.has_password();
                root = root.child(
                    div()
                        .id("wifi-menu")
                        .absolute()
                        .left(pos.x)
                        .top(pos.y)
                        .min_w(px(170.))
                        .bg(colors.popover)
                        .border_1()
                        .border_color(colors.border)
                        .rounded(px(8.))
                        .p(px(4.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .occlude()
                        .child(
                            div()
                                .id("wifi-menu-view")
                                .px(px(10.))
                                .py(px(6.))
                                .rounded(px(5.))
                                .text_size(px(13.))
                                .cursor_pointer()
                                .hover(|s| s.bg(colors.list_hover))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                    this.wifi_menu = None;
                                    this.open_wifi_dialog(p_view.clone(), cx);
                                }))
                                .child(t("Tools.Wifi.ViewPassword")),
                        )
                        .child(
                            div()
                                .id("wifi-menu-copy")
                                .px(px(10.))
                                .py(px(6.))
                                .rounded(px(5.))
                                .text_size(px(13.))
                                .when(!has_pwd, |d| d.opacity(0.4))
                                .cursor_pointer()
                                .hover(|s| s.bg(colors.list_hover))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                    this.wifi_menu = None;
                                    if has_pwd && !p_copy.password.is_empty() {
                                        platform::clipboard::set_text(&p_copy.password);
                                    }
                                    cx.notify();
                                }))
                                .child(t("Tools.Wifi.CopyPassword")),
                        ),
                );
            }
        }
        // WiFi 密码对话框
        if let Some(profile) = &self.wifi_dialog {
            let payload = misc::wifi_qr_payload(&profile.name, &profile.password, &profile.authentication, profile.is_hidden);
            let mut dialog = div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(ui::section_title(tf("Tools.Wifi.DialogTitle", &[&profile.name]), cx));
            if self.wifi_qr_error || self.wifi_qr_png.is_none() {
                dialog = dialog.child(div().text_size(px(12.)).text_color(ui::hsla_u32(0xff6b6bff)).child(t("Tools.Wifi.ErrQrFailed")));
            } else if let Some(png) = &self.wifi_qr_png {
                dialog = dialog.child(
                    div().p(px(10.)).rounded(px(8.)).bg(ui::hsla_u32(0xffffffff)).child(img(ui::png_image(png)).w(px(260.)).h(px(260.))),
                );
            }
            dialog = dialog
                .child(
                    div().flex().flex_row().gap(px(8.))
                        .child(div().w(px(80.)).text_size(px(12.)).child(t("Tools.Wifi.Name")))
                        .child(div().flex_1().text_size(px(12.)).child(profile.name.clone())),
                )
                .child(
                    div().flex().flex_row().gap(px(8.))
                        .child(div().w(px(80.)).text_size(px(12.)).child(t("Tools.Wifi.Password")))
                        .child(div().flex_1().text_size(px(12.)).child(if profile.has_password() { profile.password.clone() } else { t("Tools.Wifi.NoPassword") })),
                );
            if !profile.authentication.trim().is_empty() {
                dialog = dialog.child(
                    div().flex().flex_row().gap(px(8.))
                        .child(div().w(px(80.)).text_size(px(12.)).child(t("Tools.Wifi.Authentication")))
                        .child(div().flex_1().text_size(px(12.)).child(profile.authentication.clone())),
                );
            }
            dialog = dialog.child(
                div().flex().flex_row().justify_end().gap(px(8.))
                    .child(ui::button("wifi-copy-payload", t("Tools.Wifi.CopyPayload"), ui::ButtonKind::Primary, cx).on_click(cx.listener({
                        let payload = payload.clone();
                        move |this, _: &ClickEvent, _w, cx| {
                            platform::clipboard::set_text(&payload);
                            this.wifi_dialog = None;
                            cx.notify();
                        }
                    })))
                    .child(ui::button("wifi-dlg-close", t("Dialog.Close"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                        this.wifi_dialog = None;
                        cx.notify();
                    }))),
            );
            root = root.child(
                div()
                    .id("wifi-modal")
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
                            .id("wifi-modal-panel")
                            .max_h(viewport.height - px(40.))
                            .overflow_y_scroll()
                            .p(px(16.))
                            .rounded(px(10.))
                            .bg(colors.popover)
                            .border_1()
                            .border_color(colors.border)
                            .child(dialog),
                    ),
            );
        }
        root
    }
}
