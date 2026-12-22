//! 真实行为对照验证测试（默认忽略，需显式运行：`cargo test parity_ -- --ignored --nocapture`）。
//!
//! 这些测试会访问真实网络、剪贴板、桌面壁纸、WiFi 配置与本机更新替换脚本，
//! 因此不纳入普通 `cargo test`；运行时会自动恢复被临时修改的桌面壁纸等状态。

#![cfg(test)]

use crate::{
    models::{AppSettings, NoteData, NoteItem, ProxyMode, TodoData, TodoItem, TodoColors},
    services::{
        data_ops, time_sync, update_service, wallpaper_service, webnote, wifi,
    },
    tools::misc,
};
use chrono::{Local, TimeZone, Utc};

fn direct_settings() -> AppSettings {
    let mut s = AppSettings::default();
    s.proxy_mode = ProxyMode::None;
    s
}

#[test]
#[ignore = "requires network: real webnote.cc roundtrip"]
fn parity_cloud_sync_roundtrip() {
    let settings = direct_settings();
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let todo_name = format!("DT{}", &suffix[..16]);
    let todo_pwd = format!("p{}", &suffix[8..24]);

    // ===== 待办云同步：创建、保存、重新拉取 =====
    let mut todo_client = webnote::WebNoteClient::new();
    todo_client.configure(&todo_name, &todo_pwd);
    let info = todo_client
        .fetch_or_create(&settings)
        .expect("todo fetch_or_create");
    assert!(!info.note_id.is_empty());
    assert!(!info.note_token.is_empty());
    todo_client.note_id = info.note_id.clone();
    todo_client.note_token = info.note_token.clone();

    let mut todo = TodoData::new();
    todo.items.push(TodoItem {
        text: "验证待办中文🙂".into(),
        notes: "note line".into(),
        color: "blue".into(),
        is_important: true,
        ..Default::default()
    });
    let todo_cloud = webnote::todo_to_cloud(&todo);
    todo_client
        .save_with_retry(&settings, &todo_cloud)
        .expect("todo save");
    let verify = webnote::WebNoteClient {
        name: todo_name.clone(),
        pwd: todo_pwd.clone(),
        ..Default::default()
    };
    let fetched = verify.fetch_info(&settings).expect("todo fetch after save");
    let parsed = webnote::todo_from_cloud(&fetched.note_content).expect("todo parse");
    assert_eq!(parsed.items.len(), 1);
    assert_eq!(parsed.items[0].text, "验证待办中文🙂");
    assert_eq!(parsed.items[0].notes, "note line");
    assert_eq!(parsed.items[0].color, "blue");
    assert!(parsed.items[0].is_important);
    println!("todo cloud ok: note_id={} token_changed={}", fetched.note_id, fetched.note_token != info.note_token);

    // ===== 随手记云同步：多标签、foreign 保留、二次保存 token 刷新 =====
    let note_name = format!("DN{}", &suffix[16..32]);
    let note_pwd = format!("q{}", &suffix[4..20]);
    let mut note_client = webnote::WebNoteClient::new();
    note_client.configure(&note_name, &note_pwd);
    let info = note_client
        .fetch_or_create(&settings)
        .expect("note fetch_or_create");
    note_client.note_id = info.note_id.clone();
    note_client.note_token = info.note_token.clone();

    let mut note_data = NoteData::new();
    let mut n1 = NoteItem::default();
    n1.title = "第一条".into();
    n1.text = "内容一\n第二行".into();
    n1.color = "green".into();
    n1.is_pinned = true;
    let mut n2 = NoteItem::default();
    n2.title = "Second".into();
    n2.text = "body".into();
    let id1 = n1.id.clone();
    note_data.notes.push(n1);
    note_data.notes.push(n2);
    let foreign = vec![serde_json::json!({"title": "OtherApp", "content": "keep me"})];
    let note_cloud = webnote::notes_to_cloud(&note_data, &foreign);
    note_client
        .save_with_retry(&settings, &note_cloud)
        .expect("note save 1");
    let verify = webnote::WebNoteClient {
        name: note_name.clone(),
        pwd: note_pwd.clone(),
        ..Default::default()
    };
    let fetched = verify.fetch_info(&settings).expect("note fetch 1");
    let (parsed, parsed_foreign) = webnote::notes_from_cloud(&fetched.note_content);
    assert_eq!(parsed.notes.len(), 2);
    assert_eq!(parsed.notes[0].id, id1);
    assert_eq!(parsed.notes[0].title, "第一条");
    assert_eq!(parsed.notes[0].text, "内容一\n第二行");
    assert_eq!(parsed.notes[0].color, "green");
    assert!(parsed.notes[0].is_pinned);
    assert_eq!(parsed_foreign.len(), 1);
    assert_eq!(parsed_foreign[0]["title"], "OtherApp");

    // 修改后再次保存（验证单次 token 自动刷新）
    if let Some(n) = note_data.notes.iter_mut().find(|n| n.id == id1) {
        n.title = "第一条-改".into();
    }
    let note_cloud2 = webnote::notes_to_cloud(&note_data, &foreign);
    note_client
        .save_with_retry(&settings, &note_cloud2)
        .expect("note save 2");
    let fetched2 = verify.fetch_info(&settings).expect("note fetch 2");
    let (parsed2, foreign2) = webnote::notes_from_cloud(&fetched2.note_content);
    assert_eq!(parsed2.notes.len(), 2);
    assert!(parsed2.notes.iter().any(|n| n.title == "第一条-改"));
    assert_eq!(foreign2.len(), 1);
    println!("note cloud ok: note_id={} notes={}", fetched2.note_id, parsed2.notes.len());

    // 待办序列化颜色规范化验证（兼容旧数据空/未知颜色）
    assert_eq!(TodoColors::normalize("unknown"), TodoColors::NONE);
}

