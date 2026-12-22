//! 文本处理工具算法（与 C# 版本行为保持一致）。

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use md5::{Digest as _, Md5};
use percent_encoding::{percent_decode, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use regex::Regex;
use sha1::Digest as _;

const URL_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

pub fn split_lines_owned(text: &str) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    normalized.split('\n').map(|s| s.to_string()).collect()
}

pub fn join_lines_crlf(lines: &[String]) -> String {
    lines.join("\r\n")
}

/// 输出规范化：统一换行为 CRLF。
pub fn normalize_output(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}

pub fn md5_format(input: &str, mode: u32) -> String {
    let mut hasher = Md5::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    let hex = crate::tools::crypto::hex_encode(&digest);
    let upper = hex.to_uppercase();
    match mode {
        0 => upper,
        1 => hex,
        2 => upper[8..24].to_string(),
        3 => hex[8..24].to_string(),
        _ => upper,
    }
}

/// URL 编码：与 .NET `Uri.EscapeDataString` 一致（空格为 %20，大写十六进制）。
pub fn url_encode(input: &str) -> String {
    utf8_percent_encode(input, URL_ENCODE_SET).to_string()
}

pub fn url_decode(input: &str) -> String {
    percent_decode(input.as_bytes()).decode_utf8_lossy().to_string()
}

pub fn base64_encode(input: &str) -> String {
    B64.encode(input.as_bytes())
}

pub fn base64_decode(input: &str) -> Result<String, String> {
    let bytes = B64
        .decode(input.trim().as_bytes())
        .map_err(|e| format!("Base64 解码失败：{e}"))?;
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

/// 多行 -> 'AA','BB','CC'
pub fn quote_to_quoted(input: &str) -> String {
    split_lines_owned(input)
        .into_iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| format!("'{line}'"))
        .collect::<Vec<_>>()
        .join(",")
}

/// 'AA','BB','CC' -> 多行
pub fn quote_to_lines(input: &str) -> String {
    let mut text = input.trim().to_string();
    if text.starts_with('\'') && text.ends_with('\'') && text.len() >= 2 {
        text = text[1..text.len() - 1].to_string();
    }
    let lines: Vec<String> = text.split("','").map(|s| s.to_string()).collect();
    join_lines_crlf(&lines)
}

pub fn line_dedup(input: &str, ignore_spaces: bool) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for line in split_lines_owned(input) {
        let key = if ignore_spaces {
            line.trim().to_string()
        } else {
            line
        };
        if seen.insert(key.clone()) {
            out.push(key);
        }
    }
    join_lines_crlf(&out)
}

/// 解析自定义转义：\n -> 换行，\t -> 制表符，\\ -> 单反斜杠，其他 `\x` 保留为 `x`。
pub fn unescape_custom(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                match next {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    '\\' => out.push('\\'),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            } else {
                out.push('\\');
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// 查找/替换模式：NewLine / Space / Delete / Custom。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplaceMode {
    NewLine,
    Space,
    Delete,
    Custom,
}

impl ReplaceMode {
    pub fn from_key(key: &str) -> Self {
        match key {
            "Tools.Replace.Newline" => Self::NewLine,
            "Tools.Replace.Space" => Self::Space,
            "Tools.Replace.Delete" => Self::Delete,
            _ => Self::Custom,
        }
    }
}

/// 字符串替换：查找为空报错；把查找文本逐字符转成正则（换行可匹配真实/字面 `\n`）。
pub fn string_replace(
    input: &str,
    find_mode: ReplaceMode,
    find_custom: &str,
    with_mode: ReplaceMode,
    with_custom: &str,
) -> Result<String, String> {
    let find = match find_mode {
        ReplaceMode::NewLine => "\n".to_string(),
        ReplaceMode::Space => " ".to_string(),
        ReplaceMode::Delete => String::new(),
        ReplaceMode::Custom => unescape_custom(find_custom),
    };
    if find.is_empty() {
        return Err("查找内容不能为空".into());
    }
    let with = match with_mode {
        ReplaceMode::NewLine => "\n".to_string(),
        ReplaceMode::Space => " ".to_string(),
        ReplaceMode::Delete => String::new(),
        ReplaceMode::Custom => unescape_custom(with_custom),
    };
    let mut pattern = String::new();
    let mut chars = find.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' {
            if find_mode == ReplaceMode::Custom {
                pattern.push_str(r"(?:\r\n|\r|\n|\\n)");
            } else {
                pattern.push_str(r"(?:\r\n|\r|\n)");
            }
        } else {
            pattern.push_str(&regex::escape(&c.to_string()));
        }
    }
    let re = Regex::new(&pattern).map_err(|e| e.to_string())?;
    Ok(re
        .replace_all(input, regex::NoExpand(&with))
        .to_string())
}

pub fn case_upper(input: &str) -> String {
    input.to_uppercase()
}
pub fn case_lower(input: &str) -> String {
    input.to_lowercase()
}

/// 前后颠倒：按 UTF-16 代码单元反转（与 C# `char[]` 反转一致）。
pub fn reverse_all(input: &str) -> String {
    let mut units: Vec<u16> = input.encode_utf16().collect();
    units.reverse();
    String::from_utf16_lossy(&units)
}

/// 行顺序反转。
pub fn reverse_per_line(input: &str) -> String {
    let mut lines = split_lines_owned(input);
    lines.reverse();
    join_lines_crlf(&lines)
}

