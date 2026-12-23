//! 启动器项目启动、打开位置、复制路径、创建桌面快捷方式、外部文件拖入解析。

use crate::{
    launcher_paths::*,
    models::{LauncherItem, LauncherItemType, UWP_PATH_PREFIX},
    platform,
};
use std::path::Path;

/// 启动项目（as_admin 为 true 时对 Exe/Lnk/File 使用 runas）。
pub fn launch_item(item: &LauncherItem, as_admin: bool) -> Result<(), String> {
    let path = item.path.trim();
    if path.is_empty() {
        return Err("项目路径为空".into());
    }
    match item.item_type {
        LauncherItemType::Exe => {
            let args = if item.arguments.trim().is_empty() {
                None
            } else {
                Some(item.arguments.as_str())
            };
            let workdir = Path::new(path)
                .parent()
                .filter(|p| p.is_dir())
                .map(|p| p.to_string_lossy().to_string());
            if as_admin || item.run_as_admin {
                platform::shell_execute_with_dir(path, args, "runas", workdir.as_deref())
            } else if platform::launch_executable_detached(path, args, workdir.as_deref()) {
                Ok(())
            } else {
                // 无法使用 explorer 作为父进程时退回系统 ShellExecute
                platform::shell_execute_with_dir(path, args, "open", workdir.as_deref())
            }
        }
        LauncherItemType::Lnk => {
            if !(as_admin || item.run_as_admin)
                && let Some(mut resolved) = platform::shell::resolve_shortcut_file(path)
            {
                // 快捷方式解析成真实目标后，用 explorer 作为父进程启动，避免被任务管理器
                // 归到 Daen Launcher 进程组下。
                if !item.arguments.trim().is_empty() {
                    if !resolved.arguments.trim().is_empty() {
                        resolved.arguments.push(' ');
                    }
                    resolved.arguments.push_str(item.arguments.trim());
                }
                if resolved.item_type == LauncherItemType::Exe {
                    let args = if resolved.arguments.trim().is_empty() {
                        None
                    } else {
                        Some(resolved.arguments.as_str())
                    };
                    let workdir = Path::new(&resolved.path)
                        .parent()
                        .filter(|p| p.is_dir())
                        .map(|p| p.to_string_lossy().to_string());
                    if platform::launch_executable_detached(
                        &resolved.path,
                        args,
                        workdir.as_deref(),
                    ) {
                        return Ok(());
                    }
                } else if resolved.item_type != LauncherItemType::Lnk
                    && launch_item(&resolved, false).is_ok()
                {
                    return Ok(());
                }
            }
            let verb = if as_admin || item.run_as_admin {
                "runas"
            } else {
                "open"
            };
            let args = if item.arguments.trim().is_empty() {
                None
            } else {
                Some(item.arguments.as_str())
            };
            platform::shell_execute_with_dir(path, args, verb, None)
        }
        LauncherItemType::File => {
            let verb = if as_admin || item.run_as_admin {
                "runas"
            } else {
                "open"
            };
            let workdir = Path::new(path)
                .parent()
                .filter(|p| p.is_dir())
                .map(|p| p.to_string_lossy().to_string());
            let args = if item.arguments.trim().is_empty() {
                None
            } else {
                Some(item.arguments.as_str())
            };
            platform::shell_execute_with_dir(path, args, verb, workdir.as_deref())
        }
        LauncherItemType::Folder => {
            let args = format!("\"{path}\"");
            platform::shell_execute("explorer.exe", Some(&args), "open")
        }
        LauncherItemType::Url | LauncherItemType::Protocol => {
            let args = if item.arguments.trim().is_empty() {
                None
            } else {
                Some(item.arguments.as_str())
            };
            platform::shell_execute(path, args, "open")
        }
        LauncherItemType::Uwp => {
            let app_id = path
                .strip_prefix(UWP_PATH_PREFIX)
                .unwrap_or(path);
            let target = format!("{UWP_PATH_PREFIX}{app_id}");
            let args = format!("\"{target}\"");
            if platform::shell_execute("explorer.exe", Some(&args), "open").is_err() {
                return platform::shell_execute(&target, None, "open");
            }
            Ok(())
        }
    }
}

/// 打开项目所在位置（UWP/Url/Protocol 不处理）。
pub fn open_containing_folder(item: &LauncherItem) {
    match item.item_type {
        LauncherItemType::Uwp | LauncherItemType::Url | LauncherItemType::Protocol => {}
        LauncherItemType::Folder => {
            platform::open_folder_select(&item.path);
        }
        _ => {
            if let Some(dir) = Path::new(&item.path).parent()
                && dir.is_dir()
            {
                if Path::new(&item.path).is_file() {
                    platform::open_folder_select(&item.path);
                } else {
                    platform::open_folder(&dir.to_string_lossy());
                }
            }
        }
    }
}

pub fn copy_full_path(item: &LauncherItem) -> bool {
    platform::clipboard::set_text(&item.path)
}