#[test]
#[ignore = "requires network + writes temp files: real GitHub release check/download + update replace script"]
fn parity_update_check_and_replace() {
    let settings = direct_settings();
    let releases = update_service::check_for_updates(&settings).expect("check updates");
    assert!(!releases.is_empty(), "releases should not be empty");
    println!(
        "releases: {:?}",
        releases.iter().map(|r| r.tag.as_str()).collect::<Vec<_>>()
    );
    assert!(update_service::parse_version("v2.0.0") == (2, 0, 0, 0));
    let notes = update_service::build_release_notes(&releases);
    assert!(!notes.trim().is_empty());
    let latest = releases.iter().max_by_key(|r| r.version).unwrap();
    println!("latest release: {} url={}", latest.tag, latest.download_url);

    // 实际下载一个 release 资源并校验可执行文件头与大小
    let downloaded = update_service::download_update(&settings, latest, |_d, _t| {})
        .expect("download update asset");
    let meta = std::fs::metadata(&downloaded).expect("downloaded metadata");
    assert!(meta.len() >= update_service::MIN_EXE_BYTES as u64);
    let bytes = std::fs::read(&downloaded).expect("read downloaded");
    assert_eq!(&bytes[..2], b"MZ");
    println!("download ok: {} bytes", meta.len());
    let _ = std::fs::remove_file(&downloaded);

    // ===== 真实执行替换脚本 =====
    // 用临时编译的无窗口小程序作为“新版本 exe”，它启动后写 marker 文件；
    // 使用不存在的 PID 让脚本立即完成复制与启动，验证替换、删除、重启链路。
    let temp = std::env::temp_dir().join(format!(
        "daen_update_verify_{}",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    ));
    std::fs::create_dir_all(&temp).expect("temp dir");
    let marker = temp.join("started.marker");
    let marker_fwd = marker.to_string_lossy().replace('\\', "/");
    let src = temp.join("fake.rs");
    let fake_exe = temp.join("fake_new.exe");
    let source = format!(
        "#![windows_subsystem = \"windows\"]\nfn main() {{ let _ = std::fs::write(r#\"{}\"#, b\"started\"); }}\n",
        marker_fwd
    );
    std::fs::write(&src, source).expect("write fake source");
    let status = std::process::Command::new("rustc")
        .args([
            "--edition=2021",
            "-O",
            src.to_str().unwrap(),
            "-o",
            fake_exe.to_str().unwrap(),
        ])
        .status()
        .expect("run rustc for fake exe");
    assert!(status.success(), "rustc fake exe failed");

    let downloaded = temp.join("fake_downloaded.exe");
    std::fs::copy(&fake_exe, &downloaded).expect("copy fake download");
    let target_dir = temp.join("target");
    std::fs::create_dir_all(&target_dir).expect("target dir");
    let target = target_dir.join("DaenLauncher.exe");
    std::fs::write(&target, b"old version").expect("old target");

    update_service::apply_and_restart_with_pid(
        &downloaded,
        &target,
        "Manual",
        "2.0.0",
        9_999_999,
    )
    .expect("apply script spawn");

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while std::time::Instant::now() < deadline && !marker.is_file() {
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    assert!(marker.is_file(), "fake new exe was not started by update script");
    assert_eq!(std::fs::read(&marker).unwrap(), b"started");
    assert_eq!(std::fs::read(&target).unwrap(), std::fs::read(&fake_exe).unwrap());
    assert!(!downloaded.exists(), "downloaded file should be deleted");
    let script = temp.join("apply-update.cmd");
    assert!(!script.exists(), "script should delete itself");
    let marker_json = update_service::pending_marker_path();
    assert!(marker_json.is_file(), "pending update marker should be written");
    let _ = std::fs::remove_file(marker_json);
    let _ = std::fs::remove_dir_all(&temp);
    println!("update replace script ok");
}

#[test]
#[ignore = "requires network + changes desktop wallpaper briefly (restores original)"]
fn parity_wallpaper_apply() {
    use windows::Win32::{
        System::Registry::HKEY_CURRENT_USER,
        UI::WindowsAndMessaging::{
            SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
        },
    };

    let desktop_key = r"Control Panel\Desktop";
    let orig_wallpaper = crate::platform::reg_get_string(HKEY_CURRENT_USER, desktop_key, "Wallpaper");
    let orig_style = crate::platform::reg_get_string(HKEY_CURRENT_USER, desktop_key, "WallpaperStyle");
    let orig_tile = crate::platform::reg_get_string(HKEY_CURRENT_USER, desktop_key, "TileWallpaper");
    println!("original wallpaper: {:?}", orig_wallpaper);

    let temp_save = std::env::temp_dir().join(format!(
        "daen_wallpaper_verify_{}",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    ));
    std::fs::create_dir_all(&temp_save).expect("save dir");

    let mut settings = direct_settings();
    settings.wallpaper_source = "official".into();
    settings.wallpaper_size = "1080P".into();
    settings.wallpaper_style = "fill".into();
    settings.wallpaper_save_local = true;
    settings.wallpaper_save_dir = temp_save.to_string_lossy().to_string();

    let result = (|| -> Result<(), String> {
        let info = wallpaper_service::fetch_info(&settings)?;
        assert_eq!(info.end_date.len(), 8, "end_date should be yyyyMMdd");
        assert!(info.image_url.starts_with("http"), "image url: {}", info.image_url);
        let cache = wallpaper_service::download_image(&settings, &info)?;
        let meta = std::fs::metadata(&cache).map_err(|e| e.to_string())?;
        assert!(meta.len() > 10_000, "wallpaper too small: {}", meta.len());
        let bytes = std::fs::read(&cache).map_err(|e| e.to_string())?;
        assert!(bytes.len() > 10_000);

        let applied = wallpaper_service::apply_wallpaper(&settings)?;
        let cache_now = wallpaper_service::cache_file_for(&applied.end_date, &applied.size_text);
        assert!(cache_now.is_file(), "cache file after apply");
        let reg_wall = crate::platform::reg_get_string(HKEY_CURRENT_USER, desktop_key, "Wallpaper")
            .unwrap_or_default();
        assert!(
            reg_wall.eq_ignore_ascii_case(&cache_now.to_string_lossy()),
            "registry wallpaper {:?} != cache {:?}",
            reg_wall,
            cache_now
        );
        let record = wallpaper_service::load_record();
        assert_eq!(record.end_date, applied.end_date);
        assert_eq!(record.last_change_date, Local::now().format("%Y%m%d").to_string());
        assert!(!record.applied_at.is_empty());
        let saved = temp_save.join(applied.file_name());
        assert!(saved.is_file(), "local saved wallpaper should exist: {:?}", saved);
        assert_eq!(std::fs::metadata(&saved).unwrap().len(), meta.len());
        println!(
            "wallpaper ok: date={} size={} cache={} saved={}",
            applied.end_date,
            applied.size_text,
            cache_now.display(),
            saved.display()
        );
        Ok(())
    })();

    // 恢复原壁纸与样式
    if let Some(orig) = orig_wallpaper.filter(|s| !s.trim().is_empty()) {
        let wide: Vec<u16> = orig.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                Some(wide.as_ptr() as *mut std::ffi::c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(SPIF_UPDATEINIFILE.0 | SPIF_SENDCHANGE.0),
            );
        }
    }
    if let Some(v) = orig_style {
        let _ = crate::platform::reg_set_string(HKEY_CURRENT_USER, desktop_key, "WallpaperStyle", &v);
    }
    if let Some(v) = orig_tile {
        let _ = crate::platform::reg_set_string(HKEY_CURRENT_USER, desktop_key, "TileWallpaper", &v);
    }
    // 恢复后再清理测试壁纸缓存/记录，避免污染测试数据目录
    wallpaper_service::cleanup_stale_cache(&[]);
    let record_path = crate::store::wallpaper_dir().join(crate::models::WallpaperConstants::RECORD_FILE_NAME);
    let _ = std::fs::remove_file(record_path);
    let _ = std::fs::remove_dir_all(&temp_save);
    result.expect("wallpaper apply flow failed");
}