/// 驼峰 -> 下划线。
pub fn to_snake(input: &str) -> String {
    let lines: Vec<String> = split_lines_owned(input)
        .into_iter()
        .map(|line| {
            let chars: Vec<char> = line.chars().collect();
            let mut out = String::new();
            for (i, &c) in chars.iter().enumerate() {
                if c.is_uppercase() && i > 0 {
                    let prev_lower = chars[i - 1].is_lowercase();
                    let prev_digit = chars[i - 1].is_ascii_digit();
                    let next_lower = i + 1 < chars.len() && chars[i + 1].is_lowercase();
                    if prev_lower || prev_digit || next_lower {
                        out.push('_');
                    }
                }
                for lc in c.to_lowercase() {
                    out.push(lc);
                }
            }
            out
        })
        .collect();
    lines.join("\r\n")
}

/// 下划线 -> 驼峰。
pub fn to_camel(input: &str) -> String {
    let lines: Vec<String> = split_lines_owned(input)
        .into_iter()
        .map(|line| {
            let parts: Vec<&str> = line.split('_').collect();
            let mut out = String::new();
            for (i, part) in parts.iter().enumerate() {
                if part.is_empty() {
                    continue;
                }
                let mut chars = part.chars();
                if let Some(first) = chars.next() {
                    if i == 0 {
                        for lc in first.to_lowercase() {
                            out.push(lc);
                        }
                    } else {
                        for uc in first.to_uppercase() {
                            out.push(uc);
                        }
                    }
                    out.push_str(chars.as_str());
                }
            }
            out
        })
        .collect();
    lines.join("\r\n")
}

fn compare_culture(a: &str, b: &str) -> std::cmp::Ordering {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Globalization::CompareStringEx;
        use windows::core::PCWSTR;
        let aw: Vec<u16> = a.encode_utf16().collect();
        let bw: Vec<u16> = b.encode_utf16().collect();
        let res = CompareStringEx(
            PCWSTR::null(),
            windows::Win32::Globalization::COMPARE_STRING_FLAGS(0),
            &aw,
            &bw,
            None,
            None,
            None,
        );
        match res.0 {
            1 => std::cmp::Ordering::Less,
            3 => std::cmp::Ordering::Greater,
            _ => a.to_lowercase().cmp(&b.to_lowercase()),
        }
    }
    #[cfg(not(windows))]
    {
        a.to_lowercase().cmp(&b.to_lowercase())
    }
}

fn leading_number(line: &str) -> f64 {
    let trimmed = line.trim_start();
    let mut end = 0usize;
    for (i, c) in trimmed.char_indices() {
        if c.is_ascii_digit() || c == '.' || c == '-' || c.is_numeric() {
            end = i + c.len_utf8();
        } else {
            break;
        }
    }
    let sub = &trimmed[..end];
    sub.parse::<f64>().unwrap_or(0.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    AlphaAsc,
    AlphaDesc,
    NumAsc,
    NumDesc,
    LenAsc,
    LenDesc,
    Random,
}

impl SortMode {
    pub fn from_key(key: &str) -> Self {
        match key {
            "Tools.Sort.AlphaDesc" => Self::AlphaDesc,
            "Tools.Sort.NumAsc" => Self::NumAsc,
            "Tools.Sort.NumDesc" => Self::NumDesc,
            "Tools.Sort.LenAsc" => Self::LenAsc,
            "Tools.Sort.LenDesc" => Self::LenDesc,
            "Tools.Sort.Random" => Self::Random,
            _ => Self::AlphaAsc,
        }
    }
}

pub fn sort_lines(input: &str, mode: SortMode) -> String {
    let mut lines = split_lines_owned(input);
    match mode {
        SortMode::AlphaAsc => lines.sort_by(|a, b| compare_culture(a, b)),
        SortMode::AlphaDesc => lines.sort_by(|a, b| compare_culture(b, a)),
        SortMode::NumAsc => lines.sort_by(|a, b| {
            leading_number(a)
                .partial_cmp(&leading_number(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        }),
        SortMode::NumDesc => lines.sort_by(|a, b| {
            leading_number(b)
                .partial_cmp(&leading_number(a))
                .unwrap_or(std::cmp::Ordering::Equal)
        }),
        SortMode::LenAsc => lines.sort_by_key(|s| s.encode_utf16().count()),
        SortMode::LenDesc => lines.sort_by_key(|s| std::cmp::Reverse(s.encode_utf16().count())),
        SortMode::Random => {
            use rand::seq::SliceRandom;
            let mut rng = rand::thread_rng();
            lines.shuffle(&mut rng);
        }
    }
    join_lines_crlf(&lines)
}

pub fn trim_lines(input: &str) -> String {
    let lines: Vec<String> = split_lines_owned(input)
        .into_iter()
        .map(|l| l.trim().to_string())
        .collect();
    join_lines_crlf(&lines)
}

pub fn remove_blank_lines(input: &str) -> String {
    let lines: Vec<String> = split_lines_owned(input)
        .into_iter()
        .filter(|l| !l.trim().is_empty())
        .collect();
    join_lines_crlf(&lines)
}

/// 计算十六进制字符串的原始字节（供其他模块复用）。
pub fn _unused_sha1(data: &[u8]) -> String {
    let mut hasher = sha1::Sha1::new();
    hasher.update(data);
    crate::tools::crypto::hex_encode(&hasher.finalize())
}
