//! 窗口定位、注册表、外壳执行、单实例等 Win32 公共工具。

use crate::models::ShowPosition;
use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Globalization::GetUserDefaultLocaleName,
        Graphics::Gdi::{GetDC, GetPixel, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow, ReleaseDC},
        System::Registry::{
            HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegDeleteKeyValueW,
            RegGetValueW, RegSetKeyValueW,
        },
        UI::{
            HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
            Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR},
};

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

pub fn hwnd_of(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => {
            Some(HWND(handle.hwnd.get() as *mut std::ffi::c_void))
        }
        _ => None,
    }
}

/// 是否支持 DWM SystemBackdrop（Windows 11 22H2 / build 22621，参照 Arke 的 supports_system_backdrop）。
pub fn supports_system_backdrop() -> bool {
    os_build().is_some_and(|build| build >= 22621)
}

/// 读取真实系统 build（RtlGetVersion 不受兼容性清单影响）。
fn os_build() -> Option<u32> {
    use std::sync::OnceLock;
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
    static BUILD: OnceLock<Option<u32>> = OnceLock::new();
    BUILD
        .get_or_init(|| {
            #[link(name = "ntdll")]
            unsafe extern "system" {
                fn RtlGetVersion(info: *mut OSVERSIONINFOW) -> windows::Win32::Foundation::NTSTATUS;
            }
            let mut info = OSVERSIONINFOW {
                dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
                ..Default::default()
            };
            let status = unsafe { RtlGetVersion(&mut info) };
            status.ok().ok().map(|_| info.dwBuildNumber)
        })
        .to_owned()
}

/// 按 Arke 的 Material 应用 Windows 11 DWM SystemBackdrop：
/// Mica=DWMSBT_MAINWINDOW(2)、MicaAlt=DWMSBT_TABBEDWINDOW(4)、
/// Acrylic=DWMSBT_TRANSIENTWINDOW(3)、Solid=DWMSBT_NONE(1)。
/// 同时设置沉浸式深色模式与圆角；Windows 10 上返回 false。
pub fn apply_window_backdrop(
    hwnd: HWND,
    material: crate::models::BackdropKind,
    dark: bool,
) -> bool {
    use crate::models::BackdropKind;
    use windows::Win32::Graphics::Dwm::{
        DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute,
    };
    unsafe {
        let dark_value = windows_core::BOOL(i32::from(dark));
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_value as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<windows_core::BOOL>() as u32,
        );
        // DWMWCP_ROUND (2) 与 WinUI 窗口一致的圆角
        let corner: u32 = 2;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        if !supports_system_backdrop() {
            return false;
        }
        let backdrop: u32 = match material {
            BackdropKind::Mica => 2,
            BackdropKind::MicaAlt => 4,
            BackdropKind::Acrylic => 3,
            BackdropKind::Solid => 1,
        };
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
    }
}

pub fn system_locale_name() -> String {
    let mut buf = [0u16; 85];
    let len = unsafe { GetUserDefaultLocaleName(&mut buf) };
    if len <= 0 {
        return String::new();
    }
    let slice = &buf[..(len as usize).saturating_sub(1)];
    String::from_utf16_lossy(slice)
}

// ===== 注册表 =====

pub fn reg_get_string(root: windows::Win32::System::Registry::HKEY, subkey: &str, value: &str) -> Option<String> {
    let subkey_w = to_wide(subkey);
    let value_w = to_wide(value);
    let mut size = 0u32;
    let mut ty = windows::Win32::System::Registry::REG_VALUE_TYPE::default();
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            PCWSTR(value_w.as_ptr()),
            RRF_RT_REG_SZ,
            Some(&mut ty),
            None,
            Some(&mut size),
        )
    };
    if status.is_err() || size == 0 {
        return None;
    }
    let mut buf = vec![0u16; (size as usize / 2).max(1) + 1];
    let mut size2 = (buf.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            PCWSTR(value_w.as_ptr()),
            RRF_RT_REG_SZ,
            Some(&mut ty),
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size2),
        )
    };
    if status.is_err() {
        return None;
    }
    Some(from_wide(&buf))
}

