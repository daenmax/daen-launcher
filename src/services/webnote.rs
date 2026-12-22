//! webnote.cc 便签云同步客户端。

use crate::models::{AppSettings, NoteData, NoteItem, TodoColors, TodoData};
use crate::services::proxy::{UA_BROWSER, create_agent};
use serde_json::{Value, json};
use std::time::Duration;

pub const API_BASE: &str = "https://api-webnote.txttool.cn/netcut/note/";
pub const SITE_URL: &str = "https://webnote.cc/";
pub const DEFAULT_NOTE_CONTENT: &str = r#"[{"title":"新便签","content":""}]"#;
pub const TODO_ENTRY_TITLE: &str = "DaenLauncher-Todo";

#[derive(Debug, Clone)]
pub struct WebNoteError {
    pub key: String,
    pub raw: String,
}

impl WebNoteError {
    pub fn message(&self) -> String {
        let base = crate::i18n::t(&self.key);
        if self.raw.trim().is_empty() {
            base
        } else {
            format!("{base}\n{}", self.raw)
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct WebNoteInfo {
    pub note_id: String,
    pub note_token: String,
    pub note_content: String,
}

#[derive(Clone)]
pub struct WebNoteClient {
    pub name: String,
    pub pwd: String,
    pub note_id: String,
    pub note_token: String,
    pub available: bool,
}

impl Default for WebNoteClient {
    fn default() -> Self {
        Self::new()
    }
}

impl WebNoteClient {
    pub fn new() -> Self {
        Self {
            name: String::new(),
            pwd: String::new(),
            note_id: String::new(),
            note_token: String::new(),
            available: false,
        }
    }

    pub fn configure(&mut self, name: &str, pwd: &str) {
        if self.name != name || self.pwd != pwd {
            self.name = name.to_string();
            self.pwd = pwd.to_string();
            self.note_id.clear();
            self.note_token.clear();
            self.available = false;
        }
    }

    fn common_headers(&self, req: ureq::Request) -> ureq::Request {
        let referer = format!(
            "{}/{}@{}",
            SITE_URL.trim_end_matches('/'),
            crate::tools::text::url_encode(&self.name),
            crate::tools::text::url_encode(&self.pwd)
        );
        req.set("Origin", "https://webnote.cc")
            .set("Referer", &referer)
            .set(
                "Accept",
                "application/json, text/javascript, */*; q=0.01",
            )
            .set("Accept-Language", "zh-CN,zh;q=0.9")
    }

    fn parse_response(text: &str) -> Result<(i64, Value), WebNoteError> {
        let value: Value = serde_json::from_str(text).map_err(|e| WebNoteError {
            key: "WebNote.NetworkError".into(),
            raw: e.to_string(),
        })?;
        let status = value.get("status").and_then(|v| v.as_i64()).unwrap_or(-1);
        Ok((status, value))
    }

    fn error_for(status: i64, value: &Value) -> WebNoteError {
        let raw = value
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let key = match status {
            2 => "WebNote.NameNotExist",
            3 | 4 => "WebNote.PwdError",
            _ => "WebNote.NetworkError",
        };
        WebNoteError {
            key: key.into(),
            raw,
        }
    }

    /// 拉取便签信息。
    pub fn fetch_info(&self, settings: &AppSettings) -> Result<WebNoteInfo, WebNoteError> {
        let agent = create_agent(settings, Duration::from_secs(15));
        let boundary = format!("----DaenLauncherBoundary{}", uuid::Uuid::new_v4().simple());
        let body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"note_name\"\r\n\r\n{name}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"note_pwd\"\r\n\r\n{pwd}\r\n--{boundary}--\r\n",
            name = self.name,
            pwd = self.pwd
        );
        let url = format!("{API_BASE}info/");
        let request = agent
            .post(&url)
            .set("Content-Type", &format!("multipart/form-data; boundary={boundary}"));
        let request = self.common_headers(request);
        let response = request.send_string(&body).map_err(|e| WebNoteError {
            key: "WebNote.NetworkError".into(),
            raw: e.to_string(),
        })?;
        let text = response.into_string().map_err(|e| WebNoteError {
            key: "WebNote.NetworkError".into(),
            raw: e.to_string(),
        })?;
        let (status, value) = Self::parse_response(&text)?;
        if status != 1 {
            return Err(Self::error_for(status, &value));
        }
        let data = value.get("data").cloned().unwrap_or(Value::Null);
        Ok(WebNoteInfo {
            note_id: data
                .get("note_id")
                .map(|v| v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string()))
                .unwrap_or_default(),
            note_token: data
                .get("note_token")
                .map(|v| v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string()))
                .unwrap_or_default(),
            note_content: data
                .get("note_content")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        })
    }

