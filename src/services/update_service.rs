//! 应用更新：检查 GitHub Releases（支持 gh-proxy 渠道）、下载、批处理替换重启。

use crate::models::{AppSettings, UpdateChannel};
use crate::services::proxy::create_agent;
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

pub const REPO: &str = "daenmax/daen-launcher";
pub const EXE_NAME: &str = "DaenLauncher.exe";
pub const PROXY_PREFIX: &str = "https://gh-proxy.org/";
pub const API_URL: &str = "https://api.github.com/repos/daenmax/daen-launcher/releases";
pub const ATOM_URL: &str = "https://github.com/daenmax/daen-launcher/releases.atom";
pub const RELEASES_PAGE_URL: &str = "https://github.com/daenmax/daen-launcher/releases";
pub const MIN_EXE_BYTES: usize = 102_400;

pub fn current_version() -> (u32, u32, u32, u32) {
    parse_version(env!("CARGO_PKG_VERSION"))
}

pub fn parse_version(input: &str) -> (u32, u32, u32, u32) {
    // 与 C# 版正则 `(\d+)(?:\.(\d+))?...` 一致：从字符串中第一个数字开始，
    // 依次读取最多 4 段以 '.' 分隔的数字（因此 "v2.0.0" 也可正常解析）。
    let mut nums = [0u32; 4];
    let chars: Vec<char> = input.chars().collect();
    let Some(mut i) = chars.iter().position(|c| c.is_ascii_digit()) else {
        return (nums[0], nums[1], nums[2], nums[3]);
    };
    let mut count = 0usize;
    while i < chars.len() && count < 4 {
        let start = i;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        nums[count] = chars[start..i]
            .iter()
            .collect::<String>()
            .parse()
            .unwrap_or(0);
        count += 1;
        if i + 1 < chars.len() && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
            i += 1;
        } else {
            break;
        }
    }
    (nums[0], nums[1], nums[2], nums[3])
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version_text: String,
    pub version: (u32, u32, u32, u32),
    pub body: String,
    #[serde(skip)]
    pub notes: String,
    pub download_url: String,
}

fn fallback_download_url(tag: &str) -> String {
    format!("https://github.com/{REPO}/releases/download/{tag}/{EXE_NAME}")
}

fn with_proxy_prefix(url: &str, add_proxy: bool) -> String {
    if add_proxy && !url.starts_with(PROXY_PREFIX) {
        format!("{PROXY_PREFIX}{url}")
    } else {
        url.to_string()
    }
}

fn version_text(tag: &str) -> String {
    tag.trim().trim_start_matches(['v', 'V']).to_string()
}

fn add_release(list: &mut Vec<ReleaseInfo>, tag: &str, body: &str, add_proxy: bool) {
    let tag = tag.trim();
    if tag.is_empty() {
        return;
    }
    if list.iter().any(|r| r.tag == tag) {
        return;
    }
    let v = parse_version(tag);
    if v == (0, 0, 0, 0) {
        return;
    }
    list.push(ReleaseInfo {
        tag: tag.to_string(),
        version_text: version_text(tag),
        version: v,
        body: body.to_string(),
        notes: String::new(),
        download_url: with_proxy_prefix(&fallback_download_url(tag), add_proxy),
    });
}

fn fetch_api(agent: &ureq::Agent, url: &str, add_proxy: bool) -> Vec<ReleaseInfo> {
    let mut list = Vec::new();
    let Ok(resp) = agent.get(url).call() else {
        return list;
    };
    let Ok(value) = resp.into_json::<serde_json::Value>() else {
        return list;
    };
    let Some(arr) = value.as_array() else {
        return list;
    };
    for item in arr {
        let tag = item.get("tag_name").and_then(|v| v.as_str()).unwrap_or("");
        let body = item.get("body").and_then(|v| v.as_str()).unwrap_or("");
        let version = parse_version(tag);
        if version == (0, 0, 0, 0) {
            continue;
        }
        let asset_url = item
            .get("assets")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|a| a.get("browser_download_url"))
            .and_then(|v| v.as_str());
        let download = asset_url
            .map(|u| with_proxy_prefix(u, add_proxy))
            .unwrap_or_else(|| with_proxy_prefix(&fallback_download_url(tag), add_proxy));
        list.push(ReleaseInfo {
            tag: tag.to_string(),
            version_text: version_text(tag),
            version,
            body: body.to_string(),
            notes: String::new(),
            download_url: download,
        });
    }
    list
}