pub fn reg_get_dword(root: windows::Win32::System::Registry::HKEY, subkey: &str, value: &str) -> Option<u32> {
    let subkey_w = to_wide(subkey);
    let value_w = to_wide(value);
    let mut data = 0u32;
    let mut size = 4u32;
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            PCWSTR(value_w.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut _ as *mut _),
            Some(&mut size),
        )
    };
    status.is_ok().then_some(data)
}

pub fn reg_set_string(root: windows::Win32::System::Registry::HKEY, subkey: &str, value: &str, data: &str) -> Result<(), String> {
    let subkey_w = to_wide(subkey);
    let value_w = to_wide(value);
    let data_w = to_wide(data);
    let bytes = unsafe {
        std::slice::from_raw_parts(data_w.as_ptr() as *const u8, data_w.len() * 2)
    };
    let status = unsafe {
        RegSetKeyValueW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            PCWSTR(value_w.as_ptr()),
            windows::Win32::System::Registry::REG_SZ.0,
            Some(bytes.as_ptr() as *const _),
            bytes.len() as u32,
        )
    };
    if status.is_ok() {
        Ok(())
    } else {
        Err(format!("registry write failed: {:?}", status))
    }
}

pub fn reg_set_dword(root: windows::Win32::System::Registry::HKEY, subkey: &str, value: &str, data: u32) -> Result<(), String> {
    let subkey_w = to_wide(subkey);
    let value_w = to_wide(value);
    let bytes = data.to_le_bytes();
    let status = unsafe {
        RegSetKeyValueW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            PCWSTR(value_w.as_ptr()),
            windows::Win32::System::Registry::REG_DWORD.0,
            Some(bytes.as_ptr() as *const _),
            bytes.len() as u32,
        )
    };
    if status.is_ok() {
        Ok(())
    } else {
        Err(format!("registry write failed: {:?}", status))
    }
}

pub fn reg_delete_value(root: windows::Win32::System::Registry::HKEY, subkey: &str, value: &str) -> Result<(), String> {
    let subkey_w = to_wide(subkey);
    let value_w = to_wide(value);
    let status = unsafe { RegDeleteKeyValueW(root, PCWSTR(subkey_w.as_ptr()), PCWSTR(value_w.as_ptr())) };
    if status.is_ok() {
        Ok(())
    } else {
        Err(format!("registry delete failed: {:?}", status))
    }
}

pub fn registry_hkcu() -> windows::Win32::System::Registry::HKEY {
    HKEY_CURRENT_USER
}

pub fn registry_hkcr() -> windows::Win32::System::Registry::HKEY {
    HKEY_CLASSES_ROOT
}

// ===== 窗口 =====

/// 窗口句柄是否仍对应一个有效窗口（用于窗口销毁后停止后台几何监视任务）。
pub fn window_is_valid(hwnd: HWND) -> bool {
    unsafe { IsWindow(Some(hwnd)).as_bool() }
}

/// 请求关闭窗口（发送 WM_CLOSE，走统一的 should_close 流程）。
pub fn request_close_window(hwnd: HWND) {
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

pub fn window_is_visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() }
}

pub fn window_is_minimized(hwnd: HWND) -> bool {
    unsafe { IsIconic(hwnd).as_bool() }
}

pub fn window_is_maximized(hwnd: HWND) -> bool {
    unsafe { IsZoomed(hwnd).as_bool() }
}

pub fn cursor_pos() -> (i32, i32) {
    let mut pt = POINT::default();
    let _ = unsafe { GetCursorPos(&mut pt) };
    (pt.x, pt.y)
}

pub fn get_dpi_for_window(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 96.0 } else { dpi as f32 }
}

fn dpi_for_point(x: i32, y: i32) -> f32 {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut dx: u32 = 0;
        let mut dy: u32 = 0;
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx > 0 {
            return dx as f32;
        }
    }
    96.0
}

fn work_area_for_point(x: i32, y: i32) -> RECT {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            return info.rcWork;
        }
    }
    RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    }
}

fn work_area_for_window(hwnd: HWND) -> RECT {
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            return info.rcWork;
        }
    }
    RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    }
}

fn clamp(v: i32, lo: i32, hi: i32) -> i32 {
    if hi < lo { lo } else { v.clamp(lo, hi) }
}

