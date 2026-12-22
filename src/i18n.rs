//! 多语言服务：内嵌简体中文 / English 语言包，释放到 data/language，
//! 支持用户自定义语言文件，当前语言缺失键时回退英文。

use std::{
    collections::HashMap,
    fs,
    sync::{OnceLock, RwLock},
};

const ZH_CN_JSON: &str = include_str!("../assets/languages/zh-CN.json");
const EN_US_JSON: &str = include_str!("../assets/languages/en-US.json");

pub const LANG_ZH_CN: &str = "简体中文";
pub const LANG_EN_US: &str = "English";

struct State {
    current_name: String,
    current: HashMap<String, String>,
    fallback: HashMap<String, String>,
}

static STATE: OnceLock<RwLock<State>> = OnceLock::new();

fn state() -> &'static RwLock<State> {
    STATE.get_or_init(|| {
        RwLock::new(State {
            current_name: LANG_EN_US.to_string(),
            current: parse_dict(EN_US_JSON),
            fallback: parse_dict(EN_US_JSON),
        })
    })
}

fn parse_dict(json: &str) -> HashMap<String, String> {
    serde_json::from_str(json).unwrap_or_default()
}

fn builtin_content(name: &str) -> Option<&'static str> {
    match name {
        LANG_ZH_CN => Some(ZH_CN_JSON),
        LANG_EN_US => Some(EN_US_JSON),
        _ => None,
    }
}

fn builtin_file_name(name: &str) -> Option<&'static str> {
    match name {
        LANG_ZH_CN => Some("简体中文.json"),
        LANG_EN_US => Some("English.json"),
        _ => None,
    }
}

/// 把两个内置语言包释放到 data/language（内容没变不写盘）。
pub fn ensure_builtin_released() {
    for name in [LANG_ZH_CN, LANG_EN_US] {
        if let (Some(json), Some(file)) = (builtin_content(name), builtin_file_name(name)) {
            let target = crate::store::language_dir().join(file);
            let same = fs::read_to_string(&target)
                .map(|old| old == json)
                .unwrap_or(false);
            if !same {
                let _ = fs::write(&target, json);
            }
        }
    }
}

/// 系统界面语言是否简体中文。
pub fn system_is_chinese() -> bool {
    let locale = crate::platform::system_locale_name();
    locale.eq_ignore_ascii_case("zh-CN") || locale.to_lowercase().starts_with("zh-hans")
}

/// 可用语言列表：data/language/*.json 文件名去扩展名 + 内置兜底。
pub fn available_languages() -> Vec<String> {
    let mut names = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if let Ok(entries) = fs::read_dir(crate::store::language_dir()) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json")
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                && !stem.trim().is_empty()
                && seen.insert(stem.to_string())
            {
                names.push(stem.to_string());
            }
        }
    }
    for name in [LANG_ZH_CN, LANG_EN_US] {
        if seen.insert(name.to_string()) {
            names.push(name.to_string());
        }
    }
    names
}

/// 切换语言（优先 data/language/<name>.json，否则内置包，再否则回退英文）。
pub fn set_language(name: &str) {
    let fallback = parse_dict(EN_US_JSON);
    let file = crate::store::language_dir().join(format!("{name}.json"));
    let current = fs::read_to_string(&file)
        .ok()
        .and_then(|text| serde_json::from_str::<HashMap<String, String>>(&text).ok())
        .or_else(|| builtin_content(name).map(parse_dict))
        .unwrap_or_default();
    let mut guard = state().write().unwrap();
    guard.current_name = name.to_string();
    guard.current = current;
    guard.fallback = fallback;
}

pub fn current_language() -> String {
    state().read().unwrap().current_name.clone()
}

/// 翻译：当前语言 -> 英文回退 -> 键本身。
pub fn t(key: &str) -> String {
    let guard = state().read().unwrap();
    if let Some(value) = guard.current.get(key) {
        return value.clone();
    }
    if let Some(value) = guard.fallback.get(key) {
        return value.clone();
    }
    key.to_string()
}

/// 翻译并替换 `{0}`、`{1}`… 占位符。
pub fn tf(key: &str, args: &[&str]) -> String {
    let mut text = t(key);
    for (index, arg) in args.iter().enumerate() {
        text = text.replace(&format!("{{{index}}}"), arg);
    }
    text
}

/// 常用简写。
#[macro_export]
macro_rules! tr {
    ($key:expr) => {
        crate::i18n::t($key)
    };
}