#[test]
#[ignore = "reads local WiFi profiles via netsh"]
fn parity_wifi_profiles_and_qr() {
    let profiles = wifi::get_all_profiles().expect("get wifi profiles");
    assert!(!profiles.is_empty(), "expected at least one saved wifi profile");
    for p in &profiles {
        println!(
            "wifi: name={:?} auth={:?} has_pwd={} hidden={}",
            p.name,
            p.authentication,
            p.has_password(),
            p.is_hidden
        );
    }
    assert!(
        profiles
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case("lingchuang-5g") || p.name == "3115"),
        "expected known profile lingchuang-5g/3115 in {:?}",
        profiles.iter().map(|p| &p.name).collect::<Vec<_>>()
    );
    let p = &profiles[0];
    let payload = misc::wifi_qr_payload(&p.name, &p.password, &p.authentication, p.is_hidden);
    assert!(payload.starts_with("WIFI:T:"));
    assert!(payload.contains(&p.name.replace(';', "\\;")) || payload.contains(&p.name));
    let png = misc::qr_png_bytes(&payload, 260, misc::QrErrorLevel::M).expect("wifi qr png");
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    // 身份验证规范化与 C# 版一致
    assert_eq!(misc::normalize_wifi_auth("开放"), "nopass");
    assert_eq!(misc::normalize_wifi_auth("WPA2-Personal"), "WPA");
    assert_eq!(misc::normalize_wifi_auth("WEP"), "WEP");
    assert_eq!(misc::normalize_wifi_auth(""), "WPA");
    println!("wifi/qr ok: payload={}", payload);
}