/// 按“显示位置”计算物理像素坐标（与 C# WindowPositionHelper.Compute 一致）。
pub fn compute_window_position(
    hwnd: HWND,
    show_position: ShowPosition,
    logical_w: f64,
    logical_h: f64,
    last_x: i32,
    last_y: i32,
) -> (i32, i32) {
    let valid_pos = |x: i32, y: i32| x != -1 && y != -1 && x > -32000 && y > -32000;
    if show_position == ShowPosition::LastPosition && valid_pos(last_x, last_y) {
        let area = work_area_for_point(last_x, last_y);
        let scale = dpi_for_point(last_x, last_y) / 96.0;
        let w = (logical_w * scale as f64).round() as i32;
        let h = (logical_h * scale as f64).round() as i32;
        let x = clamp(last_x, area.left, area.left.max(area.right - w));
        let y = clamp(last_y, area.top, area.top.max(area.bottom - h));
        return (x, y);
    }
    let area = work_area_for_window(hwnd);
    let scale = get_dpi_for_window(hwnd) / 96.0;
    let w = (logical_w * scale as f64).round() as i32;
    let h = (logical_h * scale as f64).round() as i32;
    match show_position {
        ShowPosition::TopLeft => (area.left, area.top),
        ShowPosition::TopRight => (area.right - w, area.top),
        ShowPosition::BottomLeft => (area.left, area.bottom - h),
        ShowPosition::BottomRight => (area.right - w, area.bottom - h),
        ShowPosition::FollowMouse => {
            let (cx, cy) = cursor_pos();
            let mouse_area = work_area_for_point(cx, cy);
            let mouse_scale = dpi_for_point(cx, cy) / 96.0;
            let mw = (logical_w * mouse_scale as f64).round() as i32;
            let mh = (logical_h * mouse_scale as f64).round() as i32;
            let x = clamp(cx - mw / 2, mouse_area.left, mouse_area.left.max(mouse_area.right - mw));
            let y = clamp(cy - mh / 2, mouse_area.top, mouse_area.top.max(mouse_area.bottom - mh));
            (x, y)
        }
        ShowPosition::Center | ShowPosition::LastPosition => {
            (area.left + (area.right - area.left - w) / 2, area.top + (area.bottom - area.top - h) / 2)
        }
    }
}

pub fn get_window_rect(hwnd: HWND) -> RECT {
    let mut rect = RECT::default();
    let _ = unsafe { GetWindowRect(hwnd, &mut rect) };
    rect
}

pub fn get_client_rect(hwnd: HWND) -> RECT {
    let mut rect = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut rect) };
    rect
}

/// 以逻辑客户区尺寸调整窗口大小（含边框修正）。
pub fn apply_client_size(hwnd: HWND, logical_w: f64, logical_h: f64) {
    let scale = get_dpi_for_window(hwnd) / 96.0;
    let outer = get_window_rect(hwnd);
    let client = get_client_rect(hwnd);
    let frame_dx = (outer.right - outer.left) - (client.right - client.left);
    let frame_dy = (outer.bottom - outer.top) - (client.bottom - client.top);
    let w = (logical_w * scale as f64).round() as i32 + frame_dx;
    let h = (logical_h * scale as f64).round() as i32 + frame_dy;
    if w <= 0 || h <= 0 {
        return;
    }
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            w.max(1),
            h.max(1),
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

pub fn position_window(hwnd: HWND, show_position: ShowPosition, logical_w: f64, logical_h: f64, last_x: i32, last_y: i32) {
    apply_client_size(hwnd, logical_w, logical_h);
    let (x, y) = compute_window_position(hwnd, show_position, logical_w, logical_h, last_x, last_y);
    unsafe {
        let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

pub fn set_resizable(hwnd: HWND, resizable: bool) {
    unsafe {
        let mut style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        if resizable {
            style |= (WS_THICKFRAME | WS_MAXIMIZEBOX).0;
        } else {
            style &= !(WS_THICKFRAME.0 | WS_MAXIMIZEBOX.0);
        }
        SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);
    }
}

pub fn set_always_on_top(hwnd: HWND, topmost: bool) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            if topmost { Some(HWND_TOPMOST) } else { Some(HWND_NOTOPMOST) },
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// 显示窗口：恢复最小化、临时置顶并激活；keep_topmost 决定激活后是否保留置顶。
pub fn show_window(hwnd: HWND, keep_topmost: bool) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        if !keep_topmost {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_NOTOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

pub fn hide_window(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

/// 应用窗口图标（任务栏使用 16/32 尺寸图标，来自 exe 资源）。
pub fn apply_app_icon(hwnd: HWND) {
    unsafe {
        let module = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
        let instance = windows::Win32::Foundation::HINSTANCE(module.0);
        let small = LoadImageW(Some(instance), windows::core::PCWSTR(1 as *const u16), IMAGE_ICON, 16, 16, LR_DEFAULTCOLOR)
            .unwrap_or_default();
        let big = LoadImageW(Some(instance), windows::core::PCWSTR(1 as *const u16), IMAGE_ICON, 32, 32, LR_DEFAULTCOLOR)
            .unwrap_or_default();
        if !small.is_invalid() {
            let _ = SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(small.0 as isize)));
        }
        if !big.is_invalid() {
            let _ = SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(big.0 as isize)));
        }
    }
}

