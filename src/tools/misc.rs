//! 其他常用工具算法：行求和、curl、文件名提取、密码、UUID、时间戳、二维码。

use base64::Engine as _;
use chrono::{DateTime, Local, NaiveDateTime, TimeZone};
use rand::RngCore;
use std::path::{Path, PathBuf};

use crate::i18n::t;

// ===== 行求和 =====

#[derive(Debug, Clone)]
pub struct LineSumResult {
    pub sum_text: String,
    pub parsed: usize,
    pub skipped: usize,
}

pub fn line_sum(input: &str) -> LineSumResult {
    let strip_chars: &[char] = &['¥', '￥', '$', ',', '，', ' ', '元', '分', '角', '\t'];
    let mut total = rust_decimal::Decimal::ZERO;
    let mut parsed = 0usize;
    let mut skipped = 0usize;
    for line in crate::tools::text::split_lines_owned(input) {
        if line.trim().is_empty() {
            continue;
        }
        let trimmed = line.trim_matches(strip_chars);
        let cleaned = trimmed.replace(',', "").replace('，', "");
        match cleaned.parse::<rust_decimal::Decimal>() {
            Ok(value) => {
                total += value;
                parsed += 1;
            }
            Err(_) => skipped += 1,
        }
    }
    LineSumResult {
        sum_text: total.to_string(),
        parsed,
        skipped,
    }
}

// ===== curl 生成 =====

#[derive(Debug, Clone)]
pub struct CurlParams {
    pub url: String,
    pub method: String,
    pub headers: String,
    pub body: String,
    pub use_proxy: bool,
    pub proxy_socks5: bool,
    pub proxy_host: String,
    pub proxy_port: String,
    pub proxy_user: String,
    pub proxy_password: String,
}

pub fn generate_curl(p: &CurlParams) -> String {
    let mut cmd = "curl -v".to_string();
    if p.use_proxy {
        let scheme = if p.proxy_socks5 { "socks5" } else { "http" };
        let host = p.proxy_host.trim();
        let port = p.proxy_port.trim();
        if !host.is_empty() {
            cmd.push_str(" -x ");
            cmd.push_str(scheme);
            cmd.push_str("://");
            cmd.push_str(host);
            if !port.is_empty() {
                cmd.push(':');
                cmd.push_str(port);
            }
        }
        let user = p.proxy_user.trim();
        if !user.is_empty() {
            cmd.push_str(" -U \"");
            cmd.push_str(user);
            cmd.push(':');
            cmd.push_str(&p.proxy_password); // 不 trim
            cmd.push('"');
        }
    }
    cmd.push_str(" -X ");
    cmd.push_str(&p.method);
    cmd.push_str(" \"");
    cmd.push_str(p.url.trim());
    cmd.push('"');
    for header in crate::tools::text::split_lines_owned(&p.headers) {
        let h = header.trim();
        if !h.is_empty() {
            cmd.push_str(" -H \"");
            cmd.push_str(h);
            cmd.push('"');
        }
    }
    let body = p.body.trim();
    if !body.is_empty() {
        cmd.push_str(" -d '");
        cmd.push_str(&body.replace('\'', "'\\''"));
        cmd.push('\'');
    }
    cmd
}

// ===== 批量提取文件名 =====

pub fn remove_extension(text: &str) -> String {
    let sep = text.rfind(|c| c == '\\' || c == '/');
    let name_start = sep.map(|i| i + 1).unwrap_or(0);
    if let Some(dot) = text.rfind('.')
        && dot >= name_start
    {
        return text[..dot].to_string();
    }
    text.to_string()
}

fn file_name_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}

fn is_hidden_or_system(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
        if let Ok(meta) = std::fs::metadata(path) {
            let attrs = meta.file_attributes();
            return attrs & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0;
        }
        false
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

fn enumerate_files(dir: &Path, recurse: bool, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if is_hidden_or_system(&path) {
            continue;
        }
        if path.is_file() {
            out.push(path.to_string_lossy().to_string());
        } else if recurse && path.is_dir() {
            enumerate_files(&path, recurse, out);
        }
    }
}

