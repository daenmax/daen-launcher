//! 格式化工具：JSON / XML / SQL。

use serde_json::Value;

// ===== JSON =====

/// 去除 JSON 中的 `//` 与 `/* */` 注释（字符串内部保持原样）。
pub fn strip_json_comments(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if c == '\\' {
                if i + 1 < chars.len() {
                    out.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
            } else if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            out.push('\n');
            if i < chars.len() && chars[i] == '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            if i + 1 < chars.len() {
                i += 2;
            } else {
                i = chars.len();
            }
            continue;
        }
        out.push(c);
        // 保留原始换行，但避免 CRLF 影响：保持原样即可
        i += 1;
    }
    out
}

pub fn json_parse_clean(input: &str) -> Result<Value, String> {
    let clean = strip_json_comments(input);
    serde_json::from_str::<Value>(&clean).map_err(|e| e.to_string())
}

/// 返回 (结果文本, 是否空内容提示)。
pub fn json_format(input: &str, pretty: bool) -> Result<String, String> {
    let value = json_parse_clean(input)?;
    if value.is_null() {
        return Err("EMPTY".into());
    }
    if pretty {
        serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
    } else {
        serde_json::to_string(&value).map_err(|e| e.to_string())
    }
}

pub fn json_escape(input: &str) -> String {
    input.replace('\\', "\\\\").replace('"', "\\\"")
}