#[test]
#[ignore = "requires network: real NTP/HTTP time servers"]
fn parity_time_sync_fetch() {
    let settings = direct_settings();
    let mut ok_count = 0usize;

    for (key, url) in time_sync::HTTP_APIS {
        match time_sync::get_beijing_time(&settings, time_sync::SyncMethod::Http, url) {
            Ok(res) => {
                let drift = (Utc::now() - res.utc).num_seconds().abs();
                println!("http time ok via {} ({}): drift={}s", key, url, drift);
                assert!(drift < 600, "time drift too large: {}s", drift);
                ok_count += 1;
            }
            Err(e) => println!("http time failed via {}: {}", key, e),
        }
    }
    assert!(ok_count >= 1, "at least one HTTP time API should work");

    // 尝试 NTP 授时（UDP 可能受本机网络环境限制，失败仅记录，不使整体验证失败）
    match time_sync::get_beijing_time(&settings, time_sync::SyncMethod::Ntp, time_sync::NTP_SERVERS[0].1) {
        Ok(res) => {
            let drift = (Utc::now() - res.utc).num_seconds().abs();
            println!("ntp time ok via {}: drift={}s", res.source, drift);
            assert!(drift < 600, "ntp drift too large: {}s", drift);
        }
        Err(e) => println!("ntp time skipped/unavailable in this environment: {}", e),
    }

    // 时间戳工具对不补零格式的兼容
    let local = Local.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).single().unwrap();
    let parsed = misc::time_to_timestamp("2026-1-1 12:00:00", false)
        .expect("parse non-padded datetime");
    assert_eq!(parsed, local.timestamp().to_string());
    let parsed2 = misc::time_to_timestamp("2026/1/1 12:00", false)
        .expect("parse slash datetime without seconds");
    assert_eq!(parsed2, local.timestamp().to_string());
    println!("time sync + timestamp parsing ok");
}