pub fn collect_file_names(
    paths: &[String],
    keep_path: bool,
    keep_extension: bool,
    recurse: bool,
) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for p in paths {
        let path = Path::new(p);
        if path.is_file() {
            files.push(p.clone());
        } else if path.is_dir() {
            enumerate_files(path, recurse, &mut files);
        }
    }
    files
        .into_iter()
        .map(|full| {
            let mut text = if keep_path {
                full
            } else {
                file_name_of(&full)
            };
            if !keep_extension {
                text = remove_extension(&text);
            }
            text
        })
        .collect()
}

// ===== 密码生成 =====

pub const PASSWORD_DIGITS: &str = "0123456789";
pub const PASSWORD_LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
pub const PASSWORD_UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
pub const PASSWORD_SYMBOLS: &str = "~!@#$%^&*()-+_=,.";

pub fn generate_passwords(
    digits: bool,
    lower: bool,
    upper: bool,
    symbols: bool,
    length: usize,
    count: usize,
) -> Result<Vec<String>, String> {
    let mut pool = String::new();
    if digits {
        pool.push_str(PASSWORD_DIGITS);
    }
    if lower {
        pool.push_str(PASSWORD_LOWER);
    }
    if upper {
        pool.push_str(PASSWORD_UPPER);
    }
    if symbols {
        pool.push_str(PASSWORD_SYMBOLS);
    }
    if pool.is_empty() {
        return Err("Tools.Pw.ErrNoCharset".into());
    }
    let chars: Vec<char> = pool.chars().collect();
    let length = length.max(4);
    let count = count.max(1);
    let mut rng = rand::rngs::OsRng;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let mut s = String::with_capacity(length);
        for _ in 0..length {
            let n = chars.len() as u64;
            let zone = u64::MAX - (u64::MAX % n);
            let mut r = rng.next_u64();
            while r >= zone {
                r = rng.next_u64();
            }
            s.push(chars[(r % n) as usize]);
        }
        out.push(s);
    }
    Ok(out)
}

// ===== UUID 生成 =====

pub fn generate_uuids(count: usize, keep_hyphen: bool, upper: bool) -> Vec<String> {
    let count = count.max(1);
    (0..count)
        .map(|_| {
            let mut s = uuid::Uuid::new_v4().to_string();
            if !keep_hyphen {
                s = s.replace('-', "");
            }
            if upper {
                s = s.to_uppercase();
            }
            s
        })
        .collect()
}

// ===== 时间戳 =====

pub const TIME_FORMATS: [&str; 6] = [
    "yyyy-MM-dd HH:mm:ss",
    "yyyy/MM/dd HH:mm:ss",
    "yyyy年MM月dd日 HH:mm:ss",
    "yyyyMMddHHmmss",
    "yyyy-MM-dd",
    "HH:mm:ss",
];

pub fn time_format_strftime(key: &str) -> String {
    key.replace("yyyy", "%Y")
        .replace("MM", "%m")
        .replace("dd", "%d")
        .replace("HH", "%H")
        .replace("mm", "%M")
        .replace("ss", "%S")
}

pub fn format_local_time(time: DateTime<Local>, key: &str) -> String {
    let pattern = time_format_strftime(key);
    time.format(&pattern).to_string()
}

/// 时间戳(秒/毫秒自动判断) -> 本地时间字符串。
pub fn timestamp_to_time(input: &str, format_key: &str) -> Result<String, String> {
    let raw = input.trim();
    let ts: i64 = raw
        .parse()
        .map_err(|_| t("Tools.Ts.ErrNumber"))?;
    let ms = if ts.to_string().len() <= 10 {
        ts * 1000
    } else {
        ts
    };
    let utc = DateTime::from_timestamp_millis(ms).ok_or_else(|| t("Tools.Ts.ErrRange"))?;
    let local = utc.with_timezone(&Local);
    Ok(format_local_time(local, format_key))
}

