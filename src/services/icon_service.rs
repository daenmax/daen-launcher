//! 图标服务：分类/子分类图标查找与上传、项目图标缓存、favicon 抓取、UWP 应用列表与图标。

use crate::{
    launcher_paths::supports_favicon,
    models::{LauncherItem, LauncherItemType},
    platform,
    services::proxy::create_agent,
    store,
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, RwLock},
    time::Duration,
};

static FAILED_FAVICONS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn failed_favicons() -> &'static Mutex<HashSet<String>> {
    FAILED_FAVICONS.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn clear_failed_favicon(url: &str) {
    if let Ok(mut set) = failed_favicons().lock() {
        set.remove(url);
    }
}

pub fn has_failed_favicon(url: &str) -> bool {
    failed_favicons()
        .lock()
        .map(|set| set.contains(url))
        .unwrap_or(false)
}

pub fn mark_failed_favicon(url: &str) {
    if let Ok(mut set) = failed_favicons().lock() {
        set.insert(url.to_string());
    }
}

// ===== 分类/子分类图标 =====

pub fn is_emoji_icon(icon: &str) -> bool {
    let trimmed = icon.trim();
    !trimmed.is_empty() && !trimmed.contains('.') && !trimmed.contains('/') && !trimmed.contains('\\')
}

pub fn get_group_folders() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(store::icon_dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("group_") {
                continue;
            }
            if entry.path().is_dir() {
                let display = name.trim_start_matches("group_").to_string();
                if !display.trim().is_empty() {
                    out.push((display, entry.path()));
                }
            }
        }
    }
    out
}

pub fn get_system_icons() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(store::icon_system_dir()) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("png")).unwrap_or(false)
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
            {
                out.push(name.to_string());
            }
        }
    }
    out
}

/// 保存上传的自定义图标（10 位秒级时间戳文件名）。
pub fn save_uploaded_icon(bytes: &[u8]) -> Result<String, String> {
    let dir = store::icon_system_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = format!("{}.png", chrono::Utc::now().timestamp());
    let path = dir.join(&name);
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(name)
}

/// 按图标字符串查找 PNG 字节（emoji 返回 None）。
pub fn resolve_icon_png(icon: &str) -> Option<Vec<u8>> {
    if icon.trim().is_empty() || is_emoji_icon(icon) {
        return None;
    }
    let file_name = Path::new(icon)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())?;
    let system_path = store::icon_system_dir().join(&file_name);
    if system_path.is_file() {
        return std::fs::read(system_path).ok();
    }
    for (_, dir) in get_group_folders() {
        let candidate = dir.join(&file_name);
        if candidate.is_file() {
            return std::fs::read(candidate).ok();
        }
    }
    None
}

/// 自定义图标分组目录中全部文件名（用于选择器展示）。
pub fn get_group_icon_files(group_dir: &Path) -> Vec<String> {
    let mut files = Vec::new();
    if let Ok(entries) = std::fs::read_dir(group_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file()
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
            {
                files.push(name.to_string());
            }
        }
    }
    files
}

// ===== 项目图标缓存 =====

fn item_cache_path(item_id: &str) -> PathBuf {
    store::icon_cache_dir().join(format!("{item_id}.png"))
}

fn item_meta_path(item_id: &str) -> PathBuf {
    store::icon_cache_dir().join(format!("{item_id}.png.meta"))
}

pub fn delete_item_icon_cache(item_id: &str) {
    let _ = std::fs::remove_file(item_cache_path(item_id));
    let _ = std::fs::remove_file(item_meta_path(item_id));
}

/// 加载项目图标 PNG（优先缓存，失效则重新提取并写入缓存）。
pub fn load_item_icon_png(item: &LauncherItem) -> Option<Vec<u8>> {
    let cache = item_cache_path(&item.id);
    let meta = item_meta_path(&item.id);
    if cache.is_file()
        && meta.is_file()
        && let Ok(meta_text) = std::fs::read_to_string(&meta)
    {
        let cached_path = if let Some(stripped) = meta_text.strip_suffix("\r\n") {
            stripped
        } else if let Some(stripped) = meta_text.strip_suffix('\n') {
            stripped
        } else {
            meta_text.as_str()
        };
        if cached_path.trim() == item.path.trim() && let Ok(bytes) = std::fs::read(&cache) {
            return Some(bytes);
        }
    }
    let bytes = extract_item_icon(item)?;
    let _ = std::fs::create_dir_all(store::icon_cache_dir());
    let _ = std::fs::write(&cache, &bytes);
    let _ = std::fs::write(&meta, &item.path);
    Some(bytes)
}

