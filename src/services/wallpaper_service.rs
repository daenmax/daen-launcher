//! 必应每日壁纸：元数据获取、下载缓存、设置桌面壁纸、保存本地、每日自动更换。

use crate::models::{AppSettings, WallpaperConstants as C, WallpaperInfo, WallpaperRecord};
use crate::services::proxy::create_agent;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use windows::Win32::{
    System::Registry::HKEY_CURRENT_USER,
    UI::WindowsAndMessaging::{
        SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
        SystemParametersInfoW,
    },
};

static APPLY_LOCK: Mutex<()> = Mutex::new(());

fn settings_snapshot() -> AppSettings {
    crate::state::try_host()
        .map(|h| h.settings_snapshot())
        .unwrap_or_default()
}

fn host_url(host: &str) -> &'static str {
    match host {
        C::HOST_CHINA => C::URL_CHINA,
        C::HOST_GLOBAL => C::URL_GLOBAL,
        _ => C::URL_GENERAL,
    }
}

fn host_base_for_url(url: &str) -> &'static str {
    if url.contains("cn.bing.com") {
        C::URL_CHINA
    } else if url.contains("global.bing.com") {
        C::URL_GLOBAL
    } else {
        C::URL_GENERAL
    }
}

fn size_suffix(size: &str) -> &'static str {
    if size == C::SIZE_4K {
        C::SUFFIX_4K
    } else {
        C::SUFFIX_1080P
    }
}

pub fn load_record() -> WallpaperRecord {
    crate::store::load_json(&crate::store::wallpaper_dir().join(C::RECORD_FILE_NAME))
}

pub fn save_record(record: &WallpaperRecord) {
    crate::store::save_json(
        &crate::store::wallpaper_dir().join(C::RECORD_FILE_NAME),
        record,
    );
}

/// 获取壁纸元数据（官方 / biturl）。
pub fn fetch_info(settings: &AppSettings) -> Result<WallpaperInfo, String> {
    let agent = create_agent(settings, Duration::from_secs(20));
    let size = settings.wallpaper_size.as_str();
    let size_text = if size == C::SIZE_4K {
        C::SIZE_4K
    } else {
        C::SIZE_1080P
    }
    .to_string();
    if settings.wallpaper_source == C::SOURCE_BITURL {
        let resolution = if size_text == C::SIZE_4K {
            C::BITURL_RESOLUTION_4K
        } else {
            C::BITURL_RESOLUTION_1080P
        };
        let api = C::BITURL_API_URL_FORMAT.replace("{0}", resolution);
        let value: serde_json::Value = agent
            .get(&api)
            .call()
            .map_err(|e| e.to_string())?
            .into_json()
            .map_err(|e| e.to_string())?;
        let url = value.get("url").and_then(|v| v.as_str()).unwrap_or("");
        let copyright = value
            .get("copyright")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let end_date = value
            .get("end_date")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let start_date = value
            .get("start_date")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let Some(pos) = url.find(C::IMAGE_PATH_MARK) else {
            return Err("biturl 返回的图片地址格式不正确".into());
        };
        let path = &url[pos..];
        let trimmed = match path.rfind('_') {
            Some(idx) => &path[..idx],
            None => path,
        };
        let host = host_base_for_url(url);
        let image_url = format!("{host}{trimmed}{}", size_suffix(&size_text));
        return Ok(WallpaperInfo {
            start_date,
            end_date,
            copyright,
            image_url,
            size_text,
        });
    }
    // 官方接口
    let value: serde_json::Value = agent
        .get(C::OFFICIAL_API_URL)
        .call()
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;
    let image = value
        .get("images")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| "官方接口未返回壁纸数据".to_string())?;
    let urlbase = image
        .get("urlbase")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "官方接口缺少 urlbase".to_string())?;
    let copyright = image
        .get("copyright")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let end_date = image
        .get("enddate")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let start_date = image
        .get("startdate")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let host = host_url(&settings.wallpaper_download_host);
    let image_url = format!("{host}{urlbase}{}", size_suffix(&size_text));
    Ok(WallpaperInfo {
        start_date,
        end_date,
        copyright,
        image_url,
        size_text,
    })
}

pub fn cache_file_for(end_date: &str, size_text: &str) -> PathBuf {
    crate::store::wallpaper_cache_dir().join(format!("{end_date}_{size_text}.jpg"))
}

pub fn record_cache_file(record: &WallpaperRecord) -> Option<PathBuf> {
    if record.end_date.is_empty() {
        return None;
    }
    let size = if record.size_text.is_empty() {
        C::SIZE_1080P
    } else {
        record.size_text.as_str()
    };
    let path = cache_file_for(&record.end_date, size);
    path.is_file().then_some(path)
}

/// 下载壁纸到缓存目录（存在则复用）。
pub fn download_image(settings: &AppSettings, info: &WallpaperInfo) -> Result<PathBuf, String> {
    let dir = crate::store::wallpaper_cache_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = cache_file_for(&info.end_date, &info.size_text);
    if path.is_file() && std::fs::metadata(&path).map(|m| m.len() > 0).unwrap_or(false) {
        return Ok(path);
    }
    let agent = create_agent(settings, Duration::from_secs(20));
    let mut bytes = Vec::new();
    use std::io::Read;
    let resp = agent
        .get(&info.image_url)
        .call()
        .map_err(|e| e.to_string())?;
    if !(200..300).contains(&resp.status()) {
        return Err(format!("HTTP {}", resp.status()));
    }
    resp.into_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.is_empty() {
        return Err("壁纸文件为空".into());
    }
    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    cleanup_stale_cache(&[path.clone()]);
    Ok(path)
}