    /// 保存便签内容；返回新的 note_token。
    pub fn save_note(
        &self,
        settings: &AppSettings,
        note_id: &str,
        token: &str,
        content: &str,
    ) -> Result<String, WebNoteError> {
        let agent = create_agent(settings, Duration::from_secs(15));
        let enc = crate::tools::text::url_encode;
        let body = format!(
            "note_name={}&note_id={}&note_content={}&note_token={}&expire_time={}&note_pwd={}",
            enc(&self.name),
            enc(note_id),
            enc(content),
            enc(token),
            "94608000",
            enc(&self.pwd)
        );
        let url = format!("{API_BASE}save/");
        let request = agent
            .post(&url)
            .set("Content-Type", "application/x-www-form-urlencoded");
        let request = self.common_headers(request);
        let response = request.send_string(&body).map_err(|e| WebNoteError {
            key: "WebNote.NetworkError".into(),
            raw: e.to_string(),
        })?;
        let text = response.into_string().map_err(|e| WebNoteError {
            key: "WebNote.NetworkError".into(),
            raw: e.to_string(),
        })?;
        let (status, value) = Self::parse_response(&text)?;
        if status != 1 {
            return Err(Self::error_for(status, &value));
        }
        let data = value.get("data").cloned().unwrap_or(Value::Null);
        Ok(data
            .get("note_token")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string())
    }

    /// 拉取；便签不存在时创建默认便签后重试；网络失败重试一次。
    pub fn fetch_or_create(
        &self,
        settings: &AppSettings,
    ) -> Result<WebNoteInfo, WebNoteError> {
        let first = self.fetch_info(settings);
        let mut info = match first {
            Ok(info) => Ok(info),
            Err(e) if e.key == "WebNote.NameNotExist" => {
                match self.save_note(settings, "", "", DEFAULT_NOTE_CONTENT) {
                    Ok(_) => self.fetch_info(settings),
                    Err(create_err) => Err(create_err),
                }
            }
            Err(e) if e.key == "WebNote.NetworkError" => {
                std::thread::sleep(Duration::from_millis(1500));
                self.fetch_info(settings)
            }
            Err(e) => Err(e),
        }?;
        if info.note_id.is_empty() || info.note_token.is_empty() {
            return Err(WebNoteError {
                key: "WebNote.NotVerified".into(),
                raw: String::new(),
            });
        }
        // 草稿：保持可变绑定以便未来扩展
        info.note_content = info.note_content.clone();
        Ok(info)
    }