// ===== 桌面快捷方式 =====

fn desktop_dir() -> Option<std::path::PathBuf> {
    unsafe {
        let guid = windows::core::GUID::from_u128(0xB4BFCC3A_DB2C_424C_B029_7FE99A87C641);
        let path = windows::Win32::UI::Shell::SHGetKnownFolderPath(
            &guid,
            windows::Win32::UI::Shell::KNOWN_FOLDER_FLAG(0),
            None,
        )
        .ok()?;
        let text = path.to_string().ok()?;
        windows::Win32::System::Com::CoTaskMemFree(Some(path.0 as *const _));
        Some(std::path::PathBuf::from(text))
    }
    .or_else(|| {
        std::env::var_os("USERPROFILE").map(|p| {
            std::path::PathBuf::from(p)
                .join("Desktop")
        })
    })
}

fn sanitize_file_name(name: &str) -> String {
    let invalid = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let mut cleaned: String = name
        .chars()
        .filter(|c| !invalid.contains(c) && !c.is_control())
        .collect::<String>()
        .trim()
        .to_string();
    if cleaned.chars().count() > 80 {
        cleaned = cleaned.chars().take(80).collect::<String>().trim().to_string();
    }
    if cleaned.is_empty() {
        cleaned = "Shortcut".to_string();
    }
    cleaned
}

fn unique_path(dir: &Path, base: &str, ext: &str) -> std::path::PathBuf {
    let mut candidate = dir.join(format!("{base}{ext}"));
    let mut index = 2u32;
    while candidate.exists() {
        candidate = dir.join(format!("{base} ({index}){ext}"));
        index += 1;
    }
    candidate
}

/// 创建桌面快捷方式；成功返回 true。
pub fn create_desktop_shortcut(item: &LauncherItem) -> bool {
    if item.name.trim().is_empty() || item.path.trim().is_empty() {
        return false;
    }
    let Some(desktop) = desktop_dir() else {
        return false;
    };
    let _ = std::fs::create_dir_all(&desktop);
    let base = sanitize_file_name(&item.name);
    match item.item_type {
        LauncherItemType::Url | LauncherItemType::Protocol => {
            let target = unique_path(&desktop, &base, ".url");
            platform::shell::create_url_shortcut(&target.to_string_lossy(), &item.path)
        }
        LauncherItemType::Uwp => {
            let target = unique_path(&desktop, &base, ".lnk");
            platform::shell::create_uwp_lnk(&target.to_string_lossy(), &item.path)
        }
        _ => {
            let target = unique_path(&desktop, &base, ".lnk");
            let workdir = Path::new(&item.path)
                .parent()
                .filter(|p| p.is_dir())
                .map(|p| p.to_string_lossy().to_string());
            platform::shell::create_lnk(
                &target.to_string_lossy(),
                &item.path,
                &item.arguments,
                workdir.as_deref(),
                Some(&item.name),
            )
        }
    }
}

// ===== 拖入文件解析 =====

/// 将外部拖入/选择的文件路径解析为启动器项目。
pub fn resolve_dropped_paths(paths: &[String]) -> Vec<LauncherItem> {
    let mut out = Vec::new();
    for raw in paths {
        let path = raw.trim();
        if path.is_empty() {
            continue;
        }
        if path.to_lowercase().starts_with("http://") || path.to_lowercase().starts_with("https://") {
            let name = url::Url::parse(path)
                .ok()
                .and_then(|u| u.host_str().map(|h| h.to_string()))
                .unwrap_or_else(|| path.to_string());
            out.push(LauncherItem {
                name,
                path: path.to_string(),
                item_type: LauncherItemType::Url,
                ..Default::default()
            });
            continue;
        }
        let lower_path = path.to_lowercase();
        if lower_path.starts_with("shell:appsfolder\\") {
            let name = item_default_name(path);
            out.push(LauncherItem {
                name,
                path: path.to_string(),
                item_type: LauncherItemType::Uwp,
                ..Default::default()
            });
            continue;
        }
        if Path::new(path).is_dir() {
            out.push(LauncherItem {
                name: item_default_name(path),
                path: path.to_string(),
                item_type: LauncherItemType::Folder,
                ..Default::default()
            });
            continue;
        }
        let ext = Path::new(path)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "lnk" | "url" => {
                if let Some(item) = platform::shell::resolve_shortcut_file(path) {
                    out.push(item);
                }
            }
            "exe" => out.push(LauncherItem {
                name: item_default_name(path),
                path: path.to_string(),
                item_type: LauncherItemType::Exe,
                ..Default::default()
            }),
            _ => {
                if Path::new(path).is_file() {
                    out.push(LauncherItem {
                        name: item_default_name(path),
                        path: path.to_string(),
                        item_type: LauncherItemType::File,
                        ..Default::default()
                    });
                }
            }
        }
    }
    out
}