/// 反斜杠反转义：`\n` `\r` `\t` 转义，其余 `\x` 丢弃反斜杠只留 x。
pub fn json_unescape(input: &str) -> String {
    let mut out = String::new();
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                match next {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    other => out.push(other),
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

// ===== XML =====

#[derive(Debug, Clone)]
enum XmlToken {
    Decl(String),
    Doctype(String),
    Comment(String),
    CData(String),
    Pi(String),
    Open { raw: String, name: String, self_closing: bool },
    Close { name: String },
    Text(String),
}

fn xml_tokenize(input: &str) -> Result<Vec<XmlToken>, String> {
    let chars: Vec<char> = input.trim().chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    let n = chars.len();
    let starts_with = |i: usize, s: &str| -> bool {
        let sc: Vec<char> = s.chars().collect();
        i + sc.len() <= n && chars[i..i + sc.len()] == sc[..]
    };
    while i < n {
        if chars[i] == '<' {
            if starts_with(i, "<?xml") {
                let start = i;
                while i < n && !starts_with(i, "?>") {
                    i += 1;
                }
                if i < n {
                    i += 2;
                }
                tokens.push(XmlToken::Decl(chars[start..i].iter().collect::<String>()));
                continue;
            }
            if starts_with(i, "<?") {
                let start = i;
                while i < n && !starts_with(i, "?>") {
                    i += 1;
                }
                if i < n {
                    i += 2;
                }
                tokens.push(XmlToken::Pi(chars[start..i].iter().collect()));
                continue;
            }
            if starts_with(i, "<!--") {
                let start = i;
                i += 4;
                while i < n && !starts_with(i, "-->") {
                    i += 1;
                }
                if i < n {
                    i += 3;
                }
                tokens.push(XmlToken::Comment(chars[start..i].iter().collect()));
                continue;
            }
            if starts_with(i, "<![CDATA[") {
                let start = i;
                i += 9;
                while i < n && !starts_with(i, "]]>") {
                    i += 1;
                }
                if i < n {
                    i += 3;
                }
                tokens.push(XmlToken::CData(chars[start..i].iter().collect()));
                continue;
            }
            if starts_with(i, "<!DOCTYPE") || starts_with(i, "<!doctype") {
                let start = i;
                let mut bracket = 0i32;
                while i < n {
                    let c = chars[i];
                    if c == '[' {
                        bracket += 1;
                    } else if c == ']' {
                        bracket -= 1;
                    } else if c == '>' && bracket <= 0 {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                tokens.push(XmlToken::Doctype(chars[start..i].iter().collect()));
                continue;
            }
            if starts_with(i, "</") {
                let start = i;
                while i < n && chars[i] != '>' {
                    i += 1;
                }
                let name: String = chars[start + 2..i]
                    .iter()
                    .collect::<String>()
                    .trim()
                    .to_string();
                if i < n {
                    i += 1;
                }
                tokens.push(XmlToken::Close { name });
                continue;
            }
            // 开始标签或自闭合标签
            let start = i;
            let mut quote: Option<char> = None;
            while i < n {
                let c = chars[i];
                if let Some(q) = quote {
                    if c == q {
                        quote = None;
                    }
                } else if c == '"' || c == '\'' {
                    quote = Some(c);
                } else if c == '>' {
                    break;
                }
                i += 1;
            }
            if i >= n {
                return Err("XML 标签未闭合".into());
            }
            let end = i + 1; // 包含 '>'
            let raw: String = chars[start..end].iter().collect();
            let inner: String = chars[start + 1..i].iter().collect();
            let self_closing = inner.trim_end().ends_with('/');
            let name_part = inner
                .trim_start()
                .split(|c: char| c.is_whitespace() || c == '/')
                .next()
                .unwrap_or("")
                .to_string();
            if name_part.is_empty() {
                return Err("XML 标签名为空".into());
            }
            tokens.push(XmlToken::Open {
                raw,
                name: name_part,
                self_closing,
            });
            i = end;
            continue;
        }
        let start = i;
        while i < n && chars[i] != '<' {
            i += 1;
        }
        tokens.push(XmlToken::Text(chars[start..i].iter().collect()));
    }
    Ok(tokens)
}

fn xml_validate(tokens: &[XmlToken]) -> Result<(), String> {
    let mut stack: Vec<String> = Vec::new();
    for token in tokens {
        match token {
            XmlToken::Open {
                name,
                self_closing,
                ..
            } => {
                if !*self_closing {
                    stack.push(name.clone());
                }
            }
            XmlToken::Close { name } => {
                let Some(top) = stack.pop() else {
                    return Err(format!("XML 存在多余的结束标签 </{name}>"));
                };
                if top != *name {
                    return Err(format!("XML 标签不匹配：<{top}> 与 </{name}>"));
                }
            }
            _ => {}
        }
    }
    if !stack.is_empty() {
        return Err(format!("XML 标签未闭合：<{}>", stack.last().unwrap()));
    }
    Ok(())
}

fn xml_declaration(tokens: &[XmlToken]) -> Option<String> {
    for t in tokens {
        match t {
            XmlToken::Decl(s) => return Some(s.clone()),
            XmlToken::Text(s) if s.trim().is_empty() => continue,
            _ => return None,
        }
    }
    None
}

fn xml_body(tokens: &[XmlToken], pretty: bool) -> String {
    // 过滤掉声明与标签间纯空白文本（不处理混合内容中的有意义空白）。
    let mut out = String::new();
    let mut depth = 0usize;
    let mut i = 0usize;
    let indent = |d: usize| "  ".repeat(d);
    let trim_tokens = tokens
        .iter()
        .filter(|t| !matches!(t, XmlToken::Decl(_)))
        .cloned()
        .collect::<Vec<_>>();
    while i < trim_tokens.len() {
        match &trim_tokens[i] {
            XmlToken::Text(s) => {
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    if pretty && !out.ends_with('>') && !out.ends_with('\n') {
                        out.push_str(&xml_escape_text(trimmed));
                    } else {
                        out.push_str(&xml_escape_text(trimmed));
                    }
                }
                i += 1;
            }
            XmlToken::Open {
                raw,
                name,
                self_closing,
            } => {
                if *self_closing {
                    if pretty {
                        out.push_str(&indent(depth));
                        out.push_str(raw);
                        out.push('\n');
                    } else {
                        out.push_str(raw);
                    }
                    i += 1;
                    continue;
                }
                // 检查是否只有一个文本子节点后立即闭合
                let inline = if i + 2 < trim_tokens.len() {
                    match (&trim_tokens[i + 1], &trim_tokens[i + 2]) {
                        (XmlToken::Text(t), XmlToken::Close { name: close })
                            if !t.trim().is_empty() && close == name =>
                        {
                            Some(xml_escape_text(t.trim()))
                        }
                        (XmlToken::CData(c), XmlToken::Close { name: close }) if close == name => {
                            Some(c.clone())
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                if let Some(content) = inline {
                    if pretty {
                        out.push_str(&indent(depth));
                    }
                    out.push_str(raw);
                    out.push_str(&content);
                    out.push_str(&format!("</{name}>"));
                    if pretty {
                        out.push('\n');
                    }
                    i += 3;
                    continue;
                }
                if pretty {
                    out.push_str(&indent(depth));
                }
                out.push_str(raw);
                if pretty {
                    out.push('\n');
                }
                depth += 1;
                i += 1;
            }
            XmlToken::Close { name } => {
                depth = depth.saturating_sub(1);
                if pretty {
                    out.push_str(&indent(depth));
                }
                out.push_str(&format!("</{name}>"));
                if pretty {
                    out.push('\n');
                }
                i += 1;
            }
            XmlToken::Comment(s) | XmlToken::CData(s) | XmlToken::Pi(s) | XmlToken::Doctype(s) => {
                if pretty {
                    out.push_str(&indent(depth));
                }
                out.push_str(s);
                if pretty {
                    out.push('\n');
                }
                i += 1;
            }
            XmlToken::Decl(_) => {
                i += 1;
            }
        }
    }
    if pretty {
        out.trim_end_matches('\n').to_string()
    } else {
        out
    }
}

fn xml_escape_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn xml_format(input: &str) -> Result<String, String> {
    let tokens = xml_tokenize(input)?;
    xml_validate(&tokens)?;
    let decl = xml_declaration(&tokens);
    let body = xml_body(&tokens, true);
    match decl {
        Some(d) => Ok(format!("{d}\n{body}")),
        None => Ok(body),
    }
}

pub fn xml_compress(input: &str, keep_decl: bool) -> Result<String, String> {
    let tokens = xml_tokenize(input)?;
    xml_validate(&tokens)?;
    let decl = xml_declaration(&tokens);
    let body = xml_body(&tokens, false);
    if keep_decl {
        if let Some(d) = decl {
            return Ok(format!("{d}\n{body}"));
        }
    }
    Ok(body)
}

pub fn xml_escape_entities(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn xml_unescape_entities(input: &str) -> String {
    input
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

// ===== SQL =====

const MAJOR_KEYWORDS: &[&str] = &[
    "SELECT",
    "FROM",
    "WHERE",
    "GROUP BY",
    "ORDER BY",
    "HAVING",
    "LIMIT",
    "OFFSET",
    "UNION ALL",
    "UNION",
    "INTERSECT",
    "EXCEPT",
    "LEFT OUTER JOIN",
    "RIGHT OUTER JOIN",
    "FULL OUTER JOIN",
    "LEFT JOIN",
    "RIGHT JOIN",
    "FULL JOIN",
    "INNER JOIN",
    "OUTER JOIN",
    "CROSS JOIN",
    "JOIN",
    "INSERT INTO",
    "REPLACE INTO",
    "VALUES",
    "UPDATE",
    "SET",
    "DELETE FROM",
];

const INDENT_KEYWORDS: &[&str] = &["AND", "OR", "ON"];

fn sql_tokenize(input: &str) -> Vec<String> {
    let chars: Vec<char> = input.chars().collect();
    let n = chars.len();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    while i < n {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '-' && i + 1 < n && chars[i + 1] == '-' {
            let start = i;
            i += 2;
            while i < n && chars[i] != '\n' {
                i += 1;
            }
            let raw: String = chars[start..i].iter().collect();
            tokens.push(raw.trim_end().to_string());
            continue;
        }
        if c == '/' && i + 1 < n && chars[i + 1] == '*' {
            let start = i;
            i += 2;
            while i + 1 < n && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            if i + 1 < n {
                i += 2;
            } else {
                i = n;
            }
            tokens.push(chars[start..i].iter().collect());
            continue;
        }
        if c == '\'' || c == '"' || c == '`' {
            let quote = c;
            let start = i;
            i += 1;
            while i < n {
                if chars[i] == quote {
                    if quote != '`' && i + 1 < n && chars[i + 1] == quote {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            tokens.push(chars[start..i].iter().collect());
            continue;
        }
        let is_word_start = |c: char| c.is_alphanumeric() || matches!(c, '_' | '@' | '#' | '$');
        if is_word_start(c) {
            let start = i;
            i += 1;
            while i < n && is_word_start(chars[i]) {
                i += 1;
            }
            // schema.table.col 或 t.*
            loop {
                if i + 1 < n && chars[i] == '.' {
                    let next = chars[i + 1];
                    if is_word_start(next) || next == '*' {
                        i += 1;
                        while i < n && (is_word_start(chars[i]) || chars[i] == '*') {
                            i += 1;
                        }
                        continue;
                    }
                }
                break;
            }
            tokens.push(chars[start..i].iter().collect());
            continue;
        }
        // 连续符号合并
        let is_symbol_char = |idx: usize| -> bool {
            if idx >= n {
                return false;
            }
            let ch = chars[idx];
            if ch.is_whitespace() || ch.is_alphanumeric() {
                return false;
            }
            if matches!(ch, '\'' | '"' | '`' | '_' | '@' | '#' | '$') {
                return false;
            }
            if ch == '-' && idx + 1 < n && chars[idx + 1] == '-' {
                return false;
            }
            true
        };
        if is_symbol_char(i) {
            let start = i;
            i += 1;
            while is_symbol_char(i) {
                i += 1;
            }
            tokens.push(chars[start..i].iter().collect());
            continue;
        }
        // 单字符兜底
        tokens.push(c.to_string());
        i += 1;
    }
    tokens
}

fn match_sql_keyword(tokens: &[String], pos: usize, keyword: &str) -> Option<usize> {
    let parts: Vec<&str> = keyword.split(' ').collect();
    if pos + parts.len() > tokens.len() {
        return None;
    }
    for (offset, part) in parts.iter().enumerate() {
        if !tokens[pos + offset].eq_ignore_ascii_case(part) {
            return None;
        }
    }
    Some(parts.len())
}

pub fn sql_format(input: &str) -> String {
    let tokens = sql_tokenize(input);
    let mut out = String::new();
    let mut i = 0usize;
    while i < tokens.len() {
        let token = &tokens[i];
        // 优先匹配多词关键字：按列表顺序，最长优先由列表保证
        let mut matched: Option<(usize, String)> = None;
        for keyword in MAJOR_KEYWORDS {
            if let Some(len) = match_sql_keyword(&tokens, i, keyword) {
                matched = Some((len, keyword.to_string()));
                break;
            }
        }
        if let Some((len, keyword)) = matched {
            if !out.is_empty() {
                out.push_str("\r\n");
            }
            out.push_str(&keyword);
            out.push(' ');
            i += len;
            continue;
        }
        if INDENT_KEYWORDS.iter().any(|k| token.eq_ignore_ascii_case(k)) {
            if !out.is_empty() {
                out.push_str("\r\n  ");
            }
            out.push_str(&token.to_uppercase());
            out.push(' ');
            i += 1;
            continue;
        }
        if token.starts_with("--") || token.starts_with("/*") {
            if !out.is_empty() {
                out.push_str("\r\n");
            }
            out.push_str(token.trim_end());
            out.push_str("\r\n");
            i += 1;
            continue;
        }
        // 普通 token 拼接
        if out.is_empty() {
            out.push_str(token);
        } else if matches!(token.as_str(), ")" | "," | ";" | ".") {
            if out.ends_with(' ') {
                out.pop();
            }
            out.push_str(token);
            out.push(' ');
        } else if out.ends_with('(')
            || out.ends_with('.')
            || out.ends_with('`')
            || out.ends_with('\'')
        {
            out.push_str(token);
        } else {
            out.push_str(token);
            out.push(' ');
        }
        i += 1;
    }
    out.trim_end().to_string()
}

pub fn sql_compress(input: &str) -> String {
    let tokens = sql_tokenize(input);
    tokens.join(" ").trim_end().to_string()
}