    /// 带重试的保存：只有网络错误才重试并刷新 token。
    pub fn save_with_retry(
        &mut self,
        settings: &AppSettings,
        content: &str,
    ) -> Result<(), WebNoteError> {
        if self.note_id.is_empty() || self.note_token.is_empty() {
            return Err(WebNoteError {
                key: "WebNote.NotVerified".into(),
                raw: String::new(),
            });
        }
        // 每次推送前先刷新 token（单次使用）
        match self.fetch_or_create(settings) {
            Ok(info) => {
                self.note_id = info.note_id;
                self.note_token = info.note_token;
            }
            Err(e) => {
                self.available = false;
                return Err(e);
            }
        }
        match self.save_note(settings, &self.note_id, &self.note_token, content) {
            Ok(token) => {
                if !token.is_empty() {
                    self.note_token = token;
                }
                Ok(())
            }
            Err(first) => {
                if first.key != "WebNote.NetworkError" {
                    return Err(first);
                }
                std::thread::sleep(Duration::from_millis(1500));
                match self.fetch_or_create(settings) {
                    Ok(info) => {
                        self.note_id = info.note_id;
                        self.note_token = info.note_token;
                        match self.save_note(settings, &self.note_id, &self.note_token, content) {
                            Ok(token) => {
                                if !token.is_empty() {
                                    self.note_token = token;
                                }
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    }
                    Err(e) => Err(e),
                }
            }
        }
    }
}

fn parse_note_content_array(content: &str) -> Result<Vec<Value>, ()> {
    let value: Value = serde_json::from_str(content).map_err(|_| ())?;
    value.as_array().cloned().ok_or(())
}

// ===== 待办云序列化 =====

pub fn todo_from_cloud(content: &str) -> Option<TodoData> {
    let entries = parse_note_content_array(content).ok()?;
    for entry in entries {
        let title = entry.get("title").and_then(|v| v.as_str()).unwrap_or("");
        if title != TODO_ENTRY_TITLE {
            continue;
        }
        let content = entry.get("content").and_then(|v| v.as_str()).unwrap_or("");
        let Some((_, payload)) = content.split_once('\n') else {
            continue;
        };
        let payload = payload.trim();
        if let Ok(mut data) = serde_json::from_str::<TodoData>(payload) {
            data.ensure_version();
            for item in &mut data.items {
                item.color = TodoColors::normalize(&item.color);
            }
            return Some(data);
        }
    }
    None
}

pub fn todo_to_cloud(data: &TodoData) -> String {
    let payload = serde_json::to_string(data).unwrap_or_else(|_| "{}".into());
    let entry = json!({
        "title": TODO_ENTRY_TITLE,
        "content": format!("{TODO_ENTRY_TITLE}\n{payload}")
    });
    serde_json::to_string(&vec![entry]).unwrap_or_else(|_| DEFAULT_NOTE_CONTENT.into())
}

// ===== 随手记云序列化 =====

pub fn notes_from_cloud(content: &str) -> (NoteData, Vec<Value>) {
    let mut data = NoteData::new();
    let mut foreign = Vec::new();
    let Ok(entries) = parse_note_content_array(content) else {
        return (data, foreign);
    };
    for entry in entries {
        let title = entry
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let body = entry
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if title.is_empty() || body.is_empty() {
            continue;
        }
        let is_app = title.starts_with(NoteItem::CLOUD_ENTRY_PREFIX);
        let suffix = title
            .strip_prefix(NoteItem::CLOUD_ENTRY_PREFIX)
            .unwrap_or("");
        if !is_app || suffix.len() != 32 {
            foreign.push(entry);
            continue;
        }
        let Some((_, payload)) = body.split_once('\n') else {
            foreign.push(entry);
            continue;
        };
        match serde_json::from_str::<NoteItem>(payload.trim()) {
            Ok(mut item) => {
                item.id = suffix.to_string();
                item.color = TodoColors::normalize(&item.color);
                data.notes.push(item);
            }
            Err(_) => foreign.push(entry),
        }
    }
    data.ensure_version();
    (data, foreign)
}

pub fn notes_to_cloud(data: &NoteData, foreign: &[Value]) -> String {
    let mut entries: Vec<Value> = Vec::new();
    for note in &data.notes {
        let title = note.cloud_entry_title();
        let payload = serde_json::to_string(note).unwrap_or_else(|_| "{}".into());
        entries.push(json!({
            "title": title,
            "content": format!("{title}\n{payload}")
        }));
    }
    entries.extend(foreign.iter().cloned());
    if entries.is_empty() {
        return DEFAULT_NOTE_CONTENT.to_string();
    }
    serde_json::to_string(&entries).unwrap_or_else(|_| DEFAULT_NOTE_CONTENT.into())
}