/// 时间字符串 -> 时间戳（秒或毫秒）。
pub fn time_to_timestamp(input: &str, milliseconds: bool) -> Result<String, String> {
    let raw = input.trim();
    let patterns = [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y/%m/%d %H:%M:%S%.f",
        "%Y/%m/%d %H:%M:%S",
        "%Y/%m/%d %H:%M",
        "%Y年%m月%d日 %H:%M:%S",
        "%Y年%m月%d日 %H:%M",
        "%Y年%m月%d日",
        "%Y%m%d%H%M%S",
        "%Y-%m-%d",
        "%Y/%m/%d",
    ];
    let local = if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
        dt.with_timezone(&Local)
    } else {
        let mut found: Option<DateTime<Local>> = None;
        for pattern in patterns {
            if let Ok(naive) = NaiveDateTime::parse_from_str(raw, pattern) {
                if let Some(dt) = Local.from_local_datetime(&naive).earliest() {
                    found = Some(dt);
                    break;
                }
            }
        }
        if found.is_none() && (raw.contains(':') && !raw.contains('-') && !raw.contains('/')) {
            let today = Local::now().date_naive();
            for time_fmt in ["%H:%M:%S", "%H:%M"] {
                if let Ok(time) = chrono::NaiveTime::parse_from_str(raw, time_fmt) {
                    if let Some(dt) = Local.from_local_datetime(&today.and_time(time)).earliest() {
                        found = Some(dt);
                        break;
                    }
                }
            }
        }
        found.ok_or_else(|| t("Tools.Ts.ErrParse"))?
    };
    if milliseconds {
        Ok(local.timestamp_millis().to_string())
    } else {
        Ok(local.timestamp().to_string())
    }
}

// ===== 二维码 =====

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QrErrorLevel {
    L,
    M,
    Q,
    H,
}

impl QrErrorLevel {
    pub fn from_key(key: &str) -> Self {
        match key {
            "Tools.Qr.Ecc.L" => Self::L,
            "Tools.Qr.Ecc.Q" => Self::Q,
            "Tools.Qr.Ecc.H" => Self::H,
            _ => Self::M,
        }
    }
    fn to_qrcode(self) -> qrcode::EcLevel {
        match self {
            Self::L => qrcode::EcLevel::L,
            Self::M => qrcode::EcLevel::M,
            Self::Q => qrcode::EcLevel::Q,
            Self::H => qrcode::EcLevel::H,
        }
    }
}

/// 生成二维码 PNG 字节。返回 Err 表示内容为空或过长。
pub fn qr_png_bytes(
    content: &str,
    size_pixels: u32,
    level: QrErrorLevel,
) -> Result<Vec<u8>, String> {
    if content.is_empty() {
        return Err("Tools.Qr.ErrEmpty".into());
    }
    let size = if size_pixels == 0 { 320 } else { size_pixels };
    let code = qrcode::QrCode::with_error_correction_level(content.as_bytes(), level.to_qrcode())
        .map_err(|_| "Tools.Qr.ErrTooLong".to_string())?;
    let colors = code.to_colors();
    let width = code.width() as u32;
    // QRCoder 的 ModuleMatrix.Count 已包含 4 模块静区；原实现又加 8 计算模块像素。
    let matrix_count = width + 8;
    let total_modules = matrix_count + 8;
    let ppm = (size / total_modules).max(4);
    let side = matrix_count * ppm;
    let mut img = image::RgbImage::from_pixel(side, side, image::Rgb([255, 255, 255]));
    for y in 0..width {
        for x in 0..width {
            if colors[(y * width + x) as usize] == qrcode::Color::Dark {
                let px = (x + 4) * ppm;
                let py = (y + 4) * ppm;
                for dy in 0..ppm {
                    for dx in 0..ppm {
                        if px + dx < side && py + dy < side {
                            img.put_pixel(px + dx, py + dy, image::Rgb([0, 0, 0]));
                        }
                    }
                }
            }
        }
    }
    let mut buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut buf, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(buf.into_inner())
}

fn wifi_escape(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        if matches!(c, '\\' | ';' | ',' | ':' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub fn normalize_wifi_auth(auth: &str) -> String {
    let a = auth.trim().to_uppercase();
    if a.is_empty() {
        return "WPA".into();
    }
    if a.contains("WEP") {
        return "WEP".into();
    }
    if a.contains("WPA") {
        return "WPA".into();
    }
    if a.contains("开放") || a.contains("OPEN") || a.contains("NONE") {
        return "nopass".into();
    }
    "WPA".into()
}

pub fn wifi_qr_payload(ssid: &str, password: &str, auth: &str, hidden: bool) -> String {
    format!(
        "WIFI:T:{};S:{};P:{};H:{};;",
        wifi_escape(&normalize_wifi_auth(auth)),
        wifi_escape(ssid),
        wifi_escape(password),
        if hidden { "true" } else { "false" }
    )
}

#[allow(dead_code)]
fn _unused_pathbuf(path: &str) -> PathBuf {
    PathBuf::from(path)
}