#[test]
#[ignore = "touches system clipboard and test data directory"]
fn parity_clipboard_and_data_ops() {
    // ===== 系统剪贴板：文本 / 图片 / 文件 =====
    let text_marker = format!("daen_clip_{}", uuid::Uuid::new_v4().simple());
    assert!(crate::platform::clipboard::set_text(&text_marker));
    match crate::platform::clipboard::capture() {
        Some(crate::platform::clipboard::ClipboardCapture::Text(t)) => assert_eq!(t, text_marker),
        other => panic!("expected text capture, got {:?}", other.map(|c| format!("{c:?}"))),
    }
    let png = misc::qr_png_bytes("clip-test", 64, misc::QrErrorLevel::L).unwrap();
    assert!(crate::platform::clipboard::set_image_png(&png));
    match crate::platform::clipboard::capture() {
        Some(crate::platform::clipboard::ClipboardCapture::Image { png_bytes, .. }) => {
            assert_eq!(&png_bytes[..8], b"\x89PNG\r\n\x1a\n");
        }
        other => panic!("expected image capture, got {:?}", other.map(|c| format!("{c:?}"))),
    }
    let temp_file = std::env::temp_dir().join(format!(
        "daen_clip_file_{}.txt",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    ));
    std::fs::write(&temp_file, b"file").unwrap();
    let path_str = temp_file.to_string_lossy().to_string();
    assert!(crate::platform::clipboard::set_files(&[path_str.clone()]));
    match crate::platform::clipboard::capture() {
        Some(crate::platform::clipboard::ClipboardCapture::Files(files)) => {
            assert_eq!(files, vec![path_str]);
        }
        other => panic!("expected files capture, got {:?}", other.map(|c| format!("{c:?}"))),
    }

    // ===== Host 剪贴板记录：去重、归档、编辑、删除、复制抑制序列号 =====
    let host = crate::state::init_host();
    host.clipboard_clear_records();
    host.clipboard_clear_archives();
    let mut seq = 0u32;
    for i in 0..3 {
        seq += 1;
        let text = format!("verify-clip-{}-{}", seq, i);
        host.clipboard_accept_capture(crate::platform::clipboard::ClipboardCapture::Text(text.clone()));
    }
    let snap = host.clipboard_snapshot();
    assert_eq!(snap.items.len(), 3);
    assert_eq!(snap.items[0].text, "verify-clip-3-2");
    // 重复最新条目不重复插入
    host.clipboard_accept_capture(crate::platform::clipboard::ClipboardCapture::Text(
        "verify-clip-3-2".into(),
    ));
    assert_eq!(host.clipboard_snapshot().items.len(), 3);
    let first_id = host.clipboard_snapshot().items[0].id.clone();
    host.clipboard_edit_text(&first_id, "edited-clip".into());
    assert_eq!(host.clipboard_snapshot().items[0].text, "edited-clip");
    host.clipboard_archive(&first_id, true);
    let snap = host.clipboard_snapshot();
    assert_eq!(snap.archives.len(), 1);
    assert_eq!(snap.items.len(), 2);
    assert!(host.clipboard_copy_entry(&first_id));
    assert_eq!(host.clipboard_own_sequence(), crate::platform::clipboard::current_sequence());
    host.clipboard_archive(&first_id, false);
    assert_eq!(host.clipboard_snapshot().items.len(), 3);
    host.clipboard_delete(&first_id);
    assert!(!host.clipboard_snapshot().items.iter().any(|e| e.id == first_id));
    host.clipboard_clear_records();
    host.clipboard_clear_archives();

    // ===== 数据导出 / 分析 / 导入（自动备份）/ 删除 =====
    let launcher_marker = crate::store::launcher_dir().join("verify_export_marker.txt");
    let note_marker = crate::store::note_dir().join("verify_export_marker.txt");
    std::fs::create_dir_all(crate::store::launcher_dir()).unwrap();
    std::fs::create_dir_all(crate::store::note_dir()).unwrap();
    std::fs::write(&launcher_marker, b"launcher-old").unwrap();
    std::fs::write(&note_marker, b"note-old").unwrap();
    let zip = std::env::temp_dir().join(format!(
        "daen_data_verify_{}.zip",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    ));
    let zip_str = zip.to_string_lossy().to_string();
    let selected = vec!["launcher".to_string(), "note".to_string()];
    data_ops::export_data(&zip_str, &selected).expect("export");
    assert!(zip.is_file());
    let keys = data_ops::analyze_zip(&zip_str).expect("analyze zip");
    assert!(keys.contains(&"launcher".to_string()));
    assert!(keys.contains(&"note".to_string()));
    std::fs::write(&launcher_marker, b"launcher-new").unwrap();
    std::fs::write(&note_marker, b"note-new").unwrap();
    // 导入前记录 data 的兄弟备份目录列表，导入后清理本次新增的备份
    let data_root = crate::store::data_root();
    let parent = data_root.parent().unwrap_or_else(|| std::path::Path::new("."));
    let prefix = format!("{}_", data_root.file_name().unwrap().to_string_lossy());
    let before: std::collections::HashSet<_> = std::fs::read_dir(parent)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name())
        .filter(|n| n.to_string_lossy().starts_with(&prefix))
        .collect();
    data_ops::import_data(&zip_str, &selected).expect("import");
    assert_eq!(std::fs::read(&launcher_marker).unwrap(), b"launcher-old");
    assert_eq!(std::fs::read(&note_marker).unwrap(), b"note-old");
    if let Ok(entries) = std::fs::read_dir(parent) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with(&prefix) && !before.contains(&name) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
    data_ops::delete_data(&["note".to_string()]);
    assert!(!note_marker.exists());
    let _ = std::fs::create_dir_all(crate::store::note_dir());
    let _ = std::fs::remove_file(&launcher_marker);
    let _ = std::fs::remove_file(&note_marker);
    let _ = std::fs::remove_file(&zip);
    let _ = std::fs::remove_file(&temp_file);
    println!("clipboard + data ops ok");
}

