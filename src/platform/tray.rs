//! 系统托盘图标、原生右键菜单、全局快捷键、低级鼠标/键盘钩子。
//! 全部运行在独立消息循环线程上。

use std::{
    collections::HashSet,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicIsize, Ordering},
    },
    time::Instant,
};

use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey},
            Shell::{
                NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
                NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

use super::win::{from_wide, to_wide};

const WM_TRAYICON: u32 = WM_APP + 1;
const WM_APP_RELOAD: u32 = WM_APP + 2;
const WM_APP_NOTIFY: u32 = WM_APP + 3;
const WM_APP_TRAY_HWND_READY: u32 = WM_APP + 4;
const WM_APP_SHUTDOWN: u32 = WM_APP + 5;

const TRAY_UID: u32 = 1;
const MOD_NOREPEAT: u32 = 0x4000;

static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static PENDING_NOTIFY: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

fn emit(event: crate::state::HostEvent) {
    if let Some(host) = crate::state::try_host() {
        host.emit(event);
    }
}

fn wide_fixed<const N: usize>(text: &str) -> [u16; N] {
    let mut buf = [0u16; N];
    for (i, unit) in text.encode_utf16().take(N - 1).enumerate() {
        buf[i] = unit;
    }
    buf
}

fn show_tray_menu(hwnd: HWND) {
    unsafe {
        let (x, y) = crate::platform::cursor_pos();
        let Ok(menu) = CreatePopupMenu() else { return };
        let show_hide = to_wide(&crate::i18n::t("Tray.ShowHide"));
        let settings = to_wide(&crate::i18n::t("Tray.Settings"));
        let about = to_wide(&crate::i18n::t("Tray.About"));
        let exit = to_wide(&crate::i18n::t("Tray.Exit"));
        let _ = AppendMenuW(menu, MF_STRING, 1, PCWSTR(show_hide.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, 2, PCWSTR(settings.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, 3, PCWSTR(about.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, 4, PCWSTR(exit.as_ptr()));
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN,
            x,
            y,
            Some(0),
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        match cmd.0 {
            1 => emit(crate::state::HostEvent::ToggleMain),
            2 => emit(crate::state::HostEvent::ShowSettings(None)),
            3 => emit(crate::state::HostEvent::ShowSettings(Some(
                crate::state::SettingsPage::About,
            ))),
            4 => emit(crate::state::HostEvent::QuitRequested),
            _ => {}
        }
    }
}

fn tray_icon_data(hwnd: HWND, with_tip: bool) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_UID,
        ..Default::default()
    };
    if with_tip {
        let title = crate::state::display_title();
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = WM_TRAYICON;
        data.szTip = wide_fixed(&title);
        unsafe {
            let module = GetModuleHandleW(None).unwrap_or_default();
            let instance = windows::Win32::Foundation::HINSTANCE(module.0);
            // 图标资源 ID 为 1（build.rs 嵌入）
            if let Ok(icon) = LoadImageW(
                Some(instance),
                PCWSTR(1 as *const u16),
                IMAGE_ICON,
                32,
                32,
                LR_DEFAULTCOLOR,
            ) {
                data.hIcon = windows::Win32::UI::WindowsAndMessaging::HICON(icon.0);
            }
        }
    }
    data
}

fn add_tray_icon(hwnd: HWND) {
    let data = tray_icon_data(hwnd, true);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &data);
    }
}

