//! 数据模型：与 C# 版本 `data/*.json` 的字段名、枚举字符串保持完全兼容。
//! 所有持久化结构均使用 PascalCase 字段名，枚举序列化为同名字符串。

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

fn default_now() -> DateTime<Local> {
    Local::now()
}

/// 应用静态信息（来自内嵌 appconfig.json）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AppConfig {
    pub app_name: String,
    pub app_description: String,
    pub website_url: String,
    pub open_source_url: String,
    pub qq_group: String,
    pub qq_group_link: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            app_name: "Daen Launcher".into(),
            app_description: "Daen的Windows快捷启动工具".into(),
            website_url: "https://github.com/daenmax/daen-launcher".into(),
            open_source_url: "https://github.com/daenmax/daen-launcher".into(),
            qq_group: String::new(),
            qq_group_link: String::new(),
        }
    }
}

impl AppConfig {
    pub fn embedded() -> Self {
        serde_json::from_str(include_str!("../assets/appconfig.json"))
            .unwrap_or_else(|_| Self::default())
    }
}

/// 启动器项目类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LauncherItemType {
    #[default]
    Exe,
    Lnk,
    Folder,
    File,
    Url,
    Uwp,
    Protocol,
}

impl LauncherItemType {
    pub const ALL: [LauncherItemType; 7] = [
        Self::Exe,
        Self::Lnk,
        Self::Folder,
        Self::File,
        Self::Url,
        Self::Uwp,
        Self::Protocol,
    ];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Exe => "Main.ItemType.Exe",
            Self::Lnk => "Main.ItemType.Lnk",
            Self::Folder => "Main.ItemType.Folder",
            Self::File => "Main.ItemType.File",
            Self::Url => "Main.ItemType.Url",
            Self::Uwp => "Main.ItemType.Uwp",
            Self::Protocol => "Main.ItemType.Protocol",
        }
    }
}

/// 项目路径公共常量。
pub const UWP_PATH_PREFIX: &str = "shell:AppsFolder\\";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct LauncherCategory {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub sub_categories: Vec<LauncherSubCategory>,
}