fn unescape_xml(input: &str) -> String {
    input
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn fetch_atom(agent: &ureq::Agent, add_proxy: bool) -> Vec<ReleaseInfo> {
    let mut list = Vec::new();
    let Ok(resp) = agent.get(ATOM_URL).call() else {
        return list;
    };
    let Ok(text) = resp.into_string() else {
        return list;
    };
    let mut rest = text.as_str();
    while let Some(entry_pos) = rest.find("<entry>") {
        let after = &rest[entry_pos + 7..];
        let Some(end_pos) = after.find("</entry>") else {
            break;
        };
        let entry = &after[..end_pos];
        rest = &after[end_pos + 8..];
        let tag = extract_between(entry, "<title>", "</title>").unwrap_or_default();
        let content_tag_start = entry.find("<content");
        let body = content_tag_start
            .and_then(|pos| {
                let tail = &entry[pos..];
                let gt = tail.find('>')?;
                let content = &tail[gt + 1..];
                let end = content.find("</content>")?;
                Some(unescape_xml(&content[..end]))
            })
            .unwrap_or_default();
        add_release(&mut list, &unescape_xml(&tag), &body, add_proxy);
    }
    list
}

fn extract_between(text: &str, start: &str, end: &str) -> Option<String> {
    let s = text.find(start)? + start.len();
    let e = text[s..].find(end)? + s;
    Some(text[s..e].to_string())
}

fn fetch_releases_page(agent: &ureq::Agent, add_proxy: bool) -> Vec<ReleaseInfo> {
    let mut list = Vec::new();
    let Ok(resp) = agent.get(RELEASES_PAGE_URL).call() else {
        return list;
    };
    let Ok(html) = resp.into_string() else {
        return list;
    };
    let re = regex::Regex::new(r#"/releases/tag/([^"'<>\s/]+)"#).unwrap();
    for caps in re.captures_iter(&html) {
        if let Some(tag) = caps.get(1) {
            add_release(&mut list, &unequals_tag(tag.as_str()), "", add_proxy);
        }
        if list.len() >= 10 {
            break;
        }
    }
    list
}

fn unequals_tag(tag: &str) -> String {
    tag.to_string()
}

/// 简单把 HTML/Markdown 更新说明转为纯文本。
pub fn to_plain_text(input: &str) -> String {
    let mut text = input.replace("\r\n", "\n").replace('\r', "\n");
    text = regex::Regex::new(r"(?is)<img[^>]*>")
        .unwrap()
        .replace_all(&text, "")
        .to_string();
    text = regex::Regex::new(r"(?is)```[a-zA-Z0-9_-]*")
        .unwrap()
        .replace_all(&text, "")
        .to_string();
    text = text.replace("<ol>", "").replace("</ol>", "");
    // 列表项
    let re_li = regex::Regex::new(r"(?i)<li[^>]*>").unwrap();
    text = re_li.replace_all(&text, "• ").to_string();
    text = text.replace("</li>", "\n");
    text = regex::Regex::new(r"(?i)<br\s*/?>")
        .unwrap()
        .replace_all(&text, "\n")
        .to_string();
    text = regex::Regex::new(r"(?i)</(p|div|h[1-6]|tr)>")
        .unwrap()
        .replace_all(&text, "\n")
        .to_string();
    // Markdown 图片 / 链接
    text = regex::Regex::new(r"!\[([^\]]*)\]\([^)]*\)")
        .unwrap()
        .replace_all(&text, "")
        .to_string();
    text = regex::Regex::new(r"\[([^\]]+)\]\([^)]*\)")
        .unwrap()
        .replace_all(&text, "$1")
        .to_string();
    // 去掉剩余 HTML 标签
    text = regex::Regex::new(r"<[^>]+>").unwrap().replace_all(&text, "").to_string();
    text = unescape_xml(&text);
    // Markdown 标记
    let mut lines: Vec<String> = Vec::new();
    for raw in text.lines() {
        let mut line = raw.trim().to_string();
        if line.starts_with('#') {
            line = line.trim_start_matches('#').trim().to_string();
        }
        if line.starts_with('>') {
            line = line.trim_start_matches('>').trim().to_string();
        }
        if line.chars().all(|c| c == '-' || c == '*' || c == '_' || c == ' ' || c == '=') {
            lines.push(String::new());
            continue;
        }
        line = line
            .replace("**", "")
            .replace("__", "")
            .replace("~~", "")
            .replace('`', "");
        lines.push(line.trim().to_string());
    }
    // 折叠连续空行
    let mut out: Vec<String> = Vec::new();
    for line in lines {
        if line.is_empty() && out.last().map(|l| l.is_empty()).unwrap_or(false) {
            continue;
        }
        out.push(line);
    }
    out.join("\n").trim().to_string()
}

fn finalize(mut list: Vec<ReleaseInfo>, add_proxy: bool) -> Vec<ReleaseInfo> {
    for r in &mut list {
        if add_proxy {
            r.download_url = with_proxy_prefix(&r.download_url, true);
        }
        r.notes = to_plain_text(&r.body);
    }
    list.sort_by(|a, b| b.version.cmp(&a.version));
    list.truncate(10);
    list
}

/// 检查更新；失败返回本地化错误文本。
pub fn check_for_updates(settings: &AppSettings) -> Result<Vec<ReleaseInfo>, String> {
    let agent = create_agent(settings, Duration::from_secs(20));
    let add_proxy_channel = settings.update_channel == UpdateChannel::GitHubProxy;
    let list = match settings.update_channel {
        UpdateChannel::GitHubProxy => {
            let proxied_api = format!("{PROXY_PREFIX}{API_URL}");
            let mut list = fetch_api(&agent, &proxied_api, true);
            if list.is_empty() {
                list = fetch_api(&agent, API_URL, true);
            }
            if list.is_empty() {
                list = fetch_atom(&agent, true);
            }
            list
        }
        UpdateChannel::GitHubRaw => {
            let mut list = fetch_atom(&agent, false);
            if list.is_empty() {
                list = fetch_releases_page(&agent, false);
            }
            if list.is_empty() {
                list = fetch_api(&agent, API_URL, false);
            }
            list
        }
    };
    let mut list = finalize(list, add_proxy_channel);
    if list.is_empty() {
        return Err(crate::i18n::t("About.Update.NetworkError"));
    }
    list.shrink_to_fit();
    Ok(list)
}

pub fn latest_newer(list: &[ReleaseInfo]) -> Option<ReleaseInfo> {
    let current = current_version();
    list.iter()
        .find(|r| r.version > current)
        .cloned()
}

pub fn build_release_notes(list: &[ReleaseInfo]) -> String {
    let current = current_version();
    let newer: Vec<&ReleaseInfo> = list.iter().filter(|r| r.version > current).collect();
    let chosen: Vec<&ReleaseInfo> = if newer.is_empty() {
        list.iter().collect()
    } else {
        newer
    };
    let mut parts = Vec::new();
    for r in chosen {
        let tag = if r.tag.starts_with('v') || r.tag.starts_with('V') {
            r.tag.clone()
        } else {
            format!("v{}", r.tag)
        };
        let body = if r.notes.trim().is_empty() {
            crate::i18n::t("About.Update.NoNotes")
        } else {
            r.notes.clone()
        };
        parts.push(format!("{tag}\n{body}"));
    }
    parts.join("\n\n").trim().to_string()
}

pub fn temp_download_path() -> PathBuf {
    let temp = std::env::var_os("TEMP")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    temp.join("DaenLauncher").join("update").join("DaenLauncher.exe.new")
}

/// 下载更新文件到临时目录；progress 回调收到 (已下载字节, 总字节或 -1)。
pub fn download_update(
    settings: &AppSettings,
    release: &ReleaseInfo,
    mut progress: impl FnMut(u64, i64),
) -> Result<PathBuf, String> {
    let agent = create_agent(settings, Duration::from_secs(30 * 60));
    let resp = agent
        .get(&release.download_url)
        .call()
        .map_err(|e| e.to_string())?;
    if !(200..300).contains(&resp.status()) {
        return Err(format!("HTTP {}", resp.status()));
    }
    let total: i64 = resp
        .header("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(-1);
    let path = temp_download_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    let mut reader = resp.into_reader();
    let mut buf = [0u8; 81920];
    let mut downloaded: u64 = 0;
    let mut last_progress: f64 = -1.0;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        downloaded += n as u64;
        if total > 0 {
            let ratio = downloaded as f64 / total as f64;
            if last_progress < 0.0 || ratio - last_progress >= 0.01 || downloaded as u64 >= total as u64 {
                last_progress = ratio;
                progress(downloaded, total);
            }
        } else {
            progress(downloaded, total);
        }
    }
    if total > 0 {
        progress(downloaded, total);
    }
    drop(file);
    // 校验下载文件
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if meta.len() < MIN_EXE_BYTES as u64 {
        return Err("下载的更新文件不完整".into());
    }
    let mut head = [0u8; 2];
    if let Ok(mut f) = std::fs::File::open(&path) {
        let _ = f.read_exact(&mut head);
    }
    if &head != b"MZ" {
        return Err("下载的文件不是有效的 exe".into());
    }
    Ok(path)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct PendingUpdateMarker {
    pub kind: String,
    pub from_version: String,
    pub to_version: String,
}

impl Default for PendingUpdateMarker {
    fn default() -> Self {
        Self {
            kind: "Manual".into(),
            from_version: String::new(),
            to_version: String::new(),
        }
    }
}

pub fn pending_marker_path() -> PathBuf {
    crate::store::update_dir().join("pending.json")
}

/// 生成更新批处理并启动，调用方随后退出应用。
pub fn apply_and_restart(
    downloaded: &Path,
    kind: &str,
    to_version: &str,
) -> Result<(), String> {
    let exe = crate::platform::current_exe_path();
    apply_and_restart_to(downloaded, &exe, kind, to_version)
}

/// 指定目标 exe 的更新替换（便于测试隔离）。
pub fn apply_and_restart_to(
    downloaded: &Path,
    exe: &Path,
    kind: &str,
    to_version: &str,
) -> Result<(), String> {
    apply_and_restart_with_pid(
        downloaded,
        exe,
        kind,
        to_version,
        std::process::id(),
    )
}

/// 指定等待进程 PID 的更新替换入口（便于自动化测试使用不存在的 PID，避免等待测试进程退出）。
pub fn apply_and_restart_with_pid(
    downloaded: &Path,
    exe: &Path,
    kind: &str,
    to_version: &str,
    pid: u32,
) -> Result<(), String> {
    if !downloaded.is_file() {
        return Err("更新文件不存在".into());
    }
    let exe = exe.to_path_buf();
    let exe_dir = exe.parent().unwrap_or_else(|| Path::new("."));
    // 目录可写检查
    let probe = exe_dir.join(".daen_update_write_test");
    std::fs::write(&probe, b"ok").map_err(|_| crate::i18n::t("About.Update.DirNotWritable"))?;
    let _ = std::fs::remove_file(&probe);

    let marker = PendingUpdateMarker {
        kind: kind.to_string(),
        from_version: env!("CARGO_PKG_VERSION").to_string(),
        to_version: to_version.to_string(),
    };
    crate::store::save_json(&pending_marker_path(), &marker);

    let script = downloaded
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("apply-update.cmd");
    let exe_str = exe.to_string_lossy().to_string();
    let downloaded_str = downloaded.to_string_lossy().to_string();
    let script_content = format!(
        "@echo off\r\nchcp 65001 >nul\r\n:wait\r\ntasklist /nh /fi \"PID eq {pid}\" | \"%SystemRoot%\\System32\\find.exe\" \"{pid}\" >nul\r\nif not errorlevel 1 (\r\n  ping -n 2 127.0.0.1 >nul\r\n  goto wait\r\n)\r\ncopy /y \"{downloaded_str}\" \"{exe_str}\" >nul\r\ndel \"{downloaded_str}\" >nul\r\nstart \"\" \"{exe_str}\"\r\ndel \"%~f0\"\r\n"
    );
    std::fs::write(&script, script_content).map_err(|e| e.to_string())?;
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    std::process::Command::new("cmd.exe")
        .args(["/c", &script.to_string_lossy()])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// 启动时读取更新结果标记并提示（延迟 2.5 秒）。
pub fn show_pending_result_if_any() {
    let path = pending_marker_path();
    if !path.is_file() {
        return;
    }
    let marker: PendingUpdateMarker = crate::store::load_json(&path);
    let _ = std::fs::remove_file(&path);
    if !marker.to_version.trim().is_empty()
        && parse_version(&marker.to_version) != current_version()
    {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(2500));
        let auto = marker.kind.eq_ignore_ascii_case("Auto");
        let title = crate::i18n::t("Update.Tray.DoneTitle");
        let message = crate::i18n::t(if auto {
            "Update.Tray.AutoDoneMessage"
        } else {
            "Update.Tray.DoneMessage"
        });
        crate::platform::tray::notify(&title, &message);
    });
}

/// 启动时静默检查更新（3 秒后）。
pub fn run_startup_check() {
    let Some(host) = crate::state::try_host() else {
        return;
    };
    if !host.settings_snapshot().auto_check_update {
        return;
    }
    let host = host.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        let settings = host.settings_snapshot();
        let Ok(list) = check_for_updates(&settings) else {
            return;
        };
        let Some(latest) = latest_newer(&list) else {
            return;
        };
        if settings.auto_download_update {
            host.set_update_downloading(true, -1.0, &latest.version_text);
            let result = download_update(&settings, &latest, |done, total| {
                if total > 0 {
                    host.set_update_downloading(
                        true,
                        done as f64 / total as f64,
                        &latest.version_text,
                    );
                }
            });
            host.set_update_downloading(false, -1.0, "");
            if let Ok(path) = result {
                let _ = apply_and_restart(&path, "Auto", &latest.version_text);
                host.emit(crate::state::HostEvent::QuitRequested);
            }
        } else {
            let title = crate::i18n::t("Update.Tray.FoundTitle");
            let message = crate::i18n::tf(
                "Update.Tray.FoundMessage",
                &[env!("CARGO_PKG_VERSION"), &latest.version_text],
            );
            crate::platform::tray::notify(&title, &message);
        }
    });
}
