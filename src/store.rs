//! 数据路径与原子 JSON 存储（兼容 C# 版 data 目录结构与 .bak 备份机制）。

use serde::{de::DeserializeOwned, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

pub struct DataPaths {
    pub root: PathBuf,
    pub fallback: bool,
}

static PATHS: OnceLock<DataPaths> = OnceLock::new();

fn paths() -> &'static DataPaths {
    PATHS.get_or_init(initialize)
}

pub fn data_root() -> PathBuf {
    paths().root.clone()
}

pub fn is_fallback() -> bool {
    paths().fallback
}

pub fn config_dir() -> PathBuf {
    data_root().join("config")
}
pub fn language_dir() -> PathBuf {
    data_root().join("language")
}
pub fn icon_dir() -> PathBuf {
    data_root().join("icon")
}
pub fn icon_system_dir() -> PathBuf {
    icon_dir().join("system")
}
pub fn icon_cache_dir() -> PathBuf {
    icon_dir().join("cache")
}
pub fn launcher_dir() -> PathBuf {
    data_root().join("launcher")
}
pub fn todo_dir() -> PathBuf {
    data_root().join("todo")
}
pub fn note_dir() -> PathBuf {
    data_root().join("note")
}
pub fn clipboard_dir() -> PathBuf {
    data_root().join("clipboard")
}
pub fn clipboard_images_dir() -> PathBuf {
    clipboard_dir().join("images")
}
pub fn tools_dir() -> PathBuf {
    data_root().join("tools")
}
pub fn update_dir() -> PathBuf {
    data_root().join("update")
}
pub fn wallpaper_dir() -> PathBuf {
    data_root().join("wallpaper")
}
pub fn wallpaper_cache_dir() -> PathBuf {
    wallpaper_dir().join("cache")
}
pub fn wallpaper_image_dir() -> PathBuf {
    wallpaper_dir().join("image")
}

pub fn local_app_data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn initialize() -> DataPaths {
    // 单文件/普通 exe 都用真实 exe 所在目录。
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    let primary = exe_dir.join("data");
    let (root, fallback) = if try_ensure_writable(&primary) {
        (primary, false)
    } else {
        let fb = local_app_data_dir().join("DaenLauncher").join("data");
        let _ = fs::create_dir_all(&fb);
        (fb, true)
    };
    for dir in [
        root.join("config"),
        root.join("language"),
        root.join("icon").join("system"),
        root.join("icon").join("cache"),
        root.join("launcher"),
        root.join("todo"),
        root.join("note"),
        root.join("clipboard"),
        root.join("clipboard").join("images"),
        root.join("tools"),
        root.join("update"),
        root.join("wallpaper"),
        root.join("wallpaper").join("cache"),
        root.join("wallpaper").join("image"),
    ] {
        let _ = fs::create_dir_all(dir);
    }
    DataPaths { root, fallback }
}

fn try_ensure_writable(path: &Path) -> bool {
    if fs::create_dir_all(path).is_err() {
        return false;
    }
    let probe = path.join(".write_test");
    match fs::write(&probe, "ok") {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// 每个文件路径一把互斥锁，保证同文件读写串行。
static FILE_LOCKS: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();

fn lock_for(path: &Path) -> Arc<Mutex<()>> {
    let map = FILE_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let key = path.to_string_lossy().to_string();
    let mut guard = map.lock().unwrap();
    guard
        .entry(key)
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

fn corrupt_suffix() -> String {
    chrono::Local::now().format("%Y%m%d%H%M%S").to_string()
}

/// 读取 JSON；缺失返回默认值，损坏时备份为 `.corrupt.<时间>` 并返回默认值；
/// 主文件缺失但有 `.bak` 时自动从备份恢复。
pub fn load_json<T: DeserializeOwned + Default>(path: &Path) -> T {
    let lock = lock_for(path);
    let _guard = lock.lock().unwrap();
    if !path.exists() {
        let bak = PathBuf::from(format!("{}.bak", path.display()));
        if bak.exists() {
            let _ = fs::copy(&bak, path);
        }
    }
    if !path.exists() {
        return T::default();
    }
    match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<T>(&text) {
            Ok(value) => value,
            Err(_) => {
                let corrupt = format!("{}.corrupt.{}", path.display(), corrupt_suffix());
                let _ = fs::copy(path, corrupt);
                T::default()
            }
        },
        Err(_) => T::default(),
    }
}

/// 原子保存 JSON：写临时文件 -> 备份旧文件为 .bak -> 替换，带重试。
pub fn save_json<T: Serialize>(path: &Path, data: &T) {
    let lock = lock_for(path);
    let _guard = lock.lock().unwrap();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let json = match serde_json::to_string_pretty(data) {
        Ok(j) => j,
        Err(_) => return,
    };
    for attempt in 1..=4u64 {
        let tmp = PathBuf::from(format!(
            "{}.{}.tmp",
            path.display(),
            uuid::Uuid::new_v4().simple()
        ));
        let result = (|| -> std::io::Result<()> {
            fs::write(&tmp, &json)?;
            if path.exists() {
                let bak = PathBuf::from(format!("{}.bak", path.display()));
                let _ = fs::copy(path, &bak);
            }
            fs::rename(&tmp, path)?;
            Ok(())
        })();
        match result {
            Ok(()) => return,
            Err(_) if attempt < 4 => {
                let _ = fs::remove_file(&tmp);
                std::thread::sleep(Duration::from_millis(40 * attempt));
            }
            Err(_) => {
                let _ = fs::remove_file(&tmp);
                return;
            }
        }
    }
}

/// 生成 32 位无横杠 GUID 字符串（待办/随手记/剪贴板 ID 格式）。
pub fn new_id_simple() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// 生成标准带横杠 GUID 字符串（分类/子分类/项目 ID 格式）。
pub fn new_guid() -> String {
    uuid::Uuid::new_v4().to_string()
}