#[test]
#[ignore = "writes test data directory: note/todo manual save semantics"]
fn parity_note_todo_state_flow() {
    let host = crate::state::init_host();
    let settings = host.settings_snapshot();
    assert!(!settings.note_cloud_sync_enabled, "test expects local note mode");

    let notes_file = crate::store::note_dir().join("notes.json");
    let _ = std::fs::remove_file(&notes_file);
    host.note_reload_local();

    let id = format!("verify-note-{}", uuid::Uuid::new_v4().simple());
    host.note_mutate(|data| {
        let mut n = NoteItem::default();
        n.id = id.clone();
        n.title = "saved-title".into();
        n.text = "saved-body".into();
        data.notes.push(n);
    })
    .expect("note mutate");
    assert!(host.note_is_dirty());
    // 仅内存修改，不应自动落盘
    let disk_after_mutate: NoteData = crate::store::load_json(&notes_file);
    assert!(
        !disk_after_mutate.notes.iter().any(|n| n.id == id),
        "note_mutate must not persist before manual save"
    );
    host.note_persist_local();
    assert!(!host.note_is_dirty());
    let disk_after_save: NoteData = crate::store::load_json(&notes_file);
    assert!(disk_after_save.notes.iter().any(|n| n.id == id && n.title == "saved-title"));

    host.note_mutate(|data| {
        if let Some(n) = data.notes.iter_mut().find(|n| n.id == id) {
            n.title = "unsaved-title".into();
        }
    })
    .unwrap();
    assert!(host.note_is_dirty());
    let disk_before_close: NoteData = crate::store::load_json(&notes_file);
    assert!(disk_before_close.notes.iter().any(|n| n.id == id && n.title == "saved-title"));
    // 关闭/隐藏时：dirty 才落盘
    host.note_flush_on_close();
    assert!(!host.note_is_dirty());
    let disk_after_close: NoteData = crate::store::load_json(&notes_file);
    assert!(disk_after_close.notes.iter().any(|n| n.id == id && n.title == "unsaved-title"));
    // 清理测试笔记
    host.note_mutate(|data| data.notes.retain(|n| n.id != id)).unwrap();
    host.note_persist_local();
    let _ = std::fs::remove_file(&notes_file);

    let todo_file = crate::store::todo_dir().join("todo.json");
    let todo_id = format!("verify-todo-{}", uuid::Uuid::new_v4().simple());
    host.todo_mutate(|data| {
        let mut item = TodoItem::default();
        item.id = todo_id.clone();
        item.text = "verify todo".into();
        item.color = "purple".into();
        data.items.push(item);
    })
    .expect("todo mutate");
    let todo_view = host.todo_view().0;
    assert!(todo_view.items.iter().any(|i| i.id == todo_id && i.color == "purple"));
    let saved_todo: TodoData = crate::store::load_json(&todo_file);
    assert!(saved_todo.items.iter().any(|i| i.id == todo_id));
    host.todo_mutate(|data| data.items.retain(|i| i.id != todo_id)).unwrap();
    let _ = std::fs::remove_file(&todo_file);
    println!("note/todo state flow ok");
}

