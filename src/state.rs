//! 应用共享状态与事件总线（Host），以及所有本地数据服务方法。

use crate::{
    i18n,
    models::*,
    platform,
    services::{icon_service, wallpaper_service, webnote},
    store,
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuxWindow {
    Todo,
    Note,
    Clipboard,
    Tools,
    Wallpaper,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPage {
    General,
    Appearance,
    Data,
    Launcher,
    Todo,
    Note,
    Clipboard,
    Tools,
    Wallpaper,
    About,
}

#[derive(Debug, Clone)]
pub enum HostEvent {
    ToggleMain,
    ShowMain,
    HideMain,
    ToggleAux(AuxWindow),
    ShowAux(AuxWindow),
    HideAux(AuxWindow),
    ShowSettings(Option<SettingsPage>),
    QuitRequested,
    SettingsChanged,
    LanguageChanged,
    LauncherChanged,
    LauncherCategoriesChanged,
    IconCacheUpdated,
    TodoChanged,
    NoteChanged,
    ClipboardChanged,
    WallpaperChanged,
    CryptoConfigChanged,
    UpdateStateChanged,
    TodoSyncError(String),
    NoteSyncError(String),
    UwpAppsLoaded(Vec<crate::services::icon_service::InstalledApp>),
    UpdateDownloaded(String),
    TraysNotification { title: String, message: String },
}

#[derive(Clone, Default)]
pub struct TodoStateData {
    pub local: TodoData,
    pub cloud: Option<TodoData>,
    pub client: webnote::WebNoteClient,
    pub cloud_available: bool,
    pub sync_error: Option<String>,
}

impl std::fmt::Debug for TodoStateData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TodoStateData").finish()
    }
}

#[derive(Clone, Default)]
pub struct NoteStateData {
    pub local: NoteData,
    pub cloud: Option<NoteData>,
    pub foreign: Vec<serde_json::Value>,
    pub client: webnote::WebNoteClient,
    pub cloud_available: bool,
    pub sync_error: Option<String>,
    /// 是否有尚未保存的修改（关闭/隐藏时用于决定是否落盘或推送云端）
    pub dirty: bool,
}

pub struct UpdateView {
    pub checking: bool,
    pub downloading: bool,
    pub progress: f64, // -1 未知
    pub downloading_version: String,
    pub releases: Vec<crate::services::update_service::ReleaseInfo>,
    pub latest: Option<crate::services::update_service::ReleaseInfo>,
    pub error: Option<String>,
}

impl Clone for UpdateView {
    fn clone(&self) -> Self {
        Self {
            checking: self.checking,
            downloading: self.downloading,
            progress: self.progress,
            downloading_version: self.downloading_version.clone(),
            releases: self.releases.clone(),
            latest: self.latest.clone(),
            error: self.error.clone(),
        }
    }
}

#[derive(Clone, Default)]
struct UpdateState {
    checking: bool,
    downloading: bool,
    progress: f64,
    downloading_version: String,
    releases: Vec<crate::services::update_service::ReleaseInfo>,
    latest: Option<crate::services::update_service::ReleaseInfo>,
    error: Option<String>,
}

pub struct HostInner {
    pub config: AppConfig,
    settings: Mutex<AppSettings>,
    launcher: Mutex<LauncherData>,
    todo: Mutex<TodoStateData>,
    notes: Mutex<NoteStateData>,
    clipboard: Mutex<ClipboardData>,
    crypto_configs: Mutex<CryptoConfigData>,
    wallpaper_record: Mutex<WallpaperRecord>,
    icon_cache: Mutex<HashMap<String, Arc<Vec<u8>>>>,
    update: Mutex<UpdateState>,
    subscribers: Mutex<Vec<smol::channel::Sender<HostEvent>>>,
    clipboard_own_seq: AtomicU32,
    exiting: AtomicBool,
}

#[derive(Clone)]
pub struct Host {
    pub inner: Arc<HostInner>,
}

static HOST: OnceLock<Host> = OnceLock::new();

pub fn try_host() -> Option<&'static Host> {
    HOST.get()
}

pub fn host() -> &'static Host {
    HOST.get().expect("Host 尚未初始化")
}

pub fn display_title() -> String {
    if let Some(host) = try_host() {
        let s = host.settings_snapshot();
        if !s.custom_title.trim().is_empty() {
            return s.custom_title;
        }
        host.inner.config.app_name.clone()
    } else {
        AppConfig::embedded().app_name
    }
}

const MISSING_ICON_PNG: &[u8] = include_bytes!("../assets/Icons/项目无法找到.png");

fn default_todo_state() -> TodoStateData {
    TodoStateData {
        local: TodoData::new(),
        cloud: None,
        client: webnote::WebNoteClient::new(),
        cloud_available: false,
        sync_error: None,
    }
}

fn default_note_state() -> NoteStateData {
    NoteStateData {
        local: NoteData::new(),
        cloud: None,
        foreign: Vec::new(),
        client: webnote::WebNoteClient::new(),
        cloud_available: false,
        sync_error: None,
        dirty: false,
    }
}

fn settings_path() -> PathBuf {
    store::config_dir().join("settings.json")
}
fn launcher_path() -> PathBuf {
    store::launcher_dir().join("launcher.json")
}
fn todo_path() -> PathBuf {
    store::todo_dir().join("todo.json")
}
fn notes_path() -> PathBuf {
    store::note_dir().join("notes.json")
}
fn clipboard_path() -> PathBuf {
    store::clipboard_dir().join("clipboard.json")
}
fn crypto_config_path() -> PathBuf {
    store::tools_dir().join("crypto-configs.json")
}

fn position_valid(x: i32, y: i32) -> bool {
    x != -1 && y != -1 && x > -32000 && y > -32000
}

fn sanitize_size(w: &mut f64, h: &mut f64, dw: f64, dh: f64) -> bool {
    if *w < AppSettings::MIN_REMEMBERED_WINDOW_WIDTH || *h < AppSettings::MIN_REMEMBERED_WINDOW_HEIGHT {
        *w = dw;
        *h = dh;
        true
    } else {
        false
    }
}

fn repair_position(x: &mut i32, y: &mut i32) -> bool {
    if !position_valid(*x, *y) && !(*x == -1 && *y == -1) {
        *x = -1;
        *y = -1;
        true
    } else if (*x == -1) != (*y == -1) {
        *x = -1;
        *y = -1;
        true
    } else {
        false
    }
}