// ===== 外壳执行 =====

pub fn shell_execute(file: &str, args: Option<&str>, verb: &str) -> Result<(), String> {
    let file_w = HSTRING::from(file);
    let args_w = args.map(HSTRING::from);
    let verb_w = HSTRING::from(verb);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: PCWSTR(verb_w.as_ptr()),
        lpFile: PCWSTR(file_w.as_ptr()),
        lpParameters: match &args_w {
            Some(a) => PCWSTR(a.as_ptr()),
            None => PCWSTR::null(),
        },
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| format!("{e}"))?;
    Ok(())
}

pub fn shell_execute_with_dir(
    file: &str,
    args: Option<&str>,
    verb: &str,
    workdir: Option<&str>,
) -> Result<(), String> {
    use windows::Win32::UI::Shell::SHELLEXECUTEINFOW;
    let file_w = HSTRING::from(file);
    let args_w = args.map(HSTRING::from);
    let verb_w = HSTRING::from(verb);
    let dir_w = workdir.map(HSTRING::from);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        lpVerb: PCWSTR(verb_w.as_ptr()),
        lpFile: PCWSTR(file_w.as_ptr()),
        lpParameters: match &args_w {
            Some(a) => PCWSTR(a.as_ptr()),
            None => PCWSTR::null(),
        },
        lpDirectory: match &dir_w {
            Some(d) => PCWSTR(d.as_ptr()),
            None => PCWSTR::null(),
        },
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| format!("{e}"))?;
    Ok(())
}