fn extract_item_icon(item: &LauncherItem) -> Option<Vec<u8>> {
    if let Some(icon_file) = item.icon_file.as_deref() {
        if Path::new(icon_file).is_file() {
            if let Some(png) = platform::icon::extract_external_icon_png(icon_file, 0) {
                return Some(png);
            }
        }
    }
    match item.item_type {
        LauncherItemType::Url if supports_favicon(&item.path) => {
            if has_failed_favicon(&item.path) {
                return None;
            }
            match download_favicon(&item.path) {
                Some(png) => Some(png),
                None => {
                    mark_failed_favicon(&item.path);
                    None
                }
            }
        }
        LauncherItemType::Url | LauncherItemType::Protocol => {
            platform::icon::extract_protocol_icon_png(&item.path)
        }
        LauncherItemType::Uwp => platform::icon::extract_uwp_icon_png(&item.path),
        _ => platform::icon::extract_icon_png(&item.path),
    }
}

/// 刷新图标：删除缓存 + 清失败记录 + 重新加载。
pub fn refresh_item_icon(item: &LauncherItem) -> bool {
    delete_item_icon_cache(&item.id);
    clear_failed_favicon(&item.path);
    load_item_icon_png(item).is_some()
}

// ===== favicon =====

fn http_get_bytes(agent: &ureq::Agent, url: &str, limit: usize) -> Option<Vec<u8>> {
    let resp = agent.get(url).call().ok()?;
    if !(200..300).contains(&resp.status()) {
        return None;
    }
    let mut bytes = Vec::new();
    use std::io::Read;
    resp.into_reader().take(limit as u64).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

fn try_download_icon(agent: &ureq::Agent, url: &str) -> Option<Vec<u8>> {
    let bytes = http_get_bytes(agent, url, 1024 * 1024)?;
    if bytes.len() < 8 {
        return None;
    }
    platform::icon::decode_and_scale_png(&bytes, 128)
}

fn attr_value(tag: &str, attr: &str) -> Option<String> {
    let lower = tag.to_lowercase();
    let needle = format!("{attr}=");
    let mut search = 0usize;
    while let Some(pos) = lower[search..].find(&needle) {
        let idx = search + pos;
        // 确保是属性边界（前一个字符是空白）
        let boundary = idx == 0
            || tag[..idx]
                .chars()
                .next_back()
                .map(|c| c.is_whitespace())
                .unwrap_or(false);
        let val_start = idx + needle.len();
        if boundary && val_start < tag.len() {
            let rest = &tag[val_start..];
            let bytes = rest.as_bytes();
            if bytes.is_empty() {
                return None;
            }
            if bytes[0] == b'"' || bytes[0] == b'\'' {
                let quote = bytes[0] as char;
                let end = rest[1..].find(quote)?;
                return Some(rest[1..1 + end].to_string());
            } else {
                let end = rest
                    .find(|c: char| c.is_whitespace() || c == '>')
                    .unwrap_or(rest.len());
                return Some(rest[..end].to_string());
            }
        }
        search = idx + needle.len();
    }
    None
}

fn find_icon_candidates(html: &str, page_url: &str) -> Vec<String> {
    let base_url = match html.to_lowercase().find("<base") {
        Some(pos) => {
            let end = html[pos..].find('>').map(|e| pos + e).unwrap_or(html.len());
            let tag = &html[pos..end];
            attr_value(tag, "href")
                .and_then(|href| url::Url::parse(page_url).ok()?.join(href.trim()).ok())
                .map(|u| u.to_string())
                .unwrap_or_else(|| page_url.to_string())
        }
        None => page_url.to_string(),
    };
    let lower = html.to_lowercase();
    let mut apple_touch = Vec::new();
    let mut others = Vec::new();
    let mut search = 0usize;
    while let Some(pos) = lower[search..].find("<link") {
        let start = search + pos;
        let end = html[start..].find('>').map(|e| start + e + 1).unwrap_or(html.len());
        let tag = &html[start..end];
        search = end;
        let rel = attr_value(tag, "rel").unwrap_or_default().to_lowercase();
        if !rel.contains("icon") {
            continue;
        }
        let Some(href) = attr_value(tag, "href") else {
            continue;
        };
        let href = href.trim();
        if href.is_empty() {
            continue;
        }
        let Some(base) = url::Url::parse(&base_url).ok() else {
            continue;
        };
        let Ok(resolved) = base.join(href) else {
            continue;
        };
        let resolved = resolved.to_string();
        if rel.contains("apple-touch") {
            apple_touch.push(resolved);
        } else {
            others.push(resolved);
        }
    }
    let mut seen = HashSet::new();
    apple_touch
        .into_iter()
        .chain(others)
        .filter(|u| seen.insert(u.clone()))
        .collect()
}

/// 抓取网址 favicon 并转为 PNG 字节。
pub fn download_favicon(url: &str) -> Option<Vec<u8>> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    let normalized = if url.to_lowercase().starts_with("http") {
        url.to_string()
    } else {
        format!("https://{}", url.trim_start_matches('/'))
    };
    let mut parsed = url::Url::parse(&normalized).ok()?;
    parsed.set_fragment(None);
    let settings = crate::state::try_host()
        .map(|h| h.settings_snapshot())
        .unwrap_or_default();
    let agent = create_agent(&settings, Duration::from_secs(8));
    let scheme = parsed.scheme();
    let authority = parsed.host_str()?.to_string();
    let authority = if let Some(port) = parsed.port() {
        format!("{authority}:{port}")
    } else {
        authority
    };
    let root_candidates = [
        format!("{scheme}://{authority}/favicon.ico"),
        format!("http://{authority}/favicon.ico"),
        format!("{scheme}://{authority}/apple-touch-icon.png"),
    ];
    for candidate in root_candidates {
        if let Some(png) = try_download_icon(&agent, &candidate) {
            return Some(png);
        }
    }
    // 拉取页面 HTML（失败后用 http 重试）
    let mut html = http_get_bytes(&agent, parsed.as_str(), 256 * 1024)
        .map(|b| String::from_utf8_lossy(&b).to_string());
    if html.is_none() {
        let mut http_url = parsed.clone();
        if http_url.set_scheme("http").is_ok() {
            html = http_get_bytes(&agent, http_url.as_str(), 256 * 1024)
                .map(|b| String::from_utf8_lossy(&b).to_string());
        }
    }
    let html = html?;
    for candidate in find_icon_candidates(&html, parsed.as_str()) {
        if let Some(png) = try_download_icon(&agent, &candidate) {
            return Some(png);
        }
    }
    None
}