/// 修复记忆的窗口尺寸/位置非法值，返回是否有改动。
pub fn repair_remembered_state(s: &mut AppSettings) -> bool {
    let mut changed = false;
    changed |= sanitize_size(
        &mut s.window_width,
        &mut s.window_height,
        AppSettings::DEFAULT_WINDOW_WIDTH,
        AppSettings::DEFAULT_WINDOW_HEIGHT,
    );
    changed |= sanitize_size(
        &mut s.settings_window_width,
        &mut s.settings_window_height,
        AppSettings::DEFAULT_SETTINGS_WINDOW_WIDTH,
        AppSettings::DEFAULT_SETTINGS_WINDOW_HEIGHT,
    );
    changed |= sanitize_size(
        &mut s.note_window_width,
        &mut s.note_window_height,
        AppSettings::DEFAULT_NOTE_WINDOW_WIDTH,
        AppSettings::DEFAULT_NOTE_WINDOW_HEIGHT,
    );
    changed |= sanitize_size(
        &mut s.clipboard_window_width,
        &mut s.clipboard_window_height,
        AppSettings::DEFAULT_CLIPBOARD_WINDOW_WIDTH,
        AppSettings::DEFAULT_CLIPBOARD_WINDOW_HEIGHT,
    );
    changed |= sanitize_size(
        &mut s.tools_window_width,
        &mut s.tools_window_height,
        AppSettings::DEFAULT_TOOLS_WINDOW_WIDTH,
        AppSettings::DEFAULT_TOOLS_WINDOW_HEIGHT,
    );
    changed |= sanitize_size(
        &mut s.wallpaper_window_width,
        &mut s.wallpaper_window_height,
        AppSettings::DEFAULT_WALLPAPER_WINDOW_WIDTH,
        AppSettings::DEFAULT_WALLPAPER_WINDOW_HEIGHT,
    );
    for (x, y) in [
        (&mut s.last_window_x, &mut s.last_window_y),
        (&mut s.todo_last_window_x, &mut s.todo_last_window_y),
        (&mut s.note_last_window_x, &mut s.note_last_window_y),
        (&mut s.clipboard_last_window_x, &mut s.clipboard_last_window_y),
        (&mut s.tools_last_window_x, &mut s.tools_last_window_y),
        (
            &mut s.wallpaper_last_window_x,
            &mut s.wallpaper_last_window_y,
        ),
    ] {
        changed |= repair_position(x, y);
    }
    changed
}

/// 初始化 Host：加载设置、语言、所有本地数据、数据路径。
pub fn init_host() -> Host {
    let config = AppConfig::embedded();
    // 初始化解数据目录
    let _ = store::data_root();
    i18n::ensure_builtin_released();

    let mut settings: AppSettings = store::load_json(&settings_path());
    if settings.language.trim().is_empty() {
        settings.language = if i18n::system_is_chinese() {
            i18n::LANG_ZH_CN.to_string()
        } else {
            i18n::LANG_EN_US.to_string()
        };
        store::save_json(&settings_path(), &settings);
    }
    if repair_remembered_state(&mut settings) {
        store::save_json(&settings_path(), &settings);
    }
    i18n::set_language(&settings.language);

    // 加载启动器数据 + 首次默认分类 + 遗留迁移
    let mut launcher: LauncherData = store::load_json(&launcher_path());
    let mut launcher_changed = false;
    if launcher.categories.is_empty() {
        let mut sub = LauncherSubCategory::default();
        sub.name = i18n::t("Main.DefaultSubCategory");
        let mut cat = LauncherCategory::default();
        cat.name = i18n::t("Main.DefaultCategory");
        cat.sub_categories.push(sub);
        launcher.categories.push(cat);
        launcher_changed = true;
    }
    // 遗留 URL 类型修正
    for cat in &mut launcher.categories {
        for sub in &mut cat.sub_categories {
            for item in &mut sub.items {
                if item.item_type == LauncherItemType::Url
                    && !crate::launcher_paths::is_url_like(&item.path)
                {
                    item.item_type = LauncherItemType::Protocol;
                    launcher_changed = true;
                }
            }
        }
    }
    // 遗留快捷方式路径修正
    for cat in &mut launcher.categories {
        for sub in &mut cat.sub_categories {
            for item in &mut sub.items {
                if item.item_type == LauncherItemType::Lnk {
                    let lower = item.path.to_lowercase();
                    if (lower.ends_with(".lnk") || lower.ends_with(".url"))
                        && Path::new(&item.path).is_file()
                    {
                        if let Some(resolved) =
                            crate::platform::shell::resolve_shortcut_file(&item.path)
                        {
                            if !resolved
                                .path
                                .eq_ignore_ascii_case(&item.path)
                            {
                                item.path = resolved.path;
                                item.item_type = resolved.item_type;
                                item.arguments = resolved.arguments;
                                item.icon_file = resolved.icon_file;
                                launcher_changed = true;
                            }
                        }
                    }
                }
            }
        }
    }
    // 启动时检测失效项目
    let now_missing = check_missing_items(&mut launcher);
    if launcher_changed {
        // 注意：is_missing 不持久化
        store::save_json(&launcher_path(), &launcher);
    }
    let _ = now_missing;

    // 待办本地数据
    let mut todo_local: TodoData = store::load_json(&todo_path());
    todo_local.ensure_version();
    let mut todo_state = default_todo_state();
    todo_state.local = todo_local;

    // 随手记本地数据
    let mut note_local: NoteData = store::load_json(&notes_path());
    note_local.ensure_version();
    let mut note_state = default_note_state();
    note_state.local = note_local;

    // 剪贴板数据
    let mut clipboard: ClipboardData = store::load_json(&clipboard_path());
    clipboard.ensure_version();

    // 加解密配置
    let mut crypto: CryptoConfigData = store::load_json(&crypto_config_path());
    if crypto.version == 0 {
        crypto.version = 1;
    }

    // 壁纸记录
    let record: WallpaperRecord = crate::services::wallpaper_service::load_record();

    let host = Host {
        inner: Arc::new(HostInner {
            config,
            settings: Mutex::new(settings.clone()),
            launcher: Mutex::new(launcher),
            todo: Mutex::new(todo_state),
            notes: Mutex::new(note_state),
            clipboard: Mutex::new(clipboard),
            crypto_configs: Mutex::new(crypto),
            wallpaper_record: Mutex::new(record),
            icon_cache: Mutex::new(HashMap::new()),
            update: Mutex::new(UpdateState {
                progress: -1.0,
                ..Default::default()
            }),
            subscribers: Mutex::new(Vec::new()),
            clipboard_own_seq: AtomicU32::new(0),
            exiting: AtomicBool::new(false),
        }),
    };
    let _ = HOST.set(host.clone());
    host
}

