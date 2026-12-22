//! 启动器路径类型判定与 URL / 协议输入校验（纯逻辑）。

use url::Url;

pub const URL_SCHEMES: [&str; 7] = ["http", "https", "ftp", "ftps", "mailto", "tel", "sms"];
pub const FAVICON_SCHEMES: [&str; 4] = ["http", "https", "ftp", "ftps"];

/// 提取 scheme（小写），如 `https://` -> "https"。
pub fn get_scheme(input: &str) -> String {
    let trimmed = input.trim();
    let bytes = trimmed.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_alphabetic() {
        return String::new();
    }
    let mut idx = 1usize;
    while idx < bytes.len() {
        let b = bytes[idx];
        if b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-') {
            idx += 1;
        } else {
            break;
        }
    }
    if idx < bytes.len() && bytes[idx] == b':' {
        trimmed[..idx].to_ascii_lowercase()
    } else {
        String::new()
    }
}

fn has_bare_domain_prefix(input: &str) -> bool {
    // ^(?:localhost|(?:[a-zA-Z0-9](?:[a-zA-Z0-9\-]*[a-zA-Z0-9])?\.)+[a-zA-Z]{2,})(?::\d{1,5})?(?:[/?#].*)?$
    let rest = input;
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.len() <= 5 && p.chars().all(|c| c.is_ascii_digit()) => {
            (h, Some(p))
        }
        Some(_) => return false,
        None => (host_port, None),
    };
    let _ = port;
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    for (i, label) in labels.iter().enumerate() {
        if label.is_empty() {
            return false;
        }
        if i == labels.len() - 1 {
            if label.len() < 2 || !label.chars().all(|c| c.is_ascii_alphabetic()) {
                return false;
            }
        } else {
            let chars: Vec<char> = label.chars().collect();
            if !chars[0].is_ascii_alphanumeric() || !chars[chars.len() - 1].is_ascii_alphanumeric()
            {
                return false;
            }
            if !chars
                .iter()
                .all(|c| c.is_ascii_alphanumeric() || *c == '-')
            {
                return false;
            }
        }
    }
    true
}

/// 裸域名自动补 `https://`；其他保持原样。
pub fn normalize_url_input(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if !get_scheme(trimmed).is_empty() {
        return trimmed.to_string();
    }
    if has_bare_domain_prefix(trimmed) {
        return format!("https://{trimmed}");
    }
    trimmed.to_string()
}

pub fn is_valid_url_input(input: &str) -> bool {
    let normalized = normalize_url_input(input);
    if normalized.is_empty() {
        return false;
    }
    let scheme = get_scheme(&normalized);
    if scheme.is_empty() {
        return false;
    }
    if matches!(scheme.as_str(), "mailto" | "tel" | "sms") {
        return normalized.len() > scheme.len() + 1;
    }
    if FAVICON_SCHEMES.contains(&scheme.as_str()) {
        return Url::parse(&normalized)
            .map(|u| u.host_str().map(|h| !h.is_empty()).unwrap_or(false))
            .unwrap_or(false);
    }
    false
}

pub fn is_valid_protocol_input(input: &str) -> bool {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return false;
    }
    let scheme = get_scheme(trimmed);
    if scheme.is_empty() {
        return false;
    }
    !URL_SCHEMES.contains(&scheme.as_str())
}

pub fn is_url_like(input: &str) -> bool {
    let scheme = get_scheme(input);
    URL_SCHEMES.contains(&scheme.as_str())
}

pub fn supports_favicon(input: &str) -> bool {
    let scheme = get_scheme(input);
    if !FAVICON_SCHEMES.contains(&scheme.as_str()) {
        return false;
    }
    Url::parse(input.trim())
        .map(|u| u.host_str().map(|h| !h.is_empty()).unwrap_or(false))
        .unwrap_or(false)
}

pub fn classify_url(url: &str) -> crate::models::LauncherItemType {
    if is_url_like(url) {
        crate::models::LauncherItemType::Url
    } else {
        crate::models::LauncherItemType::Protocol
    }
}

/// 项目路径是否失效（UWP/Url/Protocol 永不判失效）。
pub fn is_item_missing(item_type: crate::models::LauncherItemType, path: &str) -> bool {
    use crate::models::LauncherItemType::*;
    let path = path.trim();
    if matches!(item_type, Url | Protocol | Uwp) {
        return false;
    }
    if path.is_empty() {
        return true;
    }
    match item_type {
        Exe | Lnk | File => !std::path::Path::new(path).is_file(),
        Folder => !std::path::Path::new(path).is_dir(),
        _ => false,
    }
}

/// 从完整路径取去扩展名的文件名（用于项目默认名称）。
pub fn item_default_name(path: &str) -> String {
    let p = std::path::Path::new(path);
    p.file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_validation() {
        assert!(is_valid_url_input("https://example.com"));
        assert!(is_valid_url_input("www.example.com"));
        assert!(is_valid_url_input("mailto:a@b.com"));
        assert!(!is_valid_url_input("not a url"));
        assert!(is_valid_protocol_input("steam://rungameid/1"));
        assert!(!is_valid_protocol_input("https://example.com"));
        assert_eq!(normalize_url_input("example.com/path"), "https://example.com/path");
    }
}
