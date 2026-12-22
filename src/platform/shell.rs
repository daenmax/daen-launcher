//! 快捷方式（.lnk / .url）解析与创建。

use std::path::Path;
use windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
        },
        UI::Shell::{IShellLinkW, ShellLink},
    },
    core::{HSTRING, Interface, PCWSTR},
};

use super::win::{from_wide, to_wide};

/// 解析 .lnk 的目标路径与参数。
pub fn resolve_lnk(path: &str) -> Option<(String, String)> {
    let result = std::thread::spawn({
        let path = path.to_string();
        move || resolve_lnk_inner(&path)
    })
    .join()
    .ok()
    .flatten();
    if result.is_some() {
        return result;
    }
    // 回退：把 .lnk 当文本尝试读取 URL=（极少见）
    read_url_shortcut(path).map(|u| (u.url, String::new()))
}

fn resolve_lnk_inner(path: &str) -> Option<(String, String)> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| -> Option<(String, String)> {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist: IPersistFile = link.cast().ok()?;
            let path_w = HSTRING::from(path);
            persist.Load(PCWSTR(path_w.as_ptr()), STGM_READ).ok()?;
            let mut target_buf = [0u16; 1040];
            link.GetPath(&mut target_buf, std::ptr::null_mut(), 0).ok()?;
            let target = from_wide(&target_buf).trim().to_string();
            if target.is_empty() {
                return None;
            }
            let mut args_buf = [0u16; 4096];
            let args = link
                .GetArguments(&mut args_buf)
                .ok()
                .map(|_| from_wide(&args_buf).trim().to_string())
                .unwrap_or_default();
            Some((target, args))
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        result
    }
}

#[derive(Debug, Clone)]
pub struct UrlShortcut {
    pub url: String,
    pub icon_file: Option<String>,
    pub icon_index: i32,
}

/// 读取 .url（Internet Shortcut）文件。
pub fn read_url_shortcut(path: &str) -> Option<UrlShortcut> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut url: Option<String> = None;
    let mut icon_file: Option<String> = None;
    let mut icon_index: i32 = 0;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim();
            let value = value.trim();
            if key.eq_ignore_ascii_case("URL") && url.is_none() {
                url = Some(value.to_string());
            } else if key.eq_ignore_ascii_case("IconFile") && icon_file.is_none() {
                icon_file = Some(value.to_string());
            } else if key.eq_ignore_ascii_case("IconIndex") {
                icon_index = value.parse().unwrap_or(0);
            }
        }
    }
    let url = url?;
    let icon_file = icon_file.filter(|p| !p.is_empty() && Path::new(p).is_file());
    Some(UrlShortcut {
        url,
        icon_file,
        icon_index,
    })
}

#[derive(Debug, Clone)]
pub struct CreatedShortcut {
    pub path: String,
    pub target: String,
    pub arguments: String,
    pub icon_file: Option<String>,
}

/// 解析 .lnk / .url 并分类（供拖入与添加项目使用）。
pub fn resolve_shortcut_file(path: &str) -> Option<crate::models::LauncherItem> {
    use crate::models::{LauncherItem, LauncherItemType};
    use crate::launcher_paths::*;
    let ext = Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if ext == "url" {
        let info = read_url_shortcut(path)?;
        let item_type = classify_url(&info.url);
        return Some(LauncherItem {
            name: item_default_name(path),
            path: info.url,
            item_type,
            icon_file: info.icon_file,
            ..Default::default()
        });
    }
    if ext != "lnk" {
        return None;
    }
    let name = item_default_name(path);
    let Some((target, args)) = resolve_lnk(path) else {
        return Some(LauncherItem {
            name,
            path: path.to_string(),
            item_type: LauncherItemType::Lnk,
            ..Default::default()
        });
    };
    let lower_target = target.to_lowercase();
    if lower_target.starts_with("http://") || lower_target.starts_with("https://") {
        return Some(LauncherItem {
            name,
            path: target,
            item_type: LauncherItemType::Url,
            ..Default::default()
        });
    }
    if let Some(pos) = target.find("://") {
        if pos > 0 && pos < 20 && !target.contains('\\') && !Path::new(&target).exists() {
            return Some(LauncherItem {
                name,
                path: target,
                item_type: LauncherItemType::Protocol,
                ..Default::default()
            });
        }
    }
    if target
        .to_lowercase()
        .starts_with("shell:appsfolder\\")
    {
        return Some(LauncherItem {
            name,
            path: target,
            item_type: LauncherItemType::Uwp,
            ..Default::default()
        });
    }
    if lower_target.ends_with(".exe") {
        let args = strip_browser_noise_arguments(&args);
        return Some(LauncherItem {
            name,
            path: target,
            item_type: LauncherItemType::Exe,
            arguments: args,
            ..Default::default()
        });
    }
    if Path::new(&target).is_file() {
        return Some(LauncherItem {
            name,
            path: target,
            item_type: LauncherItemType::File,
            arguments: args,
            ..Default::default()
        });
    }
    if !Path::new(&target).is_dir() {
        return Some(LauncherItem {
            name,
            path: path.to_string(),
            item_type: LauncherItemType::Lnk,
            ..Default::default()
        });
    }
    Some(LauncherItem {
        name,
        path: target,
        item_type: LauncherItemType::Folder,
        ..Default::default()
    })
}

