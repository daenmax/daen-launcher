//! 数据导出 / 导入 / 删除（打包 zip，导入前自动备份 data 根目录）。

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const DATA_KEYS: [(&str, &[&str]); 7] = [
    ("config", &["config", "language", "icon"]),
    ("launcher", &["launcher"]),
    ("todo", &["todo"]),
    ("note", &["note"]),
    ("clipboard", &["clipboard"]),
    ("wallpaper", &["wallpaper"]),
    ("tools", &["tools"]),
];

/// “删除数据”界面可勾选的项目（不含 tools）。
pub const DELETE_KEYS: [&str; 6] = ["config", "launcher", "todo", "note", "clipboard", "wallpaper"];

pub fn folders_for_key(key: &str) -> &'static [&'static str] {
    for (k, folders) in DATA_KEYS {
        if k == key {
            return folders;
        }
    }
    &[]
}

fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_files(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

fn remove_dir_recursive(path: &Path) {
    let _ = std::fs::remove_dir_all(path);
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    if !src.is_dir() {
        return;
    }
    let _ = std::fs::create_dir_all(dst);
    let Ok(entries) = std::fs::read_dir(src) else {
        return;
    };
    for entry in entries.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to);
        } else if from.is_file() {
            let _ = std::fs::copy(&from, &to);
        }
    }
}

/// 导出选中数据到 zip。zip 内路径统一以 `data/` 开头。
pub fn export_data(zip_path: &str, selected: &[String]) -> Result<(), String> {
    let root = crate::store::data_root();
    let mut final_path = zip_path.to_string();
    if !final_path.to_lowercase().ends_with(".zip") {
        final_path.push_str(".zip");
    }
    let file = std::fs::File::create(&final_path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut folders: Vec<&str> = Vec::new();
    for key in selected {
        for folder in folders_for_key(key) {
            if !folders.contains(folder) {
                folders.push(folder);
            }
        }
    }
    let mut files = Vec::new();
    for folder in folders {
        let dir = root.join(folder);
        if dir.is_dir() {
            walk_files(&dir, &mut files);
        }
    }
    for file_path in files {
        let Ok(relative) = file_path.strip_prefix(&root) else {
            continue;
        };
        let entry_name = format!(
            "data/{}",
            relative.to_string_lossy().replace('\\', "/")
        );
        let mut f = std::fs::File::open(&file_path).map_err(|e| e.to_string())?;
        zip.start_file(entry_name, options)
            .map_err(|e| e.to_string())?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        zip.write_all(&buf).map_err(|e| e.to_string())?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// 分析 zip 中包含哪些可导入数据项。
pub fn analyze_zip(zip_path: &str) -> Result<Vec<String>, String> {
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut segments = std::collections::HashSet::new();
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().replace('\\', "/");
        let lower = name.to_lowercase();
        if !lower.starts_with("data/") {
            continue;
        }
        let rest = &name[5..];
        if let Some(segment) = rest.split('/').next() {
            if !segment.is_empty() {
                segments.insert(segment.to_lowercase());
            }
        }
    }
    let mut keys = Vec::new();
    for (key, folders) in DATA_KEYS {
        if folders
            .iter()
            .any(|folder| segments.contains(&folder.to_lowercase()))
        {
            keys.push(key.to_string());
        }
    }
    Ok(keys)
}

/// 导入：先备份整个 data 根目录，删除选中数据目录，再解压 zip 中全部 `data/` 条目。
pub fn import_data(zip_path: &str, selected: &[String]) -> Result<(), String> {
    let root = crate::store::data_root();
    // 1) 备份
    if root.exists() {
        let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
        let backup = PathBuf::from(format!("{}_{}", root.display(), stamp));
        copy_dir_recursive(&root, &backup);
    }
    // 2) 删除选中项对应目录
    for key in selected {
        for folder in folders_for_key(key) {
            remove_dir_recursive(&root.join(folder));
        }
    }
    // 3) 解压 zip 中的 data/ 条目
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let raw_name = entry.name().replace('\\', "/");
        let lower = raw_name.to_lowercase();
        if !lower.starts_with("data/") {
            continue;
        }
        let rest = &raw_name[5..];
        if rest.is_empty() || raw_name.ends_with('/') {
            continue;
        }
        // 过滤路径穿越
        let mut dest = root.clone();
        let mut safe = true;
        for part in rest.split('/') {
            if part.is_empty() || part == "." || part == ".." {
                safe = false;
                break;
            }
            dest.push(part);
        }
        if !safe {
            continue;
        }
        if let Some(parent) = dest.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        std::fs::write(&dest, &buf).map_err(|e| e.to_string())?;
    }
    // 重新确保标准目录存在
    let _ = crate::store::data_root();
    for dir in [
        crate::store::config_dir(),
        crate::store::language_dir(),
        crate::store::icon_system_dir(),
        crate::store::icon_cache_dir(),
        crate::store::launcher_dir(),
        crate::store::todo_dir(),
        crate::store::note_dir(),
        crate::store::clipboard_dir(),
        crate::store::clipboard_images_dir(),
        crate::store::tools_dir(),
        crate::store::update_dir(),
        crate::store::wallpaper_dir(),
        crate::store::wallpaper_cache_dir(),
        crate::store::wallpaper_image_dir(),
    ] {
        let _ = std::fs::create_dir_all(dir);
    }
    Ok(())
}

/// 删除选中数据项对应的本地目录。
pub fn delete_data(selected: &[String]) {
    let root = crate::store::data_root();
    for key in selected {
        for folder in folders_for_key(key) {
            remove_dir_recursive(&root.join(folder));
        }
    }
}