fn refresh_tray_tip(hwnd: HWND) {
    let mut data = tray_icon_data(hwnd, false);
    data.uFlags = NIF_TIP;
    data.szTip = wide_fixed(&crate::state::display_title());
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

fn show_balloon(hwnd: HWND, title: &str, message: &str) {
    let mut data = tray_icon_data(hwnd, false);
    data.uFlags = NIF_INFO;
    data.szInfoTitle = wide_fixed(title);
    data.szInfo = wide_fixed(message);
    data.dwInfoFlags = NIIF_INFO;
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

// ===== 全局快捷键 =====

fn reload_hotkeys(hwnd: HWND) {
    let Some(host) = crate::state::try_host() else {
        return;
    };
    let settings = host.settings_snapshot();
    unsafe {
        for id in 1..=6 {
            let _ = UnregisterHotKey(Some(hwnd), id);
        }
        let mut register = |id: i32, enabled: bool, modifiers: i32, vk: i32| {
            if enabled && vk > 0 {
                let _ = RegisterHotKey(
                    Some(hwnd),
                    id,
                    windows::Win32::UI::Input::KeyboardAndMouse::HOT_KEY_MODIFIERS(
                        (modifiers as u32) | MOD_NOREPEAT,
                    ),
                    vk as u32,
                );
            }
        };
        register(
            1,
            settings.trigger_hotkey,
            settings.hotkey_modifiers,
            settings.hotkey_virtual_key,
        );
        register(
            2,
            settings.todo_trigger_hotkey,
            settings.todo_hotkey_modifiers,
            settings.todo_hotkey_virtual_key,
        );
        register(
            3,
            settings.note_trigger_hotkey,
            settings.note_hotkey_modifiers,
            settings.note_hotkey_virtual_key,
        );
        register(
            4,
            settings.clipboard_trigger_hotkey,
            settings.clipboard_hotkey_modifiers,
            settings.clipboard_hotkey_virtual_key,
        );
        register(
            5,
            settings.tools_trigger_hotkey,
            settings.tools_hotkey_modifiers,
            settings.tools_hotkey_virtual_key,
        );
        register(
            6,
            settings.wallpaper_trigger_hotkey,
            settings.wallpaper_hotkey_modifiers,
            settings.wallpaper_hotkey_virtual_key,
        );
    }
}

// ===== 全局低级钩子 =====

static MOUSE_HOOK: Mutex<Option<isize>> = Mutex::new(None);
static KEYBOARD_HOOK: Mutex<Option<isize>> = Mutex::new(None);

struct DoubleTapState {
    pressed: HashSet<u32>,
    last_ctrl: Option<Instant>,
    last_alt: Option<Instant>,
}

static KEY_STATE: OnceLock<Mutex<DoubleTapState>> = OnceLock::new();

fn key_state() -> &'static Mutex<DoubleTapState> {
    KEY_STATE.get_or_init(|| {
        Mutex::new(DoubleTapState {
            pressed: HashSet::new(),
            last_ctrl: None,
            last_alt: None,
        })
    })
}

unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam.0 as u32;
        let Some(host) = crate::state::try_host() else {
            return unsafe { CallNextHookEx(None, code, wparam, lparam) };
        };
        let settings = host.settings_snapshot();
        if msg == 0x020B {
            // WM_XBUTTONDOWN
            if settings.trigger_side_button {
                let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
                let button = ((info.mouseData >> 16) & 0xFFFF) as u16;
                let matches = match settings.side_button {
                    crate::models::SideMouseButton::Back => button == 1,
                    crate::models::SideMouseButton::Forward => button == 2,
                };
                if matches {
                    emit(crate::state::HostEvent::ToggleMain);
                }
            }
        } else if msg == 0x0207 && settings.trigger_middle_button {
            // WM_MBUTTONDOWN
            emit(crate::state::HostEvent::ToggleMain);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn keyboard_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let Some(host) = crate::state::try_host() else {
            return unsafe { CallNextHookEx(None, code, wparam, lparam) };
        };
        let settings = host.settings_snapshot();
        let msg = wparam.0 as u32;
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let vk = info.vkCode;
        if msg == 0x0101 || msg == 0x0105 {
            // KEYUP / SYSKEYUP
            if let Ok(mut state) = key_state().lock() {
                state.pressed.remove(&vk);
            }
        } else if msg == 0x0100 || msg == 0x0104 {
            // KEYDOWN / SYSKEYDOWN
            let is_ctrl = matches!(vk, 0x11 | 0xA2 | 0xA3);
            let is_alt = matches!(vk, 0x12 | 0xA4 | 0xA5);
            if is_ctrl || is_alt {
                let mut should_toggle = false;
                if let Ok(mut state) = key_state().lock() {
                    if !state.pressed.insert(vk) {
                        // 自动重复，忽略
                    } else if is_ctrl && settings.trigger_ctrl_twice {
                        let now = Instant::now();
                        if let Some(last) = state.last_ctrl {
                            if now.duration_since(last) <= std::time::Duration::from_millis(500) {
                                should_toggle = true;
                                state.last_ctrl = None;
                                state.last_alt = None;
                            } else {
                                state.last_ctrl = Some(now);
                            }
                        } else {
                            state.last_ctrl = Some(now);
                        }
                    } else if is_alt && settings.trigger_alt_twice {
                        let now = Instant::now();
                        if let Some(last) = state.last_alt {
                            if now.duration_since(last) <= std::time::Duration::from_millis(500) {
                                should_toggle = true;
                                state.last_ctrl = None;
                                state.last_alt = None;
                            } else {
                                state.last_alt = Some(now);
                            }
                        } else {
                            state.last_alt = Some(now);
                        }
                    }
                }
                if should_toggle {
                    emit(crate::state::HostEvent::ToggleMain);
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn apply_hooks() {
    let Some(host) = crate::state::try_host() else {
        return;
    };
    let settings = host.settings_snapshot();
    let need_mouse = settings.trigger_side_button || settings.trigger_middle_button;
    let need_keyboard = settings.trigger_ctrl_twice || settings.trigger_alt_twice;

    if let Ok(mut hook) = MOUSE_HOOK.lock() {
        if need_mouse && hook.is_none() {
            if let Ok(h) = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), None, 0) } {
                *hook = Some(h.0 as isize);
            }
        } else if !need_mouse {
            if let Some(raw) = hook.take() {
                let _ = unsafe { UnhookWindowsHookEx(HHOOK(raw as *mut std::ffi::c_void)) };
            }
        }
    }
    if let Ok(mut hook) = KEYBOARD_HOOK.lock() {
        if need_keyboard && hook.is_none() {
            if let Ok(h) =
                unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), None, 0) }
            {
                *hook = Some(h.0 as isize);
            }
        } else if !need_keyboard {
            if let Some(raw) = hook.take() {
                let _ = unsafe { UnhookWindowsHookEx(HHOOK(raw as *mut std::ffi::c_void)) };
            }
            if let Ok(mut state) = key_state().lock() {
                state.pressed.clear();
                state.last_ctrl = None;
                state.last_alt = None;
            }
        }
    }
}