impl Default for LauncherCategory {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: String::new(),
            icon: String::new(),
            sub_categories: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct LauncherSubCategory {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub items: Vec<LauncherItem>,
}

impl Default for LauncherSubCategory {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: String::new(),
            icon: String::new(),
            items: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct LauncherItem {
    pub id: String,
    pub name: String,
    pub path: String,
    #[serde(rename = "Type")]
    pub item_type: LauncherItemType,
    pub remark: String,
    pub arguments: String,
    pub run_as_admin: bool,
    pub icon_file: Option<String>,
    /// 运行时路径失效标记，不写入 JSON。
    #[serde(skip)]
    pub is_missing: bool,
}

impl Default for LauncherItem {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: String::new(),
            path: String::new(),
            item_type: LauncherItemType::Exe,
            remark: String::new(),
            arguments: String::new(),
            run_as_admin: false,
            icon_file: None,
            is_missing: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct LauncherData {
    pub categories: Vec<LauncherCategory>,
}

// ===== 设置 =====

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AutoStartMode {
    #[default]
    Registry,
    StartupFolder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ProxyMode {
    None,
    #[default]
    System,
    Http,
    Socks5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UpdateChannel {
    GitHubRaw,
    #[default]
    GitHubProxy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// 窗口背景材质（参照 Arke 的 4 种背景质感）。
/// 旧数据里的 "Acrylic"/"Mica" 保持兼容；新增 "MicaAlt" 与 "Solid"。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BackdropKind {
    #[default]
    Acrylic,
    Mica,
    MicaAlt,
    Solid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StartBehavior {
    #[default]
    Show,
    Hide,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ShowPosition {
    #[default]
    FollowMouse,
    Center,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    LastPosition,
}

impl ShowPosition {
    pub const ALL: [ShowPosition; 7] = [
        Self::FollowMouse,
        Self::Center,
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
        Self::LastPosition,
    ];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::FollowMouse => "Settings.ShowPosition.FollowMouse",
            Self::Center => "Settings.ShowPosition.Center",
            Self::TopLeft => "Settings.ShowPosition.TopLeft",
            Self::TopRight => "Settings.ShowPosition.TopRight",
            Self::BottomLeft => "Settings.ShowPosition.BottomLeft",
            Self::BottomRight => "Settings.ShowPosition.BottomRight",
            Self::LastPosition => "Settings.ShowPosition.LastPosition",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ItemActivateMode {
    #[default]
    SingleClick,
    DoubleClick,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AfterLaunchBehavior {
    #[default]
    Hide,
    Show,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ItemLayoutMode {
    #[default]
    Grid,
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CategoryIconPosition {
    #[default]
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ItemHorizontalAlignment {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ItemTextPosition {
    #[default]
    Below,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SideMouseButton {
    #[default]
    Back,
    Forward,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SubCategoryStyle {
    #[default]
    Tab,
    Card,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SubCategoryTabVisualStyle {
    Classic,
    #[default]
    Highlight,
}

/// 用户设置 `data/config/settings.json`。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AppSettings {
    pub language: String,
    pub auto_start: bool,
    pub auto_start_mode: AutoStartMode,
    pub proxy_mode: ProxyMode,
    pub proxy_host: String,
    pub proxy_port: i32,
    pub proxy_username: String,
    pub proxy_password: String,
    pub start_behavior: StartBehavior,
    pub auto_check_update: bool,
    pub auto_download_update: bool,
    pub update_channel: UpdateChannel,
    pub auxiliary_visible: Vec<String>,

    pub theme: ThemeMode,
    pub backdrop: BackdropKind,
    pub custom_title: String,

    pub trigger_side_button: bool,
    pub side_button: SideMouseButton,
    pub trigger_middle_button: bool,
    pub trigger_desktop_double_click: bool,
    pub trigger_taskbar_double_click: bool,
    pub trigger_ctrl_twice: bool,
    pub trigger_alt_twice: bool,
    pub trigger_hotkey: bool,
    pub hotkey_modifiers: i32,
    pub hotkey_virtual_key: i32,
    pub hotkey_text: String,

    pub always_on_top: bool,
    pub lock_size: bool,
    pub lock_icons: bool,
    pub show_position: ShowPosition,
    pub item_activate_mode: ItemActivateMode,
    pub after_launch: AfterLaunchBehavior,

    pub sub_category_style: SubCategoryStyle,
    pub category_icon_size: f64,
    pub category_text_size: f64,
    pub sub_category_icon_size: f64,
    pub sub_category_text_size: f64,
    pub item_layout: ItemLayoutMode,
    pub item_cell_text_chars: f64,
    pub item_icon_size: f64,
    pub item_text_size: f64,
    pub item_text_max_lines: i32,
    pub item_content_alignment: ItemHorizontalAlignment,
    pub item_horizontal_spacing: f64,
    pub item_vertical_spacing: f64,
    pub item_text_position: ItemTextPosition,

    pub window_width: f64,
    pub window_height: f64,
    pub left_pane_width: f64,
    pub settings_window_width: f64,
    pub settings_window_height: f64,
    pub category_icon_position: CategoryIconPosition,
    pub category_alignment: ItemHorizontalAlignment,

    pub todo_cloud_sync_enabled: bool,
    pub todo_note_name: String,
    pub todo_note_pwd: String,
    pub todo_trigger_hotkey: bool,
    pub todo_hotkey_modifiers: i32,
    pub todo_hotkey_virtual_key: i32,
    pub todo_hotkey_text: String,
    pub todo_always_on_top: bool,
    pub todo_lock_size: bool,
    pub todo_important_color: String,
    pub todo_show_position: ShowPosition,
    pub sub_category_tab_visual: SubCategoryTabVisualStyle,

    pub note_cloud_sync_enabled: bool,
    pub note_sync_name: String,
    pub note_sync_pwd: String,
    pub note_trigger_hotkey: bool,
    pub note_hotkey_modifiers: i32,
    pub note_hotkey_virtual_key: i32,
    pub note_hotkey_text: String,
    pub note_always_on_top: bool,
    pub note_lock_size: bool,
    pub note_show_position: ShowPosition,
    pub note_window_width: f64,
    pub note_window_height: f64,
    pub note_left_pane_width: f64,
    pub note_last_window_x: i32,
    pub note_last_window_y: i32,
    pub last_window_x: i32,
    pub last_window_y: i32,
    pub todo_last_window_x: i32,
    pub todo_last_window_y: i32,

    pub clipboard_enabled: bool,
    pub clipboard_max_records: i32,
    pub clipboard_trigger_hotkey: bool,
    pub clipboard_hotkey_modifiers: i32,
    pub clipboard_hotkey_virtual_key: i32,
    pub clipboard_hotkey_text: String,
    pub clipboard_always_on_top: bool,
    pub clipboard_lock_size: bool,
    pub clipboard_show_position: ShowPosition,
    pub clipboard_window_width: f64,
    pub clipboard_window_height: f64,
    pub clipboard_last_window_x: i32,
    pub clipboard_last_window_y: i32,

    pub tools_trigger_hotkey: bool,
    pub tools_hotkey_modifiers: i32,
    pub tools_hotkey_virtual_key: i32,
    pub tools_hotkey_text: String,
    pub tools_always_on_top: bool,
    pub tools_lock_size: bool,
    pub tools_show_position: ShowPosition,
    pub tools_window_width: f64,
    pub tools_window_height: f64,
    pub tools_last_window_x: i32,
    pub tools_last_window_y: i32,

    pub wallpaper_size: String,
    pub wallpaper_style: String,
    pub wallpaper_source: String,
    pub wallpaper_download_host: String,
    pub wallpaper_auto_change_daily: bool,
    pub wallpaper_save_local: bool,
    pub wallpaper_save_dir: String,
    pub wallpaper_trigger_hotkey: bool,
    pub wallpaper_hotkey_modifiers: i32,
    pub wallpaper_hotkey_virtual_key: i32,
    pub wallpaper_hotkey_text: String,
    pub wallpaper_always_on_top: bool,
    pub wallpaper_lock_size: bool,
    pub wallpaper_show_position: ShowPosition,
    pub wallpaper_window_width: f64,
    pub wallpaper_window_height: f64,
    pub wallpaper_last_window_x: i32,
    pub wallpaper_last_window_y: i32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: String::new(),
            auto_start: true,
            auto_start_mode: AutoStartMode::Registry,
            proxy_mode: ProxyMode::System,
            proxy_host: String::new(),
            proxy_port: 0,
            proxy_username: String::new(),
            proxy_password: String::new(),
            start_behavior: StartBehavior::Show,
            auto_check_update: true,
            auto_download_update: false,
            update_channel: UpdateChannel::GitHubProxy,
            auxiliary_visible: vec!["todo".into(), "note".into(), "clipboard".into()],
            theme: ThemeMode::System,
            backdrop: BackdropKind::Acrylic,
            custom_title: String::new(),
            trigger_side_button: false,
            side_button: SideMouseButton::Back,
            trigger_middle_button: false,
            trigger_desktop_double_click: false,
            trigger_taskbar_double_click: false,
            trigger_ctrl_twice: false,
            trigger_alt_twice: false,
            trigger_hotkey: false,
            hotkey_modifiers: 0x0001,
            hotkey_virtual_key: 0x31,
            hotkey_text: "Alt+1".into(),
            always_on_top: true,
            lock_size: false,
            lock_icons: false,
            show_position: ShowPosition::FollowMouse,
            item_activate_mode: ItemActivateMode::SingleClick,
            after_launch: AfterLaunchBehavior::Hide,
            sub_category_style: SubCategoryStyle::Tab,
            category_icon_size: 20.0,
            category_text_size: 14.0,
            sub_category_icon_size: 18.0,
            sub_category_text_size: 14.0,
            item_layout: ItemLayoutMode::Grid,
            item_cell_text_chars: 6.0,
            item_icon_size: 32.0,
            item_text_size: 14.0,
            item_text_max_lines: 1,
            item_content_alignment: ItemHorizontalAlignment::Center,
            item_horizontal_spacing: 12.0,
            item_vertical_spacing: 8.0,
            item_text_position: ItemTextPosition::Below,
            window_width: 920.0,
            window_height: 640.0,
            left_pane_width: 200.0,
            settings_window_width: 860.0,
            settings_window_height: 640.0,
            category_icon_position: CategoryIconPosition::Left,
            category_alignment: ItemHorizontalAlignment::Left,
            todo_cloud_sync_enabled: false,
            todo_note_name: String::new(),
            todo_note_pwd: String::new(),
            todo_trigger_hotkey: false,
            todo_hotkey_modifiers: 0x0001,
            todo_hotkey_virtual_key: 0x32,
            todo_hotkey_text: "Alt+2".into(),
            todo_always_on_top: true,
            todo_lock_size: false,
            todo_important_color: "yellow".into(),
            todo_show_position: ShowPosition::Center,
            sub_category_tab_visual: SubCategoryTabVisualStyle::Highlight,
            note_cloud_sync_enabled: false,
            note_sync_name: String::new(),
            note_sync_pwd: String::new(),
            note_trigger_hotkey: false,
            note_hotkey_modifiers: 0x0001,
            note_hotkey_virtual_key: 0x33,
            note_hotkey_text: "Alt+3".into(),
            note_always_on_top: true,
            note_lock_size: false,
            note_show_position: ShowPosition::Center,
            note_window_width: 720.0,
            note_window_height: 560.0,
            note_left_pane_width: 230.0,
            note_last_window_x: -1,
            note_last_window_y: -1,
            last_window_x: -1,
            last_window_y: -1,
            todo_last_window_x: -1,
            todo_last_window_y: -1,
            clipboard_enabled: false,
            clipboard_max_records: 60,
            clipboard_trigger_hotkey: false,
            clipboard_hotkey_modifiers: 0x0001,
            clipboard_hotkey_virtual_key: 0x34,
            clipboard_hotkey_text: "Alt+4".into(),
            clipboard_always_on_top: true,
            clipboard_lock_size: false,
            clipboard_show_position: ShowPosition::Center,
            clipboard_window_width: 480.0,
            clipboard_window_height: 640.0,
            clipboard_last_window_x: -1,
            clipboard_last_window_y: -1,
            tools_trigger_hotkey: false,
            tools_hotkey_modifiers: 0x0001,
            tools_hotkey_virtual_key: 0x35,
            tools_hotkey_text: "Alt+5".into(),
            tools_always_on_top: true,
            tools_lock_size: false,
            tools_show_position: ShowPosition::Center,
            tools_window_width: 1020.0,
            tools_window_height: 680.0,
            tools_last_window_x: -1,
            tools_last_window_y: -1,
            wallpaper_size: "1080P".into(),
            wallpaper_style: "stretch".into(),
            wallpaper_source: "official".into(),
            wallpaper_download_host: "general".into(),
            wallpaper_auto_change_daily: false,
            wallpaper_save_local: false,
            wallpaper_save_dir: String::new(),
            wallpaper_trigger_hotkey: false,
            wallpaper_hotkey_modifiers: 0x0001,
            wallpaper_hotkey_virtual_key: 0x36,
            wallpaper_hotkey_text: "Alt+6".into(),
            wallpaper_always_on_top: true,
            wallpaper_lock_size: false,
            wallpaper_show_position: ShowPosition::Center,
            wallpaper_window_width: 960.0,
            wallpaper_window_height: 640.0,
            wallpaper_last_window_x: -1,
            wallpaper_last_window_y: -1,
        }
    }
}

impl AppSettings {
    pub const DEFAULT_ITEM_ICON_SIZE: f64 = 32.0;
    pub const DEFAULT_ITEM_TEXT_SIZE: f64 = 14.0;
    pub const DEFAULT_ITEM_HORIZONTAL_SPACING: f64 = 12.0;
    pub const DEFAULT_ITEM_VERTICAL_SPACING: f64 = 8.0;
    pub const DEFAULT_ITEM_CELL_TEXT_CHARS: f64 = 6.0;
    pub const MIN_ITEM_CELL_TEXT_CHARS: f64 = 1.0;
    pub const MAX_ITEM_CELL_TEXT_CHARS: f64 = 30.0;
    pub const ITEM_CELL_MIN_CONTENT_WIDTH: f64 = 48.0;
    pub const ITEM_BUTTON_PADDING: f64 = 6.0;
    pub const ITEM_BUTTON_BORDER_THICKNESS: f64 = 1.0;
    pub const ITEM_BUTTON_CHROME_WIDTH: f64 =
        (Self::ITEM_BUTTON_PADDING + Self::ITEM_BUTTON_BORDER_THICKNESS) * 2.0;

    pub const DEFAULT_WINDOW_WIDTH: f64 = 920.0;
    pub const DEFAULT_WINDOW_HEIGHT: f64 = 640.0;
    pub const DEFAULT_SETTINGS_WINDOW_WIDTH: f64 = 860.0;
    pub const DEFAULT_SETTINGS_WINDOW_HEIGHT: f64 = 640.0;
    pub const DEFAULT_NOTE_WINDOW_WIDTH: f64 = 720.0;
    pub const DEFAULT_NOTE_WINDOW_HEIGHT: f64 = 560.0;
    pub const DEFAULT_CLIPBOARD_WINDOW_WIDTH: f64 = 480.0;
    pub const DEFAULT_CLIPBOARD_WINDOW_HEIGHT: f64 = 640.0;
    pub const DEFAULT_TOOLS_WINDOW_WIDTH: f64 = 1020.0;
    pub const DEFAULT_TOOLS_WINDOW_HEIGHT: f64 = 680.0;
    pub const DEFAULT_WALLPAPER_WINDOW_WIDTH: f64 = 960.0;
    pub const DEFAULT_WALLPAPER_WINDOW_HEIGHT: f64 = 640.0;
    pub const MIN_REMEMBERED_WINDOW_WIDTH: f64 = 200.0;
    pub const MIN_REMEMBERED_WINDOW_HEIGHT: f64 = 120.0;
    pub const WINDOW_POSITION_NOT_SET: i32 = -1;

    /// 项目格子宽度（逻辑像素），由字号、图标、间距与每格字符数共同决定。
    pub fn compute_item_cell_width(&self) -> f64 {
        let chars = if self.item_cell_text_chars <= 0.0 {
            Self::DEFAULT_ITEM_CELL_TEXT_CHARS
        } else {
            self.item_cell_text_chars
                .clamp(Self::MIN_ITEM_CELL_TEXT_CHARS, Self::MAX_ITEM_CELL_TEXT_CHARS)
        };
        let text_width = if self.item_text_size > 0.0 {
            self.item_text_size * chars
        } else {
            0.0
        };
        let icon_width = if self.item_icon_size > 0.0 {
            self.item_icon_size
        } else {
            0.0
        };
        let mut content_width = icon_width.max(text_width);
        if content_width <= 0.0 {
            content_width = Self::ITEM_CELL_MIN_CONTENT_WIDTH;
        }
        content_width
            + Self::ITEM_BUTTON_CHROME_WIDTH
            + self.item_horizontal_spacing
    }
}

// ===== 待办 =====

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct TodoItem {
    pub id: String,
    pub text: String,
    pub notes: String,
    pub is_completed: bool,
    pub is_important: bool,
    pub color: String,
    pub due_date: Option<DateTime<Local>>,
    pub completed_at: Option<DateTime<Local>>,
    pub created_at: DateTime<Local>,
}

impl Default for TodoItem {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().simple().to_string(),
            text: String::new(),
            notes: String::new(),
            is_completed: false,
            is_important: false,
            color: String::new(),
            due_date: None,
            completed_at: None,
            created_at: default_now(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct TodoData {
    pub version: i32,
    pub items: Vec<TodoItem>,
}

impl TodoData {
    pub fn new() -> Self {
        Self {
            version: 1,
            items: Vec::new(),
        }
    }
    pub fn ensure_version(&mut self) {
        if self.version == 0 {
            self.version = 1;
        }
    }
}

/// 待办颜色标记。
pub struct TodoColors;

impl TodoColors {
    pub const NONE: &'static str = "";
    pub const ALL: [&'static str; 8] = [
        "red", "orange", "yellow", "green", "teal", "blue", "purple", "pink",
    ];
    pub fn hex(marker: &str) -> &'static str {
        match marker {
            "red" => "#E5484D",
            "orange" => "#F76B15",
            "yellow" => "#F5C13C",
            "green" => "#2FA85F",
            "teal" => "#12A5B8",
            "blue" => "#3E63DD",
            "purple" => "#8E4EC6",
            "pink" => "#D6409F",
            _ => "#8A8F98",
        }
    }
    pub fn normalize(marker: &str) -> String {
        let m = marker.trim().to_lowercase();
        if Self::ALL.contains(&m.as_str()) {
            m
        } else {
            Self::NONE.to_string()
        }
    }
}

// ===== 随手记 =====

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct NoteItem {
    pub id: String,
    pub title: String,
    pub text: String,
    pub color: String,
    pub is_pinned: bool,
    pub created_at: DateTime<Local>,
}

impl Default for NoteItem {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().simple().to_string(),
            title: String::new(),
            text: String::new(),
            color: String::new(),
            is_pinned: false,
            created_at: default_now(),
        }
    }
}

impl NoteItem {
    pub const CLOUD_ENTRY_PREFIX: &'static str = "DaenLauncher-Note-";
    pub fn cloud_entry_title(&self) -> String {
        format!("{}{}", Self::CLOUD_ENTRY_PREFIX, self.id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct NoteData {
    pub version: i32,
    pub notes: Vec<NoteItem>,
}

impl NoteData {
    pub fn new() -> Self {
        Self {
            version: 1,
            notes: Vec::new(),
        }
    }
    pub fn ensure_version(&mut self) {
        if self.version == 0 {
            self.version = 1;
        }
    }
}

// ===== 剪贴板 =====

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ClipboardEntryKind {
    #[default]
    Text,
    Image,
    Files,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ClipboardEntry {
    pub id: String,
    pub kind: ClipboardEntryKind,
    pub text: String,
    pub image_path: String,
    pub image_width: i32,
    pub image_height: i32,
    pub image_hash: String,
    pub file_paths: Vec<String>,
    pub created_at: DateTime<Local>,
}

impl Default for ClipboardEntry {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().simple().to_string(),
            kind: ClipboardEntryKind::Text,
            text: String::new(),
            image_path: String::new(),
            image_width: 0,
            image_height: 0,
            image_hash: String::new(),
            file_paths: Vec::new(),
            created_at: default_now(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct ClipboardData {
    pub version: i32,
    pub items: Vec<ClipboardEntry>,
    pub archives: Vec<ClipboardEntry>,
}

impl ClipboardData {
    pub fn new() -> Self {
        Self {
            version: 1,
            items: Vec::new(),
            archives: Vec::new(),
        }
    }
    pub fn ensure_version(&mut self) {
        if self.version == 0 {
            self.version = 1;
        }
    }
}

// ===== 必应壁纸 =====

pub struct WallpaperConstants;

impl WallpaperConstants {
    pub const SIZE_1080P: &'static str = "1080P";
    pub const SIZE_4K: &'static str = "4K";
    pub const SUFFIX_1080P: &'static str = "_1920x1080.jpg";
    pub const SUFFIX_4K: &'static str = "_UHD.jpg";
    pub const SOURCE_OFFICIAL: &'static str = "official";
    pub const SOURCE_BITURL: &'static str = "biturl";
    pub const HOST_GENERAL: &'static str = "general";
    pub const HOST_CHINA: &'static str = "china";
    pub const HOST_GLOBAL: &'static str = "global";
    pub const URL_GENERAL: &'static str = "https://www.bing.com";
    pub const URL_CHINA: &'static str = "https://cn.bing.com";
    pub const URL_GLOBAL: &'static str = "https://global.bing.com";
    pub const OFFICIAL_API_URL: &'static str =
        "https://cn.bing.com/HPImageArchive.aspx?format=js&idx=0&n=1&mkt=zh-CN";
    pub const BITURL_API_URL_FORMAT: &'static str =
        "https://bing.biturl.top/?resolution={0}&format=json&index=0&mkt=zh-CN";
    pub const BITURL_RESOLUTION_1080P: &'static str = "1920";
    pub const BITURL_RESOLUTION_4K: &'static str = "UHD";
    pub const IMAGE_PATH_MARK: &'static str = "/th?id=";
    pub const STYLE_STRETCH: &'static str = "stretch";
    pub const STYLE_FIT: &'static str = "fit";
    pub const STYLE_FILL: &'static str = "fill";
    pub const STYLE_TILE: &'static str = "tile";
    pub const STYLE_CENTER: &'static str = "center";
    pub const STYLE_SPAN: &'static str = "span";
    pub const REGISTRY_STYLE_STRETCH: &'static str = "2";
    pub const REGISTRY_STYLE_FIT: &'static str = "6";
    pub const REGISTRY_STYLE_FILL: &'static str = "10";
    pub const REGISTRY_STYLE_CENTER_OR_TILE: &'static str = "0";
    pub const REGISTRY_STYLE_SPAN: &'static str = "22";
    pub const TILE_ON: &'static str = "1";
    pub const TILE_OFF: &'static str = "0";
    pub const RECORD_FILE_NAME: &'static str = "record.json";
    pub const CACHE_DIR_NAME: &'static str = "cache";
    pub const DEFAULT_IMAGE_DIR_NAME: &'static str = "image";
    pub const RECORD_DATE_FORMAT: &'static str = "yyyyMMdd";
    pub const APPLIED_AT_FORMAT: &'static str = "yyyy-MM-dd HH:mm:ss";
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct WallpaperRecord {
    pub last_change_date: String,
    pub end_date: String,
    pub copyright: String,
    pub image_url: String,
    pub size_text: String,
    pub applied_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct WallpaperInfo {
    pub start_date: String,
    pub end_date: String,
    pub copyright: String,
    pub image_url: String,
    pub size_text: String,
}

impl WallpaperInfo {
    pub fn file_name(&self) -> String {
        format!("{}_{}.jpg", self.end_date, self.size_text)
    }
}

// ===== 加解密配置 =====

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct CryptoConfig {
    pub id: String,
    pub name: String,
    pub algo: String,
    pub text_format: String,
    pub mode: String,
    pub key: String,
    pub key_format: String,
    pub iv: String,
    pub iv_format: String,
    pub padding: String,
    pub output_format: String,
    pub upper: bool,
}

impl Default for CryptoConfig {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().simple().to_string(),
            name: String::new(),
            algo: "sm4".into(),
            text_format: "Tools.Enc.Utf8".into(),
            mode: "Tools.Enc.CBC".into(),
            key: String::new(),
            key_format: "Tools.Enc.Utf8".into(),
            iv: String::new(),
            iv_format: "Tools.Enc.Utf8".into(),
            padding: "Tools.Enc.Pkcs7".into(),
            output_format: "Tools.Enc.Hex".into(),
            upper: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct CryptoConfigData {
    pub version: i32,
    pub configs: Vec<CryptoConfig>,
}

impl CryptoConfigData {
    pub fn new() -> Self {
        Self {
            version: 1,
            configs: Vec::new(),
        }
    }
}

// ===== 辅助功能 =====

pub struct AuxiliaryFeature {
    pub id: &'static str,
    pub name_key: &'static str,
}

pub const AUXILIARY_FEATURES: [AuxiliaryFeature; 5] = [
    AuxiliaryFeature {
        id: "todo",
        name_key: "Main.Todo",
    },
    AuxiliaryFeature {
        id: "note",
        name_key: "Main.Note",
    },
    AuxiliaryFeature {
        id: "clipboard",
        name_key: "Main.Clipboard",
    },
    AuxiliaryFeature {
        id: "tools",
        name_key: "Main.Tools",
    },
    AuxiliaryFeature {
        id: "wallpaper",
        name_key: "Main.Wallpaper",
    },
];

pub const AUXILIARY_MAX_VISIBLE: usize = 3;

/// 统一处理路径：把 `shell:AppsFolder\...` 等特殊路径原样保留。
pub fn normalize_path(path: &str) -> String {
    let trimmed = path.trim();
    let trimmed = trimmed.trim_matches('"');
    trimmed.to_string()
}

/// 是否是 UWP 应用路径。
pub fn is_uwp_path(path: &str) -> bool {
    path.starts_with(UWP_PATH_PREFIX)
}

/// 去扩展名，返回文件名主体。
pub fn file_stem(path: &str) -> String {
    PathBuf::from(path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}

pub fn file_name(path: &str) -> String {
    PathBuf::from(path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}