fn check_missing_items(data: &mut LauncherData) -> bool {
    let mut any = false;
    for cat in &mut data.categories {
        for sub in &mut cat.sub_categories {
            for item in &mut sub.items {
                item.is_missing =
                    crate::launcher_paths::is_item_missing(item.item_type, &item.path);
                any |= item.is_missing;
            }
        }
    }
    any
}

impl Host {
    // ===== 事件 =====
    pub fn subscribe(&self) -> smol::channel::Receiver<HostEvent> {
        let (tx, rx) = smol::channel::unbounded();
        if let Ok(mut subs) = self.inner.subscribers.lock() {
            subs.push(tx);
        }
        rx
    }

    pub fn emit(&self, event: HostEvent) {
        let mut subs = match self.inner.subscribers.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        subs.retain(|tx| tx.try_send(event.clone()).is_ok());
    }

    pub fn is_exiting(&self) -> bool {
        self.inner.exiting.load(Ordering::Acquire)
    }

    pub fn mark_exiting(&self) {
        self.inner.exiting.store(true, Ordering::Release);
    }

    // ===== 设置 =====
    pub fn settings_snapshot(&self) -> AppSettings {
        self.inner
            .settings
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn update_settings(&self, f: impl FnOnce(&mut AppSettings)) {
        {
            let mut guard = match self.inner.settings.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            f(&mut guard);
            store::save_json(&settings_path(), &*guard);
        }
        self.emit(HostEvent::SettingsChanged);
    }

    /// 静默修改并保存设置（不广播事件，用于窗口几何自动保存）。
    pub fn update_settings_quiet(&self, f: impl FnOnce(&mut AppSettings)) {
        let mut guard = match self.inner.settings.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        f(&mut guard);
        store::save_json(&settings_path(), &*guard);
    }

    /// 设置语言（立即刷新全部界面）。
    pub fn set_language(&self, name: &str) {
        self.update_settings(|s| s.language = name.to_string());
        i18n::set_language(name);
        self.emit(HostEvent::LanguageChanged);
    }

    /// 按设置应用/移除开机自启。
    pub fn apply_autostart(&self) {
        let settings = self.settings_snapshot();
        apply_autostart_settings(&settings);
    }

    /// 重新加载设置（导入数据后）。
    pub fn reload_settings(&self) {
        let mut settings: AppSettings = store::load_json(&settings_path());
        if settings.language.trim().is_empty() {
            settings.language = i18n::LANG_ZH_CN.to_string();
        }
        let language = settings.language.clone();
        if let Ok(mut guard) = self.inner.settings.lock() {
            *guard = settings;
        }
        i18n::set_language(&language);
        self.emit(HostEvent::SettingsChanged);
        self.emit(HostEvent::LanguageChanged);
    }

    // ===== 启动器数据 =====
    pub fn launcher_snapshot(&self) -> LauncherData {
        self.inner
            .launcher
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn set_launcher_data(&self, data: LauncherData) {
        {
            let mut guard = match self.inner.launcher.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            *guard = data;
            store::save_json(&launcher_path(), &*guard);
        }
        self.emit(HostEvent::LauncherChanged);
    }

    pub fn reload_launcher(&self) {
        let mut launcher: LauncherData = store::load_json(&launcher_path());
        if launcher.categories.is_empty() {
            let mut sub = LauncherSubCategory::default();
            sub.name = i18n::t("Main.DefaultSubCategory");
            let mut cat = LauncherCategory::default();
            cat.name = i18n::t("Main.DefaultCategory");
            cat.sub_categories.push(sub);
            launcher.categories.push(cat);
            store::save_json(&launcher_path(), &launcher);
        }
        check_missing_items(&mut launcher);
        if let Ok(mut guard) = self.inner.launcher.lock() {
            *guard = launcher;
        }
        self.emit(HostEvent::LauncherChanged);
    }

    /// 重新检查缺失并清空全部项目图标缓存（右键“刷新项目”）。
    pub fn recheck_missing_async(&self, sub_id: String) -> (usize, usize) {
        let mut guard = match self.inner.launcher.lock() {
            Ok(g) => g,
            Err(_) => return (0, 0),
        };
        let mut total = 0usize;
        let mut missing = 0usize;
        for cat in &mut guard.categories {
            for sub in &mut cat.sub_categories {
                if sub.id == sub_id {
                    for item in &mut sub.items {
                        item.is_missing =
                            crate::launcher_paths::is_item_missing(item.item_type, &item.path);
                        crate::services::icon_service::delete_item_icon_cache(&item.id);
                        crate::services::icon_service::clear_failed_favicon(&item.path);
                        total += 1;
                        if item.is_missing {
                            missing += 1;
                        }
                    }
                }
            }
        }
        let snapshot = guard.clone();
        drop(guard);
        store::save_json(&launcher_path(), &snapshot);
        self.clear_icon_cache();
        self.emit(HostEvent::LauncherChanged);
        (total, missing)
    }

    // ===== 图标缓存 =====
    fn icon_key(item: &LauncherItem) -> String {
        format!(
            "{}|{}|{}",
            item.id,
            item.path,
            item.icon_file.clone().unwrap_or_default()
        )
    }

    pub fn clear_icon_cache(&self) {
        if let Ok(mut cache) = self.inner.icon_cache.lock() {
            cache.clear();
        }
    }

    /// 读取已缓存的项目图标（不存在返回 None）。
    pub fn cached_item_icon(&self, item: &LauncherItem) -> Option<Arc<Vec<u8>>> {
        if item.is_missing {
            return Some(Arc::new(MISSING_ICON_PNG.to_vec()));
        }
        let key = Self::icon_key(item);
        self.inner.icon_cache.lock().ok()?.get(&key).cloned()
    }

    /// 后台预取全部项目图标，完成后发出 IconCacheUpdated。
    pub fn prefetch_icons(&self) {
        let host = self.clone();
        std::thread::spawn(move || {
            let data = host.launcher_snapshot();
            let mut any_new = false;
            for cat in &data.categories {
                for sub in &cat.sub_categories {
                    for item in &sub.items {
                        if item.is_missing {
                            let _ = host.cached_item_icon(item);
                            continue;
                        }
                        let key = Self::icon_key(item);
                        let exists = host
                            .inner
                            .icon_cache
                            .lock()
                            .map(|c| c.contains_key(&key))
                            .unwrap_or(false);
                        if exists {
                            continue;
                        }
                        if let Some(png) =
                            crate::services::icon_service::load_item_icon_png(item)
                        {
                            if let Ok(mut cache) = host.inner.icon_cache.lock() {
                                cache.insert(key, Arc::new(png));
                                any_new = true;
                            }
                        }
                    }
                }
            }
            if any_new {
                host.emit(HostEvent::IconCacheUpdated);
            }
        });
    }

    /// 刷新单个项目图标（删除缓存后重新读取）。
    pub fn refresh_item_icon_async(&self, item: LauncherItem) -> bool {
        crate::services::icon_service::delete_item_icon_cache(&item.id);
        crate::services::icon_service::clear_failed_favicon(&item.path);
        let png = crate::services::icon_service::load_item_icon_png(&item);
        let success = png.is_some();
        if let Ok(mut cache) = self.inner.icon_cache.lock() {
            let key = Self::icon_key(&item);
            if let Some(bytes) = png {
                cache.insert(key, Arc::new(bytes));
            } else {
                cache.remove(&key);
            }
        }
        self.emit(HostEvent::IconCacheUpdated);
        success
    }

    pub fn set_item_icon_cache(&self, item: &LauncherItem, png: Option<Vec<u8>>) {
        if let Ok(mut cache) = self.inner.icon_cache.lock() {
            let key = Self::icon_key(item);
            match png {
                Some(bytes) => {
                    cache.insert(key, Arc::new(bytes));
                }
                None => {
                    cache.remove(&key);
                }
            }
        }
    }

    /// 仅读取已缓存的 UWP 图标（避免在渲染线程同步提取）。
    pub fn cached_uwp_app_icon(&self, aumid: &str) -> Option<Arc<Vec<u8>>> {
        let key = format!("uwp|{aumid}");
        self.inner
            .icon_cache
            .lock()
            .ok()
            .and_then(|cache| cache.get(&key).cloned())
    }

    /// 提取并缓存一个 UWP 图标（应在后台线程调用）。
    pub fn cache_uwp_app_icon(&self, aumid: &str) -> bool {
        let key = format!("uwp|{aumid}");
        if self
            .inner
            .icon_cache
            .lock()
            .map(|c| c.contains_key(&key))
            .unwrap_or(false)
        {
            return false;
        }
        if let Some(png) = crate::services::icon_service::get_uwp_app_icon_png(aumid) {
            if let Ok(mut cache) = self.inner.icon_cache.lock() {
                cache.insert(key, Arc::new(png));
                return true;
            }
        }
        false
    }

    /// UWP 应用列表图标（缓存于内存 icon_cache，按需提取）。
    pub fn uwp_app_icon(&self, aumid: &str) -> Option<Arc<Vec<u8>>> {
        let key = format!("uwp|{aumid}");
        if let Ok(cache) = self.inner.icon_cache.lock() {
            if let Some(bytes) = cache.get(&key) {
                return Some(bytes.clone());
            }
        }
        let png = crate::services::icon_service::get_uwp_app_icon_png(aumid)?;
        let arc = Arc::new(png);
        if let Ok(mut cache) = self.inner.icon_cache.lock() {
            cache.insert(key, arc.clone());
        }
        Some(arc)
    }

    /// 图标字节转 GPUI Image（缓存）。
    pub fn image_for(&self, key: &str, bytes: &[u8]) -> Arc<gpui_kit::Image> {
        let key = format!("img|{key}");
        // 复用 icon_cache 不合适（存的是 PNG）；单独使用简单缓存表
        let _ = key;
        Arc::new(gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Png, bytes.to_vec()))
    }

    /// 分类/子分类图标（同步从磁盘读取并缓存）。
    pub fn category_icon_png(&self, icon: &str) -> Option<Arc<Vec<u8>>> {
        if crate::services::icon_service::is_emoji_icon(icon) {
            return None;
        }
        let key = format!("cat|{icon}");
        if let Ok(cache) = self.inner.icon_cache.lock() {
            if let Some(bytes) = cache.get(&key) {
                return Some(bytes.clone());
            }
        }
        let png = crate::services::icon_service::resolve_icon_png(icon)?;
        let arc = Arc::new(png);
        if let Ok(mut cache) = self.inner.icon_cache.lock() {
            cache.insert(key, arc.clone());
        }
        Some(arc)
    }

    // ===== 待办 =====
    pub fn todo_view(&self) -> (TodoData, bool, bool, Option<String>) {
        let settings = self.settings_snapshot();
        let cloud_enabled = settings.todo_cloud_sync_enabled;
        let state = self
            .inner
            .todo
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let data = if cloud_enabled {
            let mut d = state.cloud.clone().unwrap_or_default();
            d.ensure_version();
            d
        } else {
            state.local
        };
        (data, cloud_enabled, state.cloud_available, state.sync_error)
    }

    fn todo_client_from_settings(settings: &AppSettings) -> webnote::WebNoteClient {
        let mut client = webnote::WebNoteClient::new();
        client.configure(&settings.todo_note_name, &settings.todo_note_pwd);
        client
    }

    /// 修改待办数据；本地模式立即保存，云模式立即刷新并后台推送。
    pub fn todo_mutate(&self, f: impl FnOnce(&mut TodoData)) -> Result<(), String> {
        let settings = self.settings_snapshot();
        if settings.todo_cloud_sync_enabled {
            let (content, client) = {
                let mut state = self.inner.todo.lock().map_err(|_| "state locked".to_string())?;
                if !state.cloud_available || state.cloud.is_none() {
                    return Err(i18n::t("Todo.SyncFailed"));
                }
                if state.client.name != settings.todo_note_name
                    || state.client.pwd != settings.todo_note_pwd
                {
                    state
                        .client
                        .configure(&settings.todo_note_name, &settings.todo_note_pwd);
                }
                let data = state.cloud.as_mut().unwrap();
                f(data);
                data.ensure_version();
                (webnote::todo_to_cloud(data), state.client.clone())
            };
            self.emit(HostEvent::TodoChanged);
            self.spawn_todo_push(content, client);
            Ok(())
        } else {
            {
                let mut state = self
                    .inner
                    .todo
                    .lock()
                    .map_err(|_| "state locked".to_string())?;
                f(&mut state.local);
                state.local.ensure_version();
                store::save_json(&todo_path(), &state.local);
            }
            self.emit(HostEvent::TodoChanged);
            Ok(())
        }
    }

    fn spawn_todo_push(&self, content: String, mut client: webnote::WebNoteClient) {
        let host = self.clone();
        std::thread::spawn(move || {
            let settings = host.settings_snapshot();
            let result = client.save_with_retry(&settings, &content);
            match result {
                Ok(()) => {
                    if let Ok(mut state) = host.inner.todo.lock() {
                        state.client = client;
                        state.cloud_available = true;
                        state.sync_error = None;
                    }
                    host.emit(HostEvent::TodoChanged);
                }
                Err(e) => {
                    let msg = e.message();
                    if let Ok(mut state) = host.inner.todo.lock() {
                        state.client.available = false;
                        state.cloud_available = false;
                        state.sync_error = Some(msg.clone());
                    }
                    host.emit(HostEvent::TodoSyncError(msg));
                }
            }
        });
    }

    /// 从云端重新拉取待办（同步刷新）。
    pub fn todo_reload_cloud(&self) {
        let host = self.clone();
        std::thread::spawn(move || {
            let settings = host.settings_snapshot();
            let client = Self::todo_client_from_settings(&settings);
            match client.fetch_or_create(&settings) {
                Ok(info) => {
                    let data = webnote::todo_from_cloud(&info.note_content);
                    let mut parsed = data.unwrap_or_else(|| {
                        let mut d = TodoData::default();
                        d.ensure_version();
                        d
                    });
                    parsed.ensure_version();
                    if let Ok(mut state) = host.inner.todo.lock() {
                        let mut c = client;
                        c.note_id = info.note_id;
                        c.note_token = info.note_token;
                        c.available = true;
                        state.client = c;
                        state.cloud = Some(parsed);
                        state.cloud_available = true;
                        state.sync_error = None;
                    }
                    host.emit(HostEvent::TodoChanged);
                }
                Err(e) => {
                    let msg = if e.key == "WebNote.NameNotExist" || e.key == "WebNote.PwdError" {
                        e.message()
                    } else {
                        e.message()
                    };
                    if let Ok(mut state) = host.inner.todo.lock() {
                        state.cloud_available = false;
                        state.sync_error = Some(msg.clone());
                    }
                    host.emit(HostEvent::TodoSyncError(msg));
                }
            }
        });
    }

    /// 设置页验证待办云同步配置（同步阻塞调用，请在后台线程调用）。
    pub fn todo_verify_cloud(name: &str, pwd: &str) -> Result<(), webnote::WebNoteError> {
        let settings = Host::settings_default_for_network();
        let mut client = webnote::WebNoteClient::new();
        client.configure(name, pwd);
        client.fetch_or_create(&settings).map(|_| ())
    }

    fn settings_default_for_network() -> AppSettings {
        try_host()
            .map(|h| h.settings_snapshot())
            .unwrap_or_default()
    }

    pub fn todo_enable_cloud(&self, name: &str, pwd: &str) {
        if let Ok(mut state) = self.inner.todo.lock() {
            let mut c = webnote::WebNoteClient::new();
            c.configure(name, pwd);
            state.client = c;
            state.cloud_available = false;
            state.sync_error = None;
            state.cloud = None;
        }
        self.todo_reload_cloud();
    }

    pub fn todo_disable_cloud(&self) {
        if let Ok(mut state) = self.inner.todo.lock() {
            state.client.available = false;
            state.cloud_available = false;
            state.sync_error = None;
            state.cloud = None;
        }
        self.emit(HostEvent::TodoChanged);
    }

    pub fn todo_reload_local(&self) {
        let mut local: TodoData = store::load_json(&todo_path());
        local.ensure_version();
        if let Ok(mut state) = self.inner.todo.lock() {
            state.local = local;
        }
        self.emit(HostEvent::TodoChanged);
    }

    // ===== 随手记 =====
    pub fn note_view(&self) -> (NoteData, bool, bool, Option<String>) {
        let settings = self.settings_snapshot();
        let cloud_enabled = settings.note_cloud_sync_enabled;
        let state = self
            .inner
            .notes
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let data = if cloud_enabled {
            let mut d = state.cloud.clone().unwrap_or_default();
            d.ensure_version();
            d
        } else {
            state.local
        };
        (data, cloud_enabled, state.cloud_available, state.sync_error)
    }

    fn note_client_from_settings(settings: &AppSettings) -> webnote::WebNoteClient {
        let mut client = webnote::WebNoteClient::new();
        client.configure(&settings.note_sync_name, &settings.note_sync_pwd);
        client
    }

    /// 修改随手记内存数据（不自动落盘/推送，须由"保存"按钮或关闭窗口时提交）。
    pub fn note_mutate(&self, f: impl FnOnce(&mut NoteData)) -> Result<(), String> {
        let settings = self.settings_snapshot();
        {
            let mut state = self
                .inner
                .notes
                .lock()
                .map_err(|_| "state locked".to_string())?;
            if settings.note_cloud_sync_enabled {
                if !state.cloud_available {
                    return Err(i18n::t("Note.SyncFailed"));
                }
                let data = state.cloud.get_or_insert_with(NoteData::new);
                f(data);
                data.ensure_version();
            } else {
                f(&mut state.local);
                state.local.ensure_version();
            }
            state.dirty = true;
        }
        self.emit(HostEvent::NoteChanged);
        Ok(())
    }

    /// 随手记是否有未保存修改。
    pub fn note_is_dirty(&self) -> bool {
        self.inner.notes.lock().map(|s| s.dirty).unwrap_or(false)
    }

    /// 本地模式保存随手记到磁盘，并清除未保存标记。
    pub fn note_persist_local(&self) {
        let local = match self.inner.notes.lock() {
            Ok(mut state) => {
                state.local.ensure_version();
                state.dirty = false;
                state.local.clone()
            }
            Err(_) => return,
        };
        store::save_json(&notes_path(), &local);
    }

    /// 窗口关闭/隐藏时：有未保存修改才落盘或推送云端。
    pub fn note_flush_on_close(&self) {
        if !self.note_is_dirty() {
            return;
        }
        if self.settings_snapshot().note_cloud_sync_enabled {
            self.note_push_cloud();
        } else {
            self.note_persist_local();
        }
    }

    /// 推送随手记到云端（Save/关闭窗口时调用）。
    pub fn note_push_cloud(&self) {
        let settings = self.settings_snapshot();
        if !settings.note_cloud_sync_enabled {
            return;
        }
        let (content, mut client) = match self.inner.notes.lock() {
            Ok(state) => {
                let data = state.cloud.clone().unwrap_or_default();
                let content = webnote::notes_to_cloud(&data, &state.foreign);
                let mut c = state.client.clone();
                if c.name != settings.note_sync_name || c.pwd != settings.note_sync_pwd {
                    c.configure(&settings.note_sync_name, &settings.note_sync_pwd);
                }
                (content, c)
            }
            Err(_) => return,
        };
        let host = self.clone();
        std::thread::spawn(move || {
            match client.save_with_retry(&settings, &content) {
                Ok(()) => {
                    if let Ok(mut state) = host.inner.notes.lock() {
                        state.client = client;
                        state.cloud_available = true;
                        state.sync_error = None;
                        state.dirty = false;
                    }
                    host.emit(HostEvent::NoteChanged);
                }
                Err(e) => {
                    let msg = e.message();
                    if let Ok(mut state) = host.inner.notes.lock() {
                        state.client.available = false;
                        state.cloud_available = false;
                        state.sync_error = Some(msg.clone());
                    }
                    host.emit(HostEvent::NoteSyncError(msg));
                }
            }
        });
    }

    pub fn note_reload_cloud(&self) {
        let host = self.clone();
        std::thread::spawn(move || {
            let settings = host.settings_snapshot();
            let client = Self::note_client_from_settings(&settings);
            match client.fetch_or_create(&settings) {
                Ok(info) => {
                    let (data, foreign) = webnote::notes_from_cloud(&info.note_content);
                    if let Ok(mut state) = host.inner.notes.lock() {
                        let mut c = client;
                        c.note_id = info.note_id;
                        c.note_token = info.note_token;
                        c.available = true;
                        state.client = c;
                        state.cloud = Some(data);
                        state.foreign = foreign;
                        state.cloud_available = true;
                        state.sync_error = None;
                        state.dirty = false;
                    }
                    host.emit(HostEvent::NoteChanged);
                }
                Err(e) => {
                    let msg = e.message();
                    if let Ok(mut state) = host.inner.notes.lock() {
                        state.cloud_available = false;
                        state.sync_error = Some(msg.clone());
                    }
                    host.emit(HostEvent::NoteSyncError(msg));
                }
            }
        });
    }

    pub fn note_verify_cloud(name: &str, pwd: &str) -> Result<(), webnote::WebNoteError> {
        let settings = Host::settings_default_for_network();
        let mut client = webnote::WebNoteClient::new();
        client.configure(name, pwd);
        client.fetch_or_create(&settings).map(|_| ())
    }

    pub fn note_enable_cloud(&self, name: &str, pwd: &str) {
        if let Ok(mut state) = self.inner.notes.lock() {
            let mut c = webnote::WebNoteClient::new();
            c.configure(name, pwd);
            state.client = c;
            state.cloud_available = false;
            state.sync_error = None;
            state.cloud = None;
            state.foreign.clear();
            state.dirty = false;
        }
        self.note_reload_cloud();
    }

    pub fn note_disable_cloud(&self) {
        if let Ok(mut state) = self.inner.notes.lock() {
            state.client.available = false;
            state.cloud_available = false;
            state.sync_error = None;
            state.cloud = None;
            state.foreign.clear();
            state.dirty = false;
        }
        self.emit(HostEvent::NoteChanged);
    }

    pub fn note_reload_local(&self) {
        let mut local: NoteData = store::load_json(&notes_path());
        local.ensure_version();
        if let Ok(mut state) = self.inner.notes.lock() {
            state.local = local;
            state.cloud_available = false;
            state.sync_error = None;
            state.dirty = false;
        }
        self.emit(HostEvent::NoteChanged);
    }

    // ===== 剪贴板 =====
    pub fn clipboard_snapshot(&self) -> ClipboardData {
        self.inner
            .clipboard
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn clipboard_own_sequence(&self) -> u32 {
        self.inner.clipboard_own_seq.load(Ordering::Acquire)
    }

    fn set_clipboard_own_sequence(&self, seq: u32) {
        self.inner.clipboard_own_seq.store(seq, Ordering::Release);
    }

    fn clipboard_image_full_path(&self, entry: &ClipboardEntry) -> Option<PathBuf> {
        if entry.image_path.trim().is_empty() {
            return None;
        }
        let relative = entry.image_path.replace('\\', "/");
        let path = store::clipboard_dir().join(relative);
        // 安全检查：必须在 clipboard 目录内
        let base = store::clipboard_dir();
        if path.starts_with(&base) {
            Some(path)
        } else {
            None
        }
    }

    fn delete_entry_image(&self, entry: &ClipboardEntry) {
        if entry.kind == ClipboardEntryKind::Image
            && let Some(path) = self.clipboard_image_full_path(entry)
        {
            if path.starts_with(store::clipboard_images_dir()) {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    fn max_clipboard_records(&self) -> usize {
        let settings = self.settings_snapshot();
        settings.clipboard_max_records.max(10) as usize
    }

    fn save_clipboard(&self, data: &ClipboardData) {
        store::save_json(&clipboard_path(), data);
    }

    fn trim_clipboard_records(&self, data: &mut ClipboardData) -> bool {
        let max = self.max_clipboard_records();
        let mut changed = false;
        while data.items.len() > max {
            if let Some(entry) = data.items.pop() {
                self.delete_entry_image(&entry);
                changed = true;
            }
        }
        changed
    }

    pub fn clipboard_accept_capture(&self, capture: platform::clipboard::ClipboardCapture) {
        let mut guard = match self.inner.clipboard.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let entry = match capture {
            platform::clipboard::ClipboardCapture::Text(text) => {
                if text.is_empty() || text.chars().count() > 1_000_000 {
                    return;
                }
                if let Some(first) = guard.items.first() {
                    if first.kind == ClipboardEntryKind::Text && first.text == text {
                        return;
                    }
                }
                ClipboardEntry {
                    kind: ClipboardEntryKind::Text,
                    text,
                    ..Default::default()
                }
            }
            platform::clipboard::ClipboardCapture::Image { rgba, png_bytes } => {
                let hash = platform::clipboard::image_hash(&rgba);
                if let Some(first) = guard.items.first() {
                    if first.kind == ClipboardEntryKind::Image && first.image_hash == hash {
                        return;
                    }
                }
                let id = store::new_id_simple();
                let images_dir = store::clipboard_images_dir();
                let _ = std::fs::create_dir_all(&images_dir);
                let file_path = images_dir.join(format!("{id}.png"));
                if std::fs::write(&file_path, &png_bytes).is_err() {
                    return;
                }
                ClipboardEntry {
                    id,
                    kind: ClipboardEntryKind::Image,
                    image_path: format!("images\\{}.png", ""),
                    image_width: rgba.width() as i32,
                    image_height: rgba.height() as i32,
                    image_hash: hash,
                    ..Default::default()
                }
            }
            platform::clipboard::ClipboardCapture::Files(files) => {
                if files.is_empty() {
                    return;
                }
                if let Some(first) = guard.items.first() {
                    if first.kind == ClipboardEntryKind::Files && first.file_paths == files {
                        return;
                    }
                }
                ClipboardEntry {
                    kind: ClipboardEntryKind::Files,
                    file_paths: files,
                    ..Default::default()
                }
            }
        };
        let mut entry = entry;
        if entry.kind == ClipboardEntryKind::Image {
            entry.image_path = format!("images\\{}.png", entry.id);
        }
        guard.items.insert(0, entry);
        self.trim_clipboard_records(&mut guard);
        self.save_clipboard(&guard);
        drop(guard);
        self.emit(HostEvent::ClipboardChanged);
    }

    pub fn clipboard_copy_entry(&self, id: &str) -> bool {
        let entry = {
            let guard = match self.inner.clipboard.lock() {
                Ok(g) => g,
                Err(_) => return false,
            };
            guard
                .items
                .iter()
                .chain(guard.archives.iter())
                .find(|e| e.id == id)
                .cloned()
        };
        let Some(entry) = entry else {
            return false;
        };
        let ok = match entry.kind {
            ClipboardEntryKind::Text => platform::clipboard::set_text(&entry.text),
            ClipboardEntryKind::Image => {
                let Some(path) = self.clipboard_image_full_path(&entry) else {
                    return false;
                };
                match std::fs::read(path) {
                    Ok(bytes) => platform::clipboard::set_image_png(&bytes),
                    Err(_) => false,
                }
            }
            ClipboardEntryKind::Files => platform::clipboard::set_files(&entry.file_paths),
        };
        if ok {
            self.set_clipboard_own_sequence(platform::clipboard::current_sequence());
        }
        ok
    }

    pub fn clipboard_archive(&self, id: &str, archive: bool) {
        let mut guard = match self.inner.clipboard.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if archive {
            if let Some(pos) = guard.items.iter().position(|e| e.id == id) {
                let entry = guard.items.remove(pos);
                guard.archives.insert(0, entry);
                self.save_clipboard(&guard);
                drop(guard);
                self.emit(HostEvent::ClipboardChanged);
            }
        } else if let Some(pos) = guard.archives.iter().position(|e| e.id == id) {
            let entry = guard.archives.remove(pos);
            guard.items.insert(0, entry);
            self.trim_clipboard_records(&mut guard);
            self.save_clipboard(&guard);
            drop(guard);
            self.emit(HostEvent::ClipboardChanged);
        }
    }

    pub fn clipboard_delete(&self, id: &str) {
        let mut guard = match self.inner.clipboard.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let mut removed: Vec<ClipboardEntry> = Vec::new();
        guard.items.retain(|e| {
            if e.id == id {
                removed.push(e.clone());
                false
            } else {
                true
            }
        });
        guard.archives.retain(|e| {
            if e.id == id {
                removed.push(e.clone());
                false
            } else {
                true
            }
        });
        if !removed.is_empty() {
            for entry in &removed {
                self.delete_entry_image(entry);
            }
            self.save_clipboard(&guard);
            drop(guard);
            self.emit(HostEvent::ClipboardChanged);
        }
    }

    pub fn clipboard_edit_text(&self, id: &str, text: String) {
        if text.is_empty() {
            return;
        }
        let mut guard = match self.inner.clipboard.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let mut changed = false;
        for entry in guard.items.iter_mut() {
            if entry.id == id {
                entry.text = text.clone();
                changed = true;
                break;
            }
        }
        if !changed {
            for entry in guard.archives.iter_mut() {
                if entry.id == id {
                    entry.text = text.clone();
                    changed = true;
                    break;
                }
            }
        }
        if changed {
            self.save_clipboard(&guard);
            drop(guard);
            self.emit(HostEvent::ClipboardChanged);
        }
    }

    pub fn clipboard_clear_records(&self) {
        let mut guard = match self.inner.clipboard.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let removed: Vec<ClipboardEntry> = guard.items.drain(..).collect();
        for entry in &removed {
            self.delete_entry_image(entry);
        }
        self.save_clipboard(&guard);
        drop(guard);
        self.emit(HostEvent::ClipboardChanged);
    }

    pub fn clipboard_clear_archives(&self) {
        let mut guard = match self.inner.clipboard.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let removed: Vec<ClipboardEntry> = guard.archives.drain(..).collect();
        for entry in &removed {
            self.delete_entry_image(entry);
        }
        self.save_clipboard(&guard);
        drop(guard);
        self.emit(HostEvent::ClipboardChanged);
    }

    pub fn clipboard_trim_to_max(&self) {
        let mut guard = match self.inner.clipboard.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if self.trim_clipboard_records(&mut guard) {
            self.save_clipboard(&guard);
            drop(guard);
            self.emit(HostEvent::ClipboardChanged);
        }
    }

    pub fn clipboard_reload_local(&self) {
        let mut data: ClipboardData = store::load_json(&clipboard_path());
        data.ensure_version();
        if let Ok(mut guard) = self.inner.clipboard.lock() {
            *guard = data;
        }
        self.emit(HostEvent::ClipboardChanged);
    }

    // ===== 加解密配置 =====
    pub fn crypto_configs_snapshot(&self) -> CryptoConfigData {
        self.inner
            .crypto_configs
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn crypto_configs_for_algo(&self, algo: &str) -> Vec<CryptoConfig> {
        self.crypto_configs_snapshot()
            .configs
            .into_iter()
            .filter(|c| c.algo.eq_ignore_ascii_case(algo))
            .collect()
    }

    pub fn crypto_add_config(&self, config: CryptoConfig) -> Result<(), String> {
        let mut guard = self
            .inner
            .crypto_configs
            .lock()
            .map_err(|_| "state locked".to_string())?;
        let name = config.name.trim().to_lowercase();
        if guard
            .configs
            .iter()
            .any(|c| c.algo == config.algo && c.name.trim().to_lowercase() == name)
        {
            return Err("Tools.Enc.ConfigNameDuplicate".into());
        }
        let mut config = config;
        config.name = config.name.trim().to_string();
        if config.id.trim().is_empty() {
            config.id = store::new_id_simple();
        }
        guard.configs.push(config);
        save_crypto_configs(&guard);
        drop(guard);
        self.emit(HostEvent::CryptoConfigChanged);
        Ok(())
    }

    pub fn crypto_delete_config(&self, id: &str) {
        let mut guard = match self.inner.crypto_configs.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let before = guard.configs.len();
        guard.configs.retain(|c| c.id != id);
        if guard.configs.len() != before {
            save_crypto_configs(&guard);
            drop(guard);
            self.emit(HostEvent::CryptoConfigChanged);
        }
    }

    pub fn crypto_reload_local(&self) {
        let mut data: CryptoConfigData = store::load_json(&crypto_config_path());
        if data.version == 0 {
            data.version = 1;
        }
        if let Ok(mut guard) = self.inner.crypto_configs.lock() {
            *guard = data;
        }
        self.emit(HostEvent::CryptoConfigChanged);
    }

    // ===== 壁纸 =====
    pub fn wallpaper_record_snapshot(&self) -> WallpaperRecord {
        self.inner
            .wallpaper_record
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn wallpaper_reload_record(&self) {
        let record = wallpaper_service::load_record();
        if let Ok(mut guard) = self.inner.wallpaper_record.lock() {
            *guard = record;
        }
        self.emit(HostEvent::WallpaperChanged);
    }

    pub fn wallpaper_store_record(&self, record: WallpaperRecord) {
        if let Ok(mut guard) = self.inner.wallpaper_record.lock() {
            *guard = record.clone();
        }
        wallpaper_service::save_record(&record);
        self.emit(HostEvent::WallpaperChanged);
    }

    // ===== 更新状态 =====
    pub fn update_view(&self) -> UpdateView {
        let guard = self.inner.update.lock().unwrap();
        UpdateView {
            checking: guard.checking,
            downloading: guard.downloading,
            progress: guard.progress,
            downloading_version: guard.downloading_version.clone(),
            releases: guard.releases.clone(),
            latest: guard.latest.clone(),
            error: guard.error.clone(),
        }
    }

    pub fn set_update_checking(&self, checking: bool) {
        if let Ok(mut guard) = self.inner.update.lock() {
            guard.checking = checking;
            if checking {
                guard.error = None;
            }
        }
        self.emit(HostEvent::UpdateStateChanged);
    }

    pub fn set_update_result(
        &self,
        releases: Vec<crate::services::update_service::ReleaseInfo>,
        latest: Option<crate::services::update_service::ReleaseInfo>,
        error: Option<String>,
    ) {
        if let Ok(mut guard) = self.inner.update.lock() {
            guard.checking = false;
            guard.releases = releases;
            guard.latest = latest;
            guard.error = error;
        }
        self.emit(HostEvent::UpdateStateChanged);
    }

    pub fn set_update_downloading(&self, downloading: bool, progress: f64, version: &str) {
        if let Ok(mut guard) = self.inner.update.lock() {
            guard.downloading = downloading;
            guard.progress = progress;
            if !version.is_empty() {
                guard.downloading_version = version.to_string();
            }
        }
        self.emit(HostEvent::UpdateStateChanged);
    }

    pub fn check_updates_async(&self) {
        let host = self.clone();
        host.set_update_checking(true);
        std::thread::spawn(move || {
            let settings = host.settings_snapshot();
            match crate::services::update_service::check_for_updates(&settings) {
                Ok(list) => {
                    let latest = crate::services::update_service::latest_newer(&list);
                    host.set_update_result(list, latest, None);
                }
                Err(e) => host.set_update_result(Vec::new(), None, Some(e)),
            }
        });
    }

    /// 导入数据后重载所有服务。
    pub fn reload_all_after_import(&self) {
        self.reload_settings();
        self.reload_launcher();
        self.todo_reload_local();
        self.note_reload_local();
        self.clipboard_reload_local();
        self.crypto_reload_local();
        self.wallpaper_reload_record();
        // 若云同步启用，后台重新拉取
        let settings = self.settings_snapshot();
        if settings.todo_cloud_sync_enabled {
            self.todo_reload_cloud();
        }
        if settings.note_cloud_sync_enabled {
            self.note_reload_cloud();
        }
    }
}

fn save_crypto_configs(data: &CryptoConfigData) {
    store::save_json(&crypto_config_path(), data);
}

/// 应用开机自启设置（注册表或启动文件夹）。
pub fn apply_autostart_settings(settings: &AppSettings) {
    let exe = platform::current_exe_path();
    let exe_str = exe.to_string_lossy().to_string();
    let run_key = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let startup_dir = std::env::var_os("APPDATA").map(|base| {
        PathBuf::from(base)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Startup")
    });
    let startup_lnk = startup_dir
        .clone()
        .map(|d| d.join("Daen Launcher.lnk"));
    if !settings.auto_start {
        let _ = platform::reg_delete_value(platform::registry_hkcu(), run_key, "DaenLauncher");
        if let Some(lnk) = &startup_lnk {
            let _ = std::fs::remove_file(lnk);
        }
        return;
    }
    match settings.auto_start_mode {
        AutoStartMode::Registry => {
            if let Some(lnk) = &startup_lnk {
                let _ = std::fs::remove_file(lnk);
            }
            let value = format!("\"{exe_str}\"");
            let _ = platform::reg_set_string(
                platform::registry_hkcu(),
                run_key,
                "DaenLauncher",
                &value,
            );
        }
        AutoStartMode::StartupFolder => {
            let _ = platform::reg_delete_value(platform::registry_hkcu(), run_key, "DaenLauncher");
            if let Some(lnk) = &startup_lnk {
                if lnk.is_file() {
                    if let Some((target, _)) = platform::shell::resolve_lnk(&lnk.to_string_lossy())
                        && target.eq_ignore_ascii_case(&exe_str)
                    {
                        return;
                    }
                }
                if let Some(dir) = lnk.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let desc = try_host()
                    .map(|h| h.inner.config.app_description.clone())
                    .unwrap_or_default();
                let _ = platform::shell::create_lnk(
                    &lnk.to_string_lossy(),
                    &exe_str,
                    "",
                    exe.parent().map(|p| p.to_string_lossy().to_string()).as_deref(),
                    Some(&desc),
                );
            }
        }
    }
}