/// 去除浏览器传入的 `--single-argument` 噪声参数。
pub fn strip_browser_noise_arguments(args: &str) -> String {
    let re = regex::Regex::new(r"(?i)--single-argument").unwrap();
    re.replace_all(args, "").trim().to_string()
}

/// 创建标准 .lnk 快捷方式。
pub fn create_lnk(
    shortcut_path: &str,
    target: &str,
    arguments: &str,
    working_dir: Option<&str>,
    description: Option<&str>,
) -> bool {
    let path = shortcut_path.to_string();
    let target = target.to_string();
    let args = arguments.to_string();
    let work = working_dir.map(|s| s.to_string());
    let desc = description.map(|s| s.to_string());
    std::thread::spawn(move || {
        unsafe {
            let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let ok = (|| -> bool {
                let Ok(link): Result<IShellLinkW, _> =
                    CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                else {
                    return false;
                };
                let target_h = HSTRING::from(target.as_str());
                if link.SetPath(PCWSTR(target_h.as_ptr())).is_err() {
                    return false;
                }
                if !args.is_empty() {
                    let args_h = HSTRING::from(args.as_str());
                    let _ = link.SetArguments(PCWSTR(args_h.as_ptr()));
                }
                if let Some(w) = work.as_deref().filter(|w| !w.is_empty()) {
                    let w_h = HSTRING::from(w);
                    let _ = link.SetWorkingDirectory(PCWSTR(w_h.as_ptr()));
                }
                if let Some(d) = desc.as_deref().filter(|d| !d.is_empty()) {
                    let d_h = HSTRING::from(d);
                    let _ = link.SetDescription(PCWSTR(d_h.as_ptr()));
                }
                let Ok(persist) = link.cast::<IPersistFile>() else {
                    return false;
                };
                let path_h = HSTRING::from(path.as_str());
                persist.Save(PCWSTR(path_h.as_ptr()), true).is_ok() && Path::new(&path).is_file()
            })();
            if init.is_ok() {
                CoUninitialize();
            }
            ok
        }
    })
    .join()
    .unwrap_or(false)
}

/// 创建 UWP 应用快捷方式（先尝试 PIDL，失败回退 explorer.exe 方式）。
pub fn create_uwp_lnk(shortcut_path: &str, uwp_path: &str) -> bool {
    let path = shortcut_path.to_string();
    let uwp = uwp_path.to_string();
    let result = std::thread::spawn(move || unsafe {
        use windows::Win32::UI::Shell::{Common::ITEMIDLIST, SHParseDisplayName};
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let ok = (|| -> bool {
            let app_id = uwp
                .strip_prefix("shell:AppsFolder\\")
                .or_else(|| {
                    if uwp.to_lowercase().starts_with("shell:appsfolder\\") {
                        Some(&uwp["shell:AppsFolder\\".len()..])
                    } else {
                        None
                    }
                })
                .unwrap_or(&uwp)
                .to_string();
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            let mut parsed = SHParseDisplayName(&HSTRING::from(uwp.as_str()), None, &mut pidl, 0, None)
                .is_ok()
                && !pidl.is_null();
            if !parsed {
                let moniker = format!(
                    "::{{1e87508d-89c2-42f0-8a7e-645a0f50ca58}}\\{}",
                    app_id
                );
                parsed = SHParseDisplayName(&HSTRING::from(moniker.as_str()), None, &mut pidl, 0, None)
                    .is_ok()
                    && !pidl.is_null();
            }
            if !parsed || pidl.is_null() {
                return false;
            }
            let link: IShellLinkW =
                match CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) {
                    Ok(l) => l,
                    Err(_) => {
                        CoTaskMemFree(Some(pidl as *const _));
                        return false;
                    }
                };
            let _ = link.SetIDList(pidl);
            let saved = link
                .cast::<IPersistFile>()
                .ok()
                .and_then(|p| p.Save(PCWSTR(HSTRING::from(path.as_str()).as_ptr()), true).ok())
                .is_some();
            CoTaskMemFree(Some(pidl as *const _));
            saved && Path::new(&path).is_file()
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        ok
    })
    .join()
    .unwrap_or(false);
    if result {
        return true;
    }
    let args = format!("\"{}\"", uwp_path);
    create_lnk(shortcut_path, "explorer.exe", &args, None, None)
}

/// 创建 .url 网址快捷方式。
pub fn create_url_shortcut(shortcut_path: &str, url: &str) -> bool {
    let normalized = url::Url::parse(url)
        .map(|u| u.to_string())
        .unwrap_or_else(|_| url.to_string());
    let content = format!("[InternetShortcut]\r\nURL={normalized}\r\n");
    std::fs::write(shortcut_path, content).is_ok() && Path::new(shortcut_path).is_file()
}

/// 读取 .lnk 的原始文本（这里用于 .lnk 文本回退）。
fn _read_lnk_text(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok()
}