/// 以资源管理器（explorer.exe）为父进程启动可执行文件。
///
/// Windows 任务管理器会按父进程 PID 把子进程挂到启动器下面；直接用
/// ShellExecute/CreateProcess 启动时，被启动的应用会显示成 Daen Launcher 的子进程。
/// 这里通过 `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS` 把父进程指定为 shell（explorer），
/// 启动后的应用就会作为独立的顶层进程出现在任务管理器中。
/// 返回 false 时调用方应回退到 ShellExecuteExW。
pub fn launch_executable_detached(
    exe: &str,
    args: Option<&str>,
    workdir: Option<&str>,
) -> bool {
    use std::ffi::c_void;
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
            InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST, OpenProcess,
            PROCESS_CREATE_PROCESS, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS,
            STARTUPINFOEXW, UpdateProcThreadAttribute,
        },
    };

    // 组合命令行：exe 路径加引号，后面拼接原始参数（与 C# ProcessStartInfo.Arguments 一致）。
    let mut command_line = format!("\"{exe}\"");
    if let Some(args) = args.filter(|a| !a.trim().is_empty()) {
        command_line.push(' ');
        command_line.push_str(args);
    }
    let mut cmd_wide: Vec<u16> = command_line.encode_utf16().chain(std::iter::once(0)).collect();
    let exe_wide = to_wide(exe);
    let dir_wide = workdir.map(to_wide);

    unsafe {
        // 通过 GetShellWindow 拿到当前桌面 explorer 的 PID。
        let shell = GetShellWindow();
        if shell.0.is_null() {
            return false;
        }
        let mut explorer_pid = 0u32;
        let _ = GetWindowThreadProcessId(shell, Some(&mut explorer_pid));
        if explorer_pid == 0 {
            return false;
        }
        let Ok(explorer) = OpenProcess(PROCESS_CREATE_PROCESS, false, explorer_pid) else {
            return false;
        };

        // 分配 PROC_THREAD_ATTRIBUTE_LIST（大小由系统在第一次调用时给出）。
        let mut attr_size = 0usize;
        let _ = InitializeProcThreadAttributeList(None, 1, None, &mut attr_size);
        if attr_size == 0 {
            let _ = CloseHandle(explorer);
            return false;
        }
        let word = std::mem::size_of::<usize>();
        let mut attr_buf = vec![0usize; (attr_size + word - 1) / word];
        let attr_list = LPPROC_THREAD_ATTRIBUTE_LIST(attr_buf.as_mut_ptr() as *mut c_void);
        if InitializeProcThreadAttributeList(Some(attr_list), 1, None, &mut attr_size).is_err() {
            let _ = CloseHandle(explorer);
            return false;
        }
        let updated = UpdateProcThreadAttribute(
            attr_list,
            0,
            PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize,
            Some(&explorer as *const _ as *const c_void),
            std::mem::size_of::<windows::Win32::Foundation::HANDLE>(),
            None,
            None,
        )
        .is_ok();

        let mut result = false;
        if updated {
            let mut startup = STARTUPINFOEXW::default();
            startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
            startup.lpAttributeList = attr_list;
            let mut info = PROCESS_INFORMATION::default();
            let dir_ptr = dir_wide
                .as_ref()
                .map(|d| PCWSTR(d.as_ptr()))
                .unwrap_or(PCWSTR::null());
            result = CreateProcessW(
                PCWSTR(exe_wide.as_ptr()),
                Some(windows::core::PWSTR(cmd_wide.as_mut_ptr())),
                None,
                None,
                false,
                EXTENDED_STARTUPINFO_PRESENT,
                None,
                dir_ptr,
                &startup.StartupInfo,
                &mut info,
            )
            .is_ok();
            if result {
                let _ = CloseHandle(info.hProcess);
                let _ = CloseHandle(info.hThread);
            }
        }
        DeleteProcThreadAttributeList(attr_list);
        let _ = CloseHandle(explorer);
        result
    }
}

pub fn open_url(url: &str) -> Result<(), String> {
    shell_execute(url, None, "open")
}

pub fn open_folder(path: &str) {
    let _ = shell_execute("explorer.exe", Some(&format!("\"{}\"", path)), "open");
}

pub fn open_folder_select(path: &str) {
    let _ = shell_execute("explorer.exe", Some(&format!("/select,\"{}\"", path)), "open");
}

pub fn launch_process(command: &str, args: &str) -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    let mut cmd = Command::new(command);
    if !args.is_empty() {
        cmd.raw_arg(args);
    }
    cmd.spawn().is_ok()
}

pub fn current_exe_path() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn restart_self() -> bool {
    let exe = current_exe_path();
    match std::process::Command::new(&exe).spawn() {
        Ok(_) => true,
        Err(_) => false,
    }
}

/// 写错误日志到 data/crash.log（部分异常不崩溃，只记录）。
pub fn append_crash_log(text: &str) {
    use std::io::Write;
    let path = crate::store::data_root().join("crash.log");
    let line = format!("{} {}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), text);
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(line.as_bytes());
    }
}

