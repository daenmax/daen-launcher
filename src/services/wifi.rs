//! WiFi 已连接过的网络列表与明文密码查看（netsh）。

use std::os::windows::process::CommandExt;

#[derive(Debug, Clone, Default)]
pub struct WifiProfile {
    pub name: String,
    pub password: String,
    pub authentication: String,
    pub is_hidden: bool,
}

impl WifiProfile {
    pub fn has_password(&self) -> bool {
        !self.password.is_empty()
    }
}

const CREATE_NO_WINDOW: u32 = 0x08000000;

fn decode_output(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let (decoded, _, _) = encoding_rs::GBK.decode(bytes);
    decoded.to_string()
}

fn run_netsh(args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("netsh")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    Some(decode_output(&output.stdout))
}

fn extract_value(output: &str, labels: &[&str]) -> String {
    for raw_line in output.replace("\r\n", "\n").replace('\r', "\n").lines() {
        let line = raw_line.trim();
        let lower = line.to_lowercase();
        for label in labels {
            if lower.starts_with(&label.to_lowercase()) {
                if let Some((_, value)) = line.split_once(':') {
                    let v = value.trim();
                    if !v.is_empty() {
                        return v.to_string();
                    }
                }
            }
        }
    }
    String::new()
}

fn is_hidden_output(output: &str) -> bool {
    let lower = output.to_lowercase();
    output.contains("未广播") || lower.contains("not broadcasting")
}

fn profile_detail(name: &str) -> WifiProfile {
    let detail_args = [
        "wlan",
        "show",
        "profile",
        &format!("name=\"{name}\""),
        "key=clear",
    ];
    let Some(output) = run_netsh(&detail_args) else {
        return WifiProfile {
            name: name.to_string(),
            ..Default::default()
        };
    };
    WifiProfile {
        name: name.to_string(),
        password: extract_value(&output, &["关键内容", "Key Content"]),
        authentication: extract_value(&output, &["身份验证", "Authentication"]),
        is_hidden: is_hidden_output(&output),
    }
}

/// 获取所有已连接过的 WiFi 配置（错误返回本地化消息）。
pub fn get_all_profiles() -> Result<Vec<WifiProfile>, String> {
    let Some(output) = run_netsh(&["wlan", "show", "profiles"]) else {
        return Err(crate::i18n::t("Tools.Wifi.ErrRunFailed"));
    };
    let lower = output.to_lowercase();
    for marker in [
        "无线自动配置服务",
        "wireless autoconfig service",
        "无线服务",
        "没有无线接口",
        "there is no wireless interface",
    ] {
        if lower.contains(&marker.to_lowercase()) {
            return Err(crate::i18n::t("Tools.Wifi.ErrNoWireless"));
        }
    }
    let mut names: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw_line in output.replace("\r\n", "\n").replace('\r', "\n").lines() {
        let line = raw_line.trim();
        if !line.contains(':') {
            continue;
        }
        let low = line.to_lowercase();
        if !(line.contains("配置文件") || low.contains("user profile")) {
            continue;
        }
        if let Some((_, value)) = line.split_once(':') {
            let name = value.trim();
            if !name.is_empty() && seen.insert(name.to_lowercase()) {
                names.push(name.to_string());
            }
        }
    }
    if names.is_empty() {
        return Err(crate::i18n::t("Tools.Wifi.ErrEmpty"));
    }
    Ok(names.iter().map(|n| profile_detail(n)).collect())
}