#[test]
fn parity_local_helpers_and_errors() {
    // 时间不补零格式
    let local = Local.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).single().unwrap();
    assert_eq!(
        misc::time_to_timestamp("2026-1-1 12:00:00", false).unwrap(),
        local.timestamp().to_string()
    );
    assert_eq!(
        misc::time_to_timestamp("2026/1/1 12:00", false).unwrap(),
        local.timestamp().to_string()
    );
    // 加解密错误已走 i18n 键（不回退硬编码中文）
    let req = crate::tools::crypto::CryptoRequest {
        algo: crate::tools::crypto::Algo::Sm4,
        mode: crate::tools::crypto::CipherMode::Cbc,
        padding: crate::tools::crypto::Padding::Pkcs7,
        text_format: crate::tools::crypto::Encoding::Utf8,
        key_format: crate::tools::crypto::Encoding::Utf8,
        iv_format: crate::tools::crypto::Encoding::Utf8,
        output_format: crate::tools::crypto::OutputEncoding::Hex,
        input_text: "hello".into(),
        key_text: String::new(),
        iv_text: String::new(),
        upper: false,
        encrypt: true,
    };
    let err = crate::tools::crypto::transform(&req).unwrap_err();
    assert_eq!(err, crate::i18n::t("Tools.Enc.ErrKeyEmpty"));
    let mut req2 = req.clone();
    req2.key_text = "short".into();
    let err2 = crate::tools::crypto::transform(&req2).unwrap_err();
    assert!(err2.contains('5'), "key length should be included: {err2}");
}