/// 打开文件夹选择框（rfd）。
pub fn pick_folder(start_dir: Option<&str>) -> Option<String> {
    let mut dialog = rfd::FileDialog::new();
    if let Some(dir) = start_dir
        && std::path::Path::new(dir).exists()
    {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_folder().map(|p| p.to_string_lossy().to_string())
}

pub fn pick_save_file(default_name: &str, extension: &str) -> Option<String> {
    rfd::FileDialog::new()
        .set_file_name(default_name)
        .add_filter(extension, &[extension])
        .save_file()
        .map(|p| p.to_string_lossy().to_string())
}

pub fn pick_open_file(filter: Option<&str>) -> Option<String> {
    let mut dialog = rfd::FileDialog::new();
    if let Some(ext) = filter {
        if ext == "*" {
            dialog = dialog.add_filter("All Files", &["*"]);
        } else {
            dialog = dialog.add_filter(ext, &[ext]);
        }
    }
    dialog.pick_file().map(|p| p.to_string_lossy().to_string())
}

/// 单实例：创建互斥体与激活事件。返回 None 表示已有实例（已通知旧实例激活）。
pub struct InstanceGuard {
    mutex: windows::Win32::Foundation::HANDLE,
    event: windows::Win32::Foundation::HANDLE,
    pub is_owner: bool,
}

pub fn acquire_single_instance() -> Option<InstanceGuard> {
    use windows::Win32::{
        Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
        System::Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject},
    };
    let mutex_name = to_wide("DaenLauncher_SingleInstance_Mutex");
    let event_name = to_wide("DaenLauncher_Activate_Event");
    unsafe {
        let event = CreateEventW(None, false, false, PCWSTR(event_name.as_ptr())).ok()?;
        let mutex = CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr())).ok()?;
        let already = GetLastError() == ERROR_ALREADY_EXISTS;
        if already {
            // 等旧实例最多 3 秒（重启场景），仍存在则通知其激活
            let _ = WaitForSingleObject(mutex, 3000);
            let _ = SetEvent(event);
            let _ = windows::Win32::Foundation::CloseHandle(mutex);
            let _ = windows::Win32::Foundation::CloseHandle(event);
            return None;
        }
        Some(InstanceGuard {
            mutex,
            event,
            is_owner: true,
        })
    }
}

impl InstanceGuard {
    /// 启动后台线程等待激活事件，收到后回调。
    pub fn spawn_activation_listener<F: Fn() + Send + 'static>(&self, callback: F) {
        use windows::Win32::System::Threading::WaitForSingleObject;
        let event_raw = self.event.0 as isize;
        std::thread::spawn(move || {
            loop {
                let result = unsafe {
                    WaitForSingleObject(
                        windows::Win32::Foundation::HANDLE(event_raw as *mut std::ffi::c_void),
                        u32::MAX,
                    )
                };
                if result.0 != 0 {
                    break;
                }
                callback();
            }
        });
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.mutex);
            let _ = windows::Win32::Foundation::CloseHandle(self.event);
        }
    }
}

pub fn post_show_window_from_thread(hwnd: HWND, keep_topmost: bool) {
    // 在非 UI 线程也可安全调用 ShowWindow/SetForegroundWindow。
    show_window(hwnd, keep_topmost);
}


static PICK_RESULT: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn pick_color_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && wparam.0 as u32 == 0x0201 {
        let (x, y) = cursor_pos();
        unsafe {
            let dc = GetDC(None);
            let c = GetPixel(dc, x, y);
            ReleaseDC(None, dc);
            let v = c.0;
            let r = (v & 0xff) as u32;
            let g = ((v >> 8) & 0xff) as u32;
            let b = ((v >> 16) & 0xff) as u32;
            PICK_RESULT.store(0x0100_0000 | (r << 16) | (g << 8) | b, Ordering::Release);
        }
        unsafe {
            PostQuitMessage(0);
        }
        return LRESULT(1);
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// 阻塞等待用户在屏幕上左键取色，返回 RGB。
pub fn pick_screen_color() -> Option<(u8, u8, u8)> {
    PICK_RESULT.store(0, Ordering::Release);
    let result = std::thread::spawn(|| unsafe {
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(pick_color_hook_proc), None, 0);
        let Ok(hook) = hook else { return None };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
        let _ = UnhookWindowsHookEx(hook);
        let stored = PICK_RESULT.load(Ordering::Acquire);
        if stored == 0 {
            return None;
        }
        let r = ((stored >> 16) & 0xff) as u8;
        let g = ((stored >> 8) & 0xff) as u8;
        let b = (stored & 0xff) as u8;
        Some((r, g, b))
    })
    .join()
    .ok()
    .flatten();
    result
}
