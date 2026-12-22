//! 系统 Toast 通知（壁纸更换成功时的大图通知，与 C# 版 ToastService 对齐）。
//!
//! 解包 Win32 应用发送通知需要一个已注册的 AUMID：
//! 1. 注册表 HKCU\Software\Classes\AppUserModelId\<AUMID> 写入显示名和图标；
//! 2. 在开始菜单创建带 AUMID 属性的快捷方式（缺失时自动创建）。
//! 通知模板使用 ToastGeneric：hero 大图 + 标题 + 日期 + 描述。

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use windows::{
    Data::Xml::Dom::XmlDocument,
    UI::Notifications::{ToastNotification, ToastNotificationManager},
    Win32::{
        Foundation::PROPERTYKEY,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize, IPersistFile,
                StructuredStorage::{
                    PROPVARIANT, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
                },
            },
            Registry::HKEY_CURRENT_USER,
            Variant::VT_LPWSTR,
        },
        UI::Shell::{IShellLinkW, ShellLink},
        UI::Shell::PropertiesSystem::IPropertyStore,
    },
    core::{GUID, HSTRING, Interface, PCWSTR, PWSTR},
};

/// 固定通知身份（Company.Product 形式）。
pub const AUMID: &str = "DaenMax.DaenLauncher";
/// 开始菜单快捷方式文件名。
const SHORTCUT_FILE_NAME: &str = "Daen Launcher.lnk";

static AUMID_ENSURED: AtomicBool = AtomicBool::new(false);

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn escape_xml_attr(text: &str) -> String {
    escape_xml(text).replace('\'', "&apos;")
}

fn file_path_to_uri(path: &Path) -> String {
    let normalized = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file:///");
    for byte in normalized.as_bytes() {
        match *byte {
            b' ' => out.push_str("%20"),
            b'#' => out.push_str("%23"),
            b'%' => out.push_str("%25"),
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b':' => {
                out.push(*byte as char)
            }
            other => out.push_str(&format!("%{:02X}", other)),
        }
    }
    out
}

/// 注册 AUMID：注册表 + 开始菜单带 AUMID 属性的快捷方式（幂等）。
fn ensure_aumid_registered() -> Result<(), String> {
    // ① 注册表：显示名 + 图标
    let app_name = crate::models::AppConfig::embedded().app_name;
    let _ = crate::platform::reg_set_string(
        HKEY_CURRENT_USER,
        &format!(r"Software\Classes\AppUserModelId\{AUMID}"),
        "DisplayName",
        &app_name,
    );
    if let Ok(exe) = std::env::current_exe() {
        let _ = crate::platform::reg_set_string(
            HKEY_CURRENT_USER,
            &format!(r"Software\Classes\AppUserModelId\{AUMID}"),
            "IconUri",
            &exe.to_string_lossy(),
        );
    }

    // ② 开始菜单快捷方式（进程内只创建一次）
    if AUMID_ENSURED.swap(true, Ordering::AcqRel) {
        return Ok(());
    }
    let Some(exe) = std::env::current_exe().ok() else {
        return Ok(());
    };
    let Some(shortcut_path) = start_menu_shortcut_path() else {
        return Ok(());
    };
    if shortcut_path.is_file() {
        return Ok(());
    }
    let _ = create_aumid_shortcut(&shortcut_path, &exe, AUMID);
    Ok(())
}

fn start_menu_shortcut_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join(SHORTCUT_FILE_NAME),
    )
}

/// 创建带 System.AppUserModel.ID 属性的 .lnk 快捷方式。
fn create_aumid_shortcut(shortcut_path: &Path, target: &Path, aumid: &str) -> Result<(), String> {
    if let Some(parent) = shortcut_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| -> Result<(), String> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| e.to_string())?;
            let target_h = HSTRING::from(target.to_string_lossy().as_ref());
            link.SetPath(PCWSTR(target_h.as_ptr()))
                .map_err(|e| e.to_string())?;
            if let Some(work) = target.parent() {
                let work_h = HSTRING::from(work.to_string_lossy().as_ref());
                let _ = link.SetWorkingDirectory(PCWSTR(work_h.as_ptr()));
            }
            // 把 AUMID 写进快捷方式属性存储
            let store: IPropertyStore = link.cast().map_err(|e| e.to_string())?;
            let key = PROPERTYKEY {
                fmtid: GUID::from_u128(0x9F4C_2855_9F79_4B39_A8D0_E1D42DE1D5F3),
                pid: 5,
            };
            let mut wide: Vec<u16> = aumid.encode_utf16().chain(std::iter::once(0)).collect();
            let mut pv = PROPVARIANT::default();
            pv.Anonymous.Anonymous = std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_LPWSTR,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 {
                    pwszVal: PWSTR(wide.as_mut_ptr()),
                },
            });
            store
                .SetValue(&key, &pv)
                .map_err(|e| e.to_string())?;
            store.Commit().map_err(|e| e.to_string())?;
            let persist: IPersistFile = link.cast().map_err(|e| e.to_string())?;
            let path_h = HSTRING::from(shortcut_path.to_string_lossy().as_ref());
            persist
                .Save(PCWSTR(path_h.as_ptr()), true)
                .map_err(|e| e.to_string())?;
            Ok(())
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        result
    }
}

/// 发送“壁纸已更换”大图 Toast 通知；任何失败只写 crash.log，不影响换壁纸主流程。
pub fn show_wallpaper_changed(title: &str, date_text: &str, copyright: &str, image_path: &Path) {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ensure_aumid_registered()?;
        let image_uri = file_path_to_uri(image_path);
        let xml = format!(
            "<toast><visual><binding template=\"ToastGeneric\">\
             <image placement=\"hero\" src=\"{}\"/>\
             <text>{}</text><text>{}</text><text>{}</text>\
             </binding></visual></toast>",
            escape_xml_attr(&image_uri),
            escape_xml(title),
            escape_xml(date_text),
            escape_xml(copyright),
        );
        let doc = XmlDocument::new().map_err(|e| e.to_string())?;
        doc.LoadXml(&HSTRING::from(xml.as_str()))
            .map_err(|e| e.to_string())?;
        let toast = ToastNotification::CreateToastNotification(&doc)
            .map_err(|e| e.to_string())?;
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))
            .map_err(|e| e.to_string())?;
        notifier.Show(&toast).map_err(|e| e.to_string())?;
        Ok::<(), String>(())
    }));
    let err = match result {
        Ok(Ok(())) => None,
        Ok(Err(e)) => Some(e),
        Err(_) => Some("toast panic".to_string()),
    };
    if let Some(e) = err {
        crate::platform::append_crash_log(&format!("Toast: {e}"));
    }
}