// ===== UWP 应用列表 =====

#[derive(Debug, Clone)]
pub struct InstalledApp {
    pub name: String,
    pub aumid: String,
}

static INSTALLED_APPS: OnceLock<RwLock<Option<Vec<InstalledApp>>>> = OnceLock::new();

fn apps_cache() -> &'static RwLock<Option<Vec<InstalledApp>>> {
    INSTALLED_APPS.get_or_init(|| RwLock::new(None))
}

/// 枚举已安装的 UWP（微软商店）应用（通过 Get-StartApps）。
pub fn get_installed_apps(force_refresh: bool) -> Vec<InstalledApp> {
    if !force_refresh
        && let Ok(guard) = apps_cache().read()
        && let Some(list) = guard.as_ref()
    {
        return list.clone();
    }
    let mut list = query_start_apps();
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    if let Ok(mut guard) = apps_cache().write() {
        *guard = Some(list.clone());
    }
    list
}

fn query_start_apps() -> Vec<InstalledApp> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let script = "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; Get-StartApps | ConvertTo-Json -Compress";
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let Ok(output) = output else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text.trim()) else {
        return Vec::new();
    };
    let items: Vec<serde_json::Value> = match value {
        serde_json::Value::Array(arr) => arr,
        serde_json::Value::Object(obj) => vec![serde_json::Value::Object(obj)],
        _ => Vec::new(),
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let name = item
            .get("Name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let app_id = item
            .get("AppID")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if name.is_empty() || app_id.is_empty() || !app_id.contains('!') {
            continue;
        }
        if seen.insert(app_id.to_lowercase()) {
            out.push(InstalledApp {
                name,
                aumid: app_id,
            });
        }
    }
    out
}

/// UWP 应用选择器使用的图标（独立缓存 `uwp_<aumid>.png`）。
pub fn get_uwp_app_icon_png(aumid: &str) -> Option<Vec<u8>> {
    let sanitized: String = aumid
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let path = store::icon_cache_dir().join(format!("uwp_{sanitized}.png"));
    if path.is_file() {
        return std::fs::read(path).ok();
    }
    let png = platform::icon::extract_uwp_icon_png(aumid)?;
    let _ = std::fs::create_dir_all(store::icon_cache_dir());
    let _ = std::fs::write(&path, &png);
    Some(png)
}