pub fn resolve_save_dir(settings: &AppSettings) -> PathBuf {
    let custom = settings.wallpaper_save_dir.trim();
    if custom.is_empty() {
        crate::store::wallpaper_image_dir()
    } else {
        PathBuf::from(custom)
    }
}

fn write_wallpaper_registry(style: &str) {
    let (wallpaper_style, tile) = match style {
        C::STYLE_FIT => (C::REGISTRY_STYLE_FIT, C::TILE_OFF),
        C::STYLE_FILL => (C::REGISTRY_STYLE_FILL, C::TILE_OFF),
        C::STYLE_TILE => (C::REGISTRY_STYLE_CENTER_OR_TILE, C::TILE_ON),
        C::STYLE_CENTER => (C::REGISTRY_STYLE_CENTER_OR_TILE, C::TILE_OFF),
        C::STYLE_SPAN => (C::REGISTRY_STYLE_SPAN, C::TILE_OFF),
        _ => (C::REGISTRY_STYLE_STRETCH, C::TILE_OFF),
    };
    let subkey = r"Control Panel\Desktop";
    let _ = crate::platform::reg_set_string(HKEY_CURRENT_USER, subkey, "WallpaperStyle", wallpaper_style);
    let _ = crate::platform::reg_set_string(HKEY_CURRENT_USER, subkey, "TileWallpaper", tile);
}

fn set_desktop_wallpaper(path: &Path) -> Result<(), String> {
    let wide: Vec<u16> = path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_ptr() as *mut std::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(SPIF_UPDATEINIFILE.0 | SPIF_SENDCHANGE.0),
        )
        .map_err(|e| format!("设置桌面壁纸失败：{e}"))
    }
}

pub fn cleanup_stale_cache(keep: &[PathBuf]) {
    let keep_names: std::collections::HashSet<String> = keep
        .iter()
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        .collect();
    if let Ok(entries) = std::fs::read_dir(crate::store::wallpaper_cache_dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !keep_names.contains(&name) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

/// 执行一次完整的“获取 -> 下载 -> 设置壁纸 -> 记录 -> 可选保存 -> 通知”。
pub fn apply_wallpaper(settings: &AppSettings) -> Result<WallpaperInfo, String> {
    let _guard = APPLY_LOCK.lock().unwrap();
    let result = (|| -> Result<WallpaperInfo, String> {
        let info = fetch_info(settings)?;
        let cache = download_image(settings, &info)?;
        write_wallpaper_registry(&settings.wallpaper_style);
        set_desktop_wallpaper(&cache)?;
        let now = chrono::Local::now();
        let record = WallpaperRecord {
            last_change_date: now.format("%Y%m%d").to_string(),
            end_date: info.end_date.clone(),
            copyright: info.copyright.clone(),
            image_url: info.image_url.clone(),
            size_text: info.size_text.clone(),
            applied_at: now.format("%Y-%m-%d %H:%M:%S").to_string(),
        };
        save_record(&record);
        if settings.wallpaper_save_local {
            let dir = resolve_save_dir(settings);
            if std::fs::create_dir_all(&dir).is_ok() {
                let target = dir.join(info.file_name());
                if target != cache {
                    let _ = std::fs::copy(&cache, &target);
                }
            }
        }
        // 与 C# 版一致：弹出系统 Toast（hero 大图 + 标题 + 日期 + 描述），再清理旧缓存
        let title = crate::i18n::t("Notification.WallpaperChanged");
        let date_text = format_date_display(&info.end_date);
        crate::platform::toast::show_wallpaper_changed(
            &title,
            &date_text,
            &info.copyright,
            &cache,
        );
        cleanup_stale_cache(&[cache]);
        Ok(info)
    })();
    if let Err(e) = &result {
        crate::platform::append_crash_log(&format!("Wallpaper[Apply] {e}"));
    }
    result
}

/// 把 yyyyMMdd 转为本地化日期显示（如 2026年10月06日）。
pub fn format_date_display(end_date: &str) -> String {
    if let Ok(date) = chrono::NaiveDate::parse_from_str(end_date, "%Y%m%d") {
        let format_key = crate::i18n::t("Wallpaper.DateFormat");
        if format_key.contains("yyyy") || format_key.contains("MM") {
            // 使用与语言包一致的格式（中文为 yyyy年MM月dd日）
            let pattern = format_key
                .replace("yyyy", "%Y")
                .replace("MM", "%m")
                .replace("dd", "%d");
            return date.format(&pattern).to_string();
        }
        // 英文等语言回退标准日期
        return date.format("%Y-%m-%d").to_string();
    }
    end_date.to_string()
}

/// 启动时每日自动更换（后台线程，最多 3 次重试，间隔 20 秒）。
pub fn auto_change_if_needed() {
    let settings = settings_snapshot();
    if !settings.wallpaper_auto_change_daily {
        return;
    }
    std::thread::spawn(move || {
        let today = chrono::Local::now().format("%Y%m%d").to_string();
        let record = load_record();
        if record.last_change_date == today {
            return;
        }
        for attempt in 1..=3 {
            match apply_wallpaper(&settings) {
                Ok(_) => return,
                Err(e) => {
                    if attempt < 3 {
                        std::thread::sleep(Duration::from_millis(20_000));
                    } else {
                        crate::platform::append_crash_log(&format!(
                            "Wallpaper[AutoChange] 放弃自动更换：{e}"
                        ));
                    }
                }
            }
        }
    });
}