// ===== 消息窗口线程 =====

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TRAYICON => {
            let event = lparam.0 as u32;
            if event == 0x0203 {
                // WM_LBUTTONDBLCLK
                emit(crate::state::HostEvent::ToggleMain);
            } else if event == 0x0205 {
                // WM_RBUTTONUP
                show_tray_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            let id = wparam.0 as i32;
            match id {
                1 => emit(crate::state::HostEvent::ToggleMain),
                2 => emit(crate::state::HostEvent::ToggleAux(
                    crate::state::AuxWindow::Todo,
                )),
                3 => emit(crate::state::HostEvent::ToggleAux(
                    crate::state::AuxWindow::Note,
                )),
                4 => emit(crate::state::HostEvent::ToggleAux(
                    crate::state::AuxWindow::Clipboard,
                )),
                5 => emit(crate::state::HostEvent::ToggleAux(
                    crate::state::AuxWindow::Tools,
                )),
                6 => emit(crate::state::HostEvent::ToggleAux(
                    crate::state::AuxWindow::Wallpaper,
                )),
                _ => {}
            }
            LRESULT(0)
        }
        WM_APP_RELOAD => {
            reload_hotkeys(hwnd);
            apply_hooks();
            refresh_tray_tip(hwnd);
            LRESULT(0)
        }
        WM_APP_NOTIFY => {
            refresh_tray_tip(hwnd);
            let pending: Vec<(String, String)> = {
                let mut guard = PENDING_NOTIFY.lock().unwrap();
                guard.drain(..).collect()
            };
            for (title, message) in pending {
                show_balloon(hwnd, &title, &message);
            }
            LRESULT(0)
        }
        WM_APP_SHUTDOWN => {
            let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &tray_icon_data(hwnd, false)) };
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// 启动托盘/快捷键/钩子消息线程（应用启动时调用一次）。
pub fn start() {
    std::thread::spawn(|| unsafe {
        let module = GetModuleHandleW(None).unwrap_or_default();
        let instance = HINSTANCE(module.0);
        let class_name = w!("DaenLauncher_TrayWnd");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance,
            lpszClassName: class_name,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        let hwnd = match CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("DaenLauncher"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        ) {
            Ok(h) => h,
            Err(_) => return,
        };
        TRAY_HWND.store(hwnd.0 as isize, Ordering::Release);
        add_tray_icon(hwnd);
        // 任务栏重建消息
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        reload_hotkeys(hwnd);
        apply_hooks();
        let _ = PostMessageW(None, 0, WPARAM(0), LPARAM(0));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, Some(hwnd), 0, 0).as_bool() {
            if msg.message == taskbar_created && taskbar_created != 0 {
                add_tray_icon(hwnd);
            } else {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let _ = Shell_NotifyIconW(NIM_DELETE, &tray_icon_data(hwnd, false));
    });
}

/// 让托盘线程重新注册快捷键、钩子并刷新提示文本。
pub fn reload() {
    let hwnd = TRAY_HWND.load(Ordering::Acquire);
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(hwnd as *mut _)),
                WM_APP_RELOAD,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

/// 显示托盘气泡通知。
pub fn notify(title: &str, message: &str) {
    {
        let mut guard = PENDING_NOTIFY.lock().unwrap();
        guard.push((title.to_string(), message.to_string()));
    }
    let hwnd = TRAY_HWND.load(Ordering::Acquire);
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(hwnd as *mut _)),
                WM_APP_NOTIFY,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

#[allow(dead_code)]
fn _use_from_wide(s: &[u16]) -> String {
    from_wide(s)
}

/// 退出应用前移除托盘图标并结束消息线程。
pub fn shutdown() {
    let hwnd = TRAY_HWND.load(Ordering::Acquire);
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(hwnd as *mut _)),
                WM_APP_SHUTDOWN,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}
