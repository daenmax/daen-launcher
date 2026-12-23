//! 应用入口：单实例、Host 初始化、后台服务启动与多窗口管理。

use crate::{
    models::{AppSettings, BackdropKind, StartBehavior, ThemeMode},
    platform,
    state::{AuxWindow, Host, HostEvent, SettingsPage},
    ui::{
        clipboard_window::ClipboardWindow, main_window::MainWindow, note_window::NoteWindow,
        settings_window::SettingsWindow, todo_window::TodoWindow,
        tools_window::ToolsWindow, wallpaper_window::WallpaperWindow,
    },
};
use gpui_kit::*;
use std::{cell::RefCell, collections::HashMap, time::Duration};
use windows::Win32::Foundation::HWND;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum WindowKind {
    Main,
    Settings,
    Todo,
    Note,
    Clipboard,
    Tools,
    Wallpaper,
}

thread_local! {
    static HWNDS: RefCell<HashMap<WindowKind, isize>> = RefCell::new(HashMap::new());
    static SETTINGS_ENTITY: RefCell<Option<Entity<SettingsWindow>>> = const { RefCell::new(None) };
}

pub fn register_hwnd(kind: WindowKind, hwnd: HWND) {
    HWNDS.with(|map| {
        map.borrow_mut().insert(kind, hwnd.0 as isize);
    });
}

pub fn get_hwnd(kind: WindowKind) -> Option<HWND> {
    HWNDS.with(|map| {
        map.borrow()
            .get(&kind)
            .map(|raw| HWND(*raw as *mut std::ffi::c_void))
    })
}

/// 窗口销毁时移除句柄登记，下次打开会按需重新创建。
pub fn unregister_hwnd(kind: WindowKind, hwnd: HWND) {
    HWNDS.with(|map| {
        let mut map = map.borrow_mut();
        if map.get(&kind).copied() == Some(hwnd.0 as isize) {
            map.remove(&kind);
        }
    });
}

/// 设置窗口销毁后释放缓存的 Entity，避免持有旧视图。
pub fn clear_settings_entity() {
    SETTINGS_ENTITY.with(|cell| *cell.borrow_mut() = None);
}

fn window_options() -> WindowOptions {
    // 参照 Arke：创建窗口时直接使用 MicaBackdrop（渲染器清屏 alpha=0，DWM 接管材质），
    // 不能先用 Transparent（会留下 SetWindowCompositionAttribute 透明状态，导致 DWM
    // Mica/Acrylic 不生效）。Solid 或旧系统使用 Opaque，之后由 apply_theme_and_backdrop
    // 根据设置切换。
    let material = settings_for_window().backdrop;
    let translucent_start = material != BackdropKind::Solid;
    let window_background = if translucent_start {
        if platform::supports_system_backdrop() {
            WindowBackgroundAppearance::MicaBackdrop
        } else {
            WindowBackgroundAppearance::Opaque
        }
    } else {
        WindowBackgroundAppearance::Opaque
    };
    WindowOptions {
        titlebar: Some(gpui_kit::component::TitleBar::title_bar_options()),
        focus: true,
        show: false,
        is_resizable: true,
        is_minimizable: true,
        window_background,
        ..Default::default()
    }
}

fn settings_for_window() -> AppSettings {
    crate::state::try_host()
        .map(|h| h.settings_snapshot())
        .unwrap_or_default()
}

fn configure_window_size_pos(
    hwnd: HWND,
    logical_w: f64,
    logical_h: f64,
    show_position: crate::models::ShowPosition,
    last_x: i32,
    last_y: i32,
    lock_size: bool,
    always_on_top: bool,
    show: bool,
) {
    platform::position_window(hwnd, show_position, logical_w, logical_h, last_x, last_y);
    platform::set_resizable(hwnd, !lock_size);
    platform::set_always_on_top(hwnd, always_on_top);
    if show {
        platform::show_window(hwnd, always_on_top);
    }
}

fn show_kind(kind: WindowKind) {
    if let Some(hwnd) = get_hwnd(kind) {
        let settings = settings_for_window();
        let topmost = match kind {
            WindowKind::Main => settings.always_on_top,
            WindowKind::Todo => settings.todo_always_on_top,
            WindowKind::Note => settings.note_always_on_top,
            WindowKind::Clipboard => settings.clipboard_always_on_top,
            WindowKind::Tools => settings.tools_always_on_top,
            WindowKind::Wallpaper => settings.wallpaper_always_on_top,
            WindowKind::Settings => true,
        };
        platform::show_window(hwnd, topmost);
    }
}

fn hide_kind(kind: WindowKind) {
    if let Some(hwnd) = get_hwnd(kind) {
        platform::hide_window(hwnd);
    }
}

fn is_visible_not_minimized(hwnd: HWND) -> bool {
    platform::window_is_visible(hwnd) && !platform::window_is_minimized(hwnd)
}

fn toggle_main_window(cx: &mut App) {
    let Some(hwnd) = get_hwnd(WindowKind::Main) else {
        return;
    };
    if is_visible_not_minimized(hwnd) {
        hide_kind(WindowKind::Main);
    } else {
        let settings = settings_for_window();
        platform::position_window(
            hwnd,
            settings.show_position,
            settings.window_width,
            settings.window_height,
            settings.last_window_x,
            settings.last_window_y,
        );
        platform::set_always_on_top(hwnd, settings.always_on_top);
        platform::show_window(hwnd, settings.always_on_top);
    }
}

/// 显示/隐藏附属窗口（不存在则按需创建）。
fn toggle_aux_window(kind: AuxWindow, force_show: Option<bool>, cx: &mut App) {
    let wkind = match kind {
        AuxWindow::Todo => WindowKind::Todo,
        AuxWindow::Note => WindowKind::Note,
        AuxWindow::Clipboard => WindowKind::Clipboard,
        AuxWindow::Tools => WindowKind::Tools,
        AuxWindow::Wallpaper => WindowKind::Wallpaper,
    };
    if let Some(hwnd) = get_hwnd(wkind) {
        let want_show = match force_show {
            Some(v) => v,
            None => !is_visible_not_minimized(hwnd),
        };
        if want_show {
            let settings = settings_for_window();
            let topmost = match kind {
                AuxWindow::Todo => settings.todo_always_on_top,
                AuxWindow::Note => settings.note_always_on_top,
                AuxWindow::Clipboard => settings.clipboard_always_on_top,
                AuxWindow::Tools => settings.tools_always_on_top,
                AuxWindow::Wallpaper => settings.wallpaper_always_on_top,
            };
            platform::show_window(hwnd, topmost);
        } else {
            // 关闭附属窗口时直接销毁窗口，释放每窗口的 GPU/渲染资源；
            // 下次显示会按需重建（数据都在 Host 中持久化）。
            platform::request_close_window(hwnd);
        }
        return;
    }
    if force_show == Some(false) {
        return;
    }
    let host = crate::state::host().clone();
    match kind {
        AuxWindow::Todo => {
            let host = host.clone();
            gpui_kit::open_window(window_options(), cx, move |window, cx| {
                let hwnd = platform::hwnd_of(window);
                if let Some(hwnd) = hwnd {
                    register_hwnd(WindowKind::Todo, hwnd);
                    configure_aux_todo(hwnd, false);
                }
                let view = cx.new(|cx| TodoWindow::new(host.clone(), hwnd.unwrap_or_default(), window, cx));
                if let Some(hwnd) = hwnd {
                    let topmost = settings_for_window().always_on_top;
                    let topmost = match WindowKind::Todo {
                        WindowKind::Todo => settings_for_window().todo_always_on_top,
                        WindowKind::Note => settings_for_window().note_always_on_top,
                        WindowKind::Clipboard => settings_for_window().clipboard_always_on_top,
                        WindowKind::Tools => settings_for_window().tools_always_on_top,
                        WindowKind::Wallpaper => settings_for_window().wallpaper_always_on_top,
                        _ => true,
                    };
                    let _ = topmost;
                    let s = settings_for_window();
                    let top = match WindowKind::Todo {
                        WindowKind::Todo => s.todo_always_on_top,
                        WindowKind::Note => s.note_always_on_top,
                        WindowKind::Clipboard => s.clipboard_always_on_top,
                        WindowKind::Tools => s.tools_always_on_top,
                        WindowKind::Wallpaper => s.wallpaper_always_on_top,
                        _ => true,
                    };
                    window.defer(cx, move |_window, _cx| platform::show_window(hwnd, top));
                }
                view
            })
            .detach_and_log_err(cx);
        }
        AuxWindow::Note => {
            let host = host.clone();
            gpui_kit::open_window(window_options(), cx, move |window, cx| {
                let hwnd = platform::hwnd_of(window);
                if let Some(hwnd) = hwnd {
                    register_hwnd(WindowKind::Note, hwnd);
                    configure_aux_note(hwnd, false);
                }
                let view = cx.new(|cx| NoteWindow::new(host.clone(), hwnd.unwrap_or_default(), window, cx));
                if let Some(hwnd) = hwnd {
                    let topmost = settings_for_window().always_on_top;
                    let topmost = match WindowKind::Note {
                        WindowKind::Todo => settings_for_window().todo_always_on_top,
                        WindowKind::Note => settings_for_window().note_always_on_top,
                        WindowKind::Clipboard => settings_for_window().clipboard_always_on_top,
                        WindowKind::Tools => settings_for_window().tools_always_on_top,
                        WindowKind::Wallpaper => settings_for_window().wallpaper_always_on_top,
                        _ => true,
                    };
                    let _ = topmost;
                    let s = settings_for_window();
                    let top = match WindowKind::Note {
                        WindowKind::Todo => s.todo_always_on_top,
                        WindowKind::Note => s.note_always_on_top,
                        WindowKind::Clipboard => s.clipboard_always_on_top,
                        WindowKind::Tools => s.tools_always_on_top,
                        WindowKind::Wallpaper => s.wallpaper_always_on_top,
                        _ => true,
                    };
                    window.defer(cx, move |_window, _cx| platform::show_window(hwnd, top));
                }
                view
            })
            .detach_and_log_err(cx);
        }
        AuxWindow::Clipboard => {
            let host = host.clone();
            gpui_kit::open_window(window_options(), cx, move |window, cx| {
                let hwnd = platform::hwnd_of(window);
                if let Some(hwnd) = hwnd {
                    register_hwnd(WindowKind::Clipboard, hwnd);
                    configure_aux_clipboard(hwnd, false);
                }
                let view = cx.new(|cx| {
                    ClipboardWindow::new(host.clone(), hwnd.unwrap_or_default(), window, cx)
                });
                if let Some(hwnd) = hwnd {
                    let topmost = settings_for_window().always_on_top;
                    let topmost = match WindowKind::Clipboard {
                        WindowKind::Todo => settings_for_window().todo_always_on_top,
                        WindowKind::Note => settings_for_window().note_always_on_top,
                        WindowKind::Clipboard => settings_for_window().clipboard_always_on_top,
                        WindowKind::Tools => settings_for_window().tools_always_on_top,
                        WindowKind::Wallpaper => settings_for_window().wallpaper_always_on_top,
                        _ => true,
                    };
                    let _ = topmost;
                    let s = settings_for_window();
                    let top = match WindowKind::Clipboard {
                        WindowKind::Todo => s.todo_always_on_top,
                        WindowKind::Note => s.note_always_on_top,
                        WindowKind::Clipboard => s.clipboard_always_on_top,
                        WindowKind::Tools => s.tools_always_on_top,
                        WindowKind::Wallpaper => s.wallpaper_always_on_top,
                        _ => true,
                    };
                    window.defer(cx, move |_window, _cx| platform::show_window(hwnd, top));
                }
                view
            })
            .detach_and_log_err(cx);
        }
        AuxWindow::Tools => {
            let host = host.clone();
            gpui_kit::open_window(window_options(), cx, move |window, cx| {
                let hwnd = platform::hwnd_of(window);
                if let Some(hwnd) = hwnd {
                    register_hwnd(WindowKind::Tools, hwnd);
                    configure_aux_tools(hwnd, false);
                }
                let view = cx.new(|cx| ToolsWindow::new(host.clone(), hwnd.unwrap_or_default(), window, cx));
                if let Some(hwnd) = hwnd {
                    let topmost = settings_for_window().always_on_top;
                    let topmost = match WindowKind::Tools {
                        WindowKind::Todo => settings_for_window().todo_always_on_top,
                        WindowKind::Note => settings_for_window().note_always_on_top,
                        WindowKind::Clipboard => settings_for_window().clipboard_always_on_top,
                        WindowKind::Tools => settings_for_window().tools_always_on_top,
                        WindowKind::Wallpaper => settings_for_window().wallpaper_always_on_top,
                        _ => true,
                    };
                    let _ = topmost;
                    let s = settings_for_window();
                    let top = match WindowKind::Tools {
                        WindowKind::Todo => s.todo_always_on_top,
                        WindowKind::Note => s.note_always_on_top,
                        WindowKind::Clipboard => s.clipboard_always_on_top,
                        WindowKind::Tools => s.tools_always_on_top,
                        WindowKind::Wallpaper => s.wallpaper_always_on_top,
                        _ => true,
                    };
                    window.defer(cx, move |_window, _cx| platform::show_window(hwnd, top));
                }
                view
            })
            .detach_and_log_err(cx);
        }
        AuxWindow::Wallpaper => {
            let host = host.clone();
            gpui_kit::open_window(window_options(), cx, move |window, cx| {
                let hwnd = platform::hwnd_of(window);
                if let Some(hwnd) = hwnd {
                    register_hwnd(WindowKind::Wallpaper, hwnd);
                    configure_aux_wallpaper(hwnd, false);
                }
                let view = cx.new(|cx| {
                    WallpaperWindow::new(host.clone(), hwnd.unwrap_or_default(), window, cx)
                });
                if let Some(hwnd) = hwnd {
                    let topmost = settings_for_window().always_on_top;
                    let topmost = match WindowKind::Wallpaper {
                        WindowKind::Todo => settings_for_window().todo_always_on_top,
                        WindowKind::Note => settings_for_window().note_always_on_top,
                        WindowKind::Clipboard => settings_for_window().clipboard_always_on_top,
                        WindowKind::Tools => settings_for_window().tools_always_on_top,
                        WindowKind::Wallpaper => settings_for_window().wallpaper_always_on_top,
                        _ => true,
                    };
                    let _ = topmost;
                    let s = settings_for_window();
                    let top = match WindowKind::Wallpaper {
                        WindowKind::Todo => s.todo_always_on_top,
                        WindowKind::Note => s.note_always_on_top,
                        WindowKind::Clipboard => s.clipboard_always_on_top,
                        WindowKind::Tools => s.tools_always_on_top,
                        WindowKind::Wallpaper => s.wallpaper_always_on_top,
                        _ => true,
                    };
                    window.defer(cx, move |_window, _cx| platform::show_window(hwnd, top));
                }
                view
            })
            .detach_and_log_err(cx);
        }
    }
}

fn configure_aux_todo(hwnd: HWND, show: bool) {
    let s = settings_for_window();
    configure_window_size_pos(
        hwnd,
        420.0,
        640.0,
        s.todo_show_position,
        s.todo_last_window_x,
        s.todo_last_window_y,
        s.todo_lock_size,
        s.todo_always_on_top,
        show,
    );
}
fn configure_aux_note(hwnd: HWND, show: bool) {
    let s = settings_for_window();
    configure_window_size_pos(
        hwnd,
        s.note_window_width,
        s.note_window_height,
        s.note_show_position,
        s.note_last_window_x,
        s.note_last_window_y,
        s.note_lock_size,
        s.note_always_on_top,
        show,
    );
}
fn configure_aux_clipboard(hwnd: HWND, show: bool) {
    let s = settings_for_window();
    configure_window_size_pos(
        hwnd,
        s.clipboard_window_width,
        s.clipboard_window_height,
        s.clipboard_show_position,
        s.clipboard_last_window_x,
        s.clipboard_last_window_y,
        s.clipboard_lock_size,
        s.clipboard_always_on_top,
        show,
    );
}
fn configure_aux_tools(hwnd: HWND, show: bool) {
    let s = settings_for_window();
    configure_window_size_pos(
        hwnd,
        s.tools_window_width,
        s.tools_window_height,
        s.tools_show_position,
        s.tools_last_window_x,
        s.tools_last_window_y,
        s.tools_lock_size,
        s.tools_always_on_top,
        show,
    );
}
fn configure_aux_wallpaper(hwnd: HWND, show: bool) {
    let s = settings_for_window();
    configure_window_size_pos(
        hwnd,
        s.wallpaper_window_width,
        s.wallpaper_window_height,
        s.wallpaper_show_position,
        s.wallpaper_last_window_x,
        s.wallpaper_last_window_y,
        s.wallpaper_lock_size,
        s.wallpaper_always_on_top,
        show,
    );
}

pub fn open_settings(page: Option<SettingsPage>, cx: &mut App) {
    route_host_event(HostEvent::ShowSettings(page), cx);
}

fn create_main_window(cx: &mut App) {
    let host = crate::state::host().clone();
    let opened = gpui_kit::open_window(window_options(), cx, move |window, cx| {
        let hwnd = platform::hwnd_of(window).unwrap_or_default();
        register_hwnd(WindowKind::Main, hwnd);
        let s = crate::state::try_host()
            .map(|h| h.settings_snapshot())
            .unwrap_or_default();
        configure_window_size_pos(
            hwnd,
            s.window_width,
            s.window_height,
            s.show_position,
            s.last_window_x,
            s.last_window_y,
            s.lock_size,
            s.always_on_top,
            false,
        );
        cx.new(|cx| MainWindow::new(host.clone(), hwnd, window, cx))
    });
    // 窗口创建是异步任务：首次显示由 MainWindow 在创建后按 StartBehavior 处理
    opened.detach();
}

/// 启动应用 UI 与服务（在 gpui application run 闭包中调用）。
pub fn start_ui(cx: &mut App) {
    gpui_kit::init(cx);
    crate::ui::install_root_surface(cx);
    crate::platform::tray::start();
    let host = crate::state::host().clone();
    crate::services::clipboard_service::start_monitor(host.clone());
    create_main_window(cx);
    // 主窗口对象实际创建后会在其 new 中启动服务后处理；这里启动不依赖 UI 的更新检查
    crate::services::update_service::run_startup_check();
    crate::services::wallpaper_service::auto_change_if_needed();
}

/// 处理 HostEvent（仅主窗口调用）。
pub fn route_host_event(event: HostEvent, cx: &mut App) {
    match event {
        HostEvent::ToggleMain => toggle_main_window(cx),
        HostEvent::ShowMain => {
            let Some(hwnd) = get_hwnd(WindowKind::Main) else {
                return;
            };
            let settings = settings_for_window();
            platform::position_window(
                hwnd,
                settings.show_position,
                settings.window_width,
                settings.window_height,
                settings.last_window_x,
                settings.last_window_y,
            );
            platform::set_always_on_top(hwnd, settings.always_on_top);
            platform::show_window(hwnd, settings.always_on_top);
        }
        HostEvent::HideMain => hide_kind(WindowKind::Main),
        HostEvent::ToggleAux(aux) => toggle_aux_window(aux, None, cx),
        HostEvent::ShowAux(aux) => toggle_aux_window(aux, Some(true), cx),
        HostEvent::HideAux(aux) => toggle_aux_window(aux, Some(false), cx),
        HostEvent::ShowSettings(page) => {
            if let Some(hwnd) = get_hwnd(WindowKind::Settings) {
                if let Some(page) = page {
                    SETTINGS_ENTITY.with(|cell| {
                        if let Some(entity) = cell.borrow().clone() {
                            entity.update(cx, |view, cx| view.set_page(page, cx));
                        }
                    });
                }
                let _ = hwnd;
                show_kind(WindowKind::Settings);
            } else {
                let host = crate::state::host().clone();
                let initial = page.unwrap_or(SettingsPage::General);
                let opened = gpui_kit::open_window(window_options(), cx, move |window, cx| {
                    let hwnd = platform::hwnd_of(window);
                    if let Some(hwnd) = hwnd {
                        register_hwnd(WindowKind::Settings, hwnd);
                        let s = settings_for_window();
                        configure_window_size_pos(
                            hwnd,
                            s.settings_window_width,
                            s.settings_window_height,
                            crate::models::ShowPosition::Center,
                            -1,
                            -1,
                            false,
                            true,
                            false,
                        );
                    }
                    let view = cx.new(|cx| {
                        SettingsWindow::new(
                            host.clone(),
                            hwnd.unwrap_or_default(),
                            initial,
                            window,
                            cx,
                        )
                    });
                    SETTINGS_ENTITY.with(|cell| *cell.borrow_mut() = Some(view.clone()));
                    if let Some(hwnd) = hwnd {
                        window.defer(cx, move |_window, _cx| platform::show_window(hwnd, true));
                    }
                    view
                });
                opened.detach_and_log_err(cx);
            }
        }
        HostEvent::QuitRequested => exit_app(cx),
        HostEvent::SettingsChanged => {
            if let Ok(h) = std::panic::catch_unwind(|| crate::state::host().clone()) {
                let settings = h.settings_snapshot();
                // 重新注册热键/钩子/托盘提示
                crate::platform::tray::reload();
                // 应用窗口行为（置顶/锁定尺寸）
                apply_window_behaviors(cx, &settings);
                refresh_theme_all(cx, &settings);
            }
        }
        HostEvent::LanguageChanged => {
            if let Some(hwnd) = get_hwnd(WindowKind::Main) {
                crate::platform::apply_app_icon(hwnd);
            }
            crate::platform::tray::reload();
            cx.refresh_windows();
        }
        HostEvent::LauncherChanged | HostEvent::LauncherCategoriesChanged | HostEvent::IconCacheUpdated => {
            crate::state::host().prefetch_icons();
            cx.refresh_windows();
        }
        HostEvent::TodoChanged
        | HostEvent::NoteChanged
        | HostEvent::ClipboardChanged
        | HostEvent::WallpaperChanged
        | HostEvent::CryptoConfigChanged
        | HostEvent::UpdateStateChanged
        | HostEvent::TodoSyncError(_)
        | HostEvent::NoteSyncError(_)
        | HostEvent::UwpAppsLoaded(_)
        | HostEvent::UpdateDownloaded(_)
        | HostEvent::TraysNotification { .. } => {
            cx.refresh_windows();
        }
    }
}

fn apply_window_behaviors(cx: &mut App, settings: &AppSettings) {
    if let Some(hwnd) = get_hwnd(WindowKind::Main) {
        platform::set_resizable(hwnd, !settings.lock_size);
        platform::set_always_on_top(hwnd, settings.always_on_top);
    }
    if let Some(hwnd) = get_hwnd(WindowKind::Todo) {
        platform::set_resizable(hwnd, !settings.todo_lock_size);
        platform::set_always_on_top(hwnd, settings.todo_always_on_top);
    }
    if let Some(hwnd) = get_hwnd(WindowKind::Note) {
        platform::set_resizable(hwnd, !settings.note_lock_size);
        platform::set_always_on_top(hwnd, settings.note_always_on_top);
    }
    if let Some(hwnd) = get_hwnd(WindowKind::Clipboard) {
        platform::set_resizable(hwnd, !settings.clipboard_lock_size);
        platform::set_always_on_top(hwnd, settings.clipboard_always_on_top);
    }
    if let Some(hwnd) = get_hwnd(WindowKind::Tools) {
        platform::set_resizable(hwnd, !settings.tools_lock_size);
        platform::set_always_on_top(hwnd, settings.tools_always_on_top);
    }
    if let Some(hwnd) = get_hwnd(WindowKind::Wallpaper) {
        platform::set_resizable(hwnd, !settings.wallpaper_lock_size);
        platform::set_always_on_top(hwnd, settings.wallpaper_always_on_top);
    }
}

fn refresh_theme_all(cx: &mut App, settings: &AppSettings) {
    let _ = settings;
    cx.refresh_windows();
}

/// 退出应用（隐藏窗口、标记退出并结束事件循环）。
pub fn exit_app(cx: &mut App) {
    let host = crate::state::host();
    host.mark_exiting();
    crate::platform::tray::shutdown();
    cx.quit();
}

/// 启动完整应用（在 main 中调用）。
pub fn run_app() -> anyhow::Result<()> {
    // 单实例：已有实例则通知其激活并退出
    let Some(_instance) = platform::acquire_single_instance() else {
        return Ok(());
    };
    // 初始化 Host 与本地数据
    let host = crate::state::init_host();
    // 应用开机自启设置
    host.apply_autostart();
    // 待办/随手记云同步启动拉取
    let settings = host.settings_snapshot();
    if settings.todo_cloud_sync_enabled {
        host.todo_reload_cloud();
    }
    if settings.note_cloud_sync_enabled {
        host.note_reload_cloud();
    }
    // 图标后台预取
    host.prefetch_icons();
    // 更新结果提示
    crate::services::update_service::show_pending_result_if_any();
    // 接收其他实例的激活通知
    let activation_host = host.clone();
    _instance.spawn_activation_listener(move || {
        activation_host.emit(HostEvent::ShowMain);
    });

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            start_ui(cx);
        });
    // 退出时清理
    let _ = std::fs::remove_file(crate::store::data_root().join(".write_test"));
    Ok(())
}

/// 通用窗口几何保存监视器（每 500ms 保存一次位置/尺寸，仅在正常状态下）。
pub fn spawn_geometry_watcher<T: 'static>(
    kind: WindowKind,
    hwnd: HWND,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let host = crate::state::host().clone();
    let _ = &cx;
    cx.spawn_in(window, async move |_this, cx| {
        loop {
            smol::Timer::after(Duration::from_millis(500)).await;
            if host.is_exiting() || !platform::window_is_valid(hwnd) {
                break;
            }
            if !platform::window_is_visible(hwnd)
                || platform::window_is_minimized(hwnd)
                || platform::window_is_maximized(hwnd)
            {
                continue;
            }
            let outer = platform::get_window_rect(hwnd);
            let client = platform::get_client_rect(hwnd);
            let scale = platform::get_dpi_for_window(hwnd) / 96.0;
            let logical_w = (client.right - client.left) as f64 / scale as f64;
            let logical_h = (client.bottom - client.top) as f64 / scale as f64;
            let x = outer.left;
            let y = outer.top;
            let valid_pos = x != -1 && y != -1 && x > -32000 && y > -32000;
            let valid_size = logical_w >= crate::models::AppSettings::MIN_REMEMBERED_WINDOW_WIDTH
                && logical_h >= crate::models::AppSettings::MIN_REMEMBERED_WINDOW_HEIGHT;
            host.update_settings_quiet(|s| match kind {
                WindowKind::Main => {
                    if !s.lock_size && valid_size {
                        s.window_width = logical_w.round();
                        s.window_height = logical_h.round();
                    }
                    if valid_pos {
                        s.last_window_x = x;
                        s.last_window_y = y;
                    }
                }
                WindowKind::Settings => {
                    if valid_size {
                        s.settings_window_width = logical_w.round();
                        s.settings_window_height = logical_h.round();
                    }
                }
                WindowKind::Todo => {
                    if valid_pos {
                        s.todo_last_window_x = x;
                        s.todo_last_window_y = y;
                    }
                }
                WindowKind::Note => {
                    if !s.note_lock_size && valid_size {
                        s.note_window_width = logical_w.round();
                        s.note_window_height = logical_h.round();
                    }
                    if valid_pos {
                        s.note_last_window_x = x;
                        s.note_last_window_y = y;
                    }
                }
                WindowKind::Clipboard => {
                    if !s.clipboard_lock_size && valid_size {
                        s.clipboard_window_width = logical_w.round();
                        s.clipboard_window_height = logical_h.round();
                    }
                    if valid_pos {
                        s.clipboard_last_window_x = x;
                        s.clipboard_last_window_y = y;
                    }
                }
                WindowKind::Tools => {
                    if !s.tools_lock_size && valid_size {
                        s.tools_window_width = logical_w.round();
                        s.tools_window_height = logical_h.round();
                    }
                    if valid_pos {
                        s.tools_last_window_x = x;
                        s.tools_last_window_y = y;
                    }
                }
                WindowKind::Wallpaper => {
                    if !s.wallpaper_lock_size && valid_size {
                        s.wallpaper_window_width = logical_w.round();
                        s.wallpaper_window_height = logical_h.round();
                    }
                    if valid_pos {
                        s.wallpaper_last_window_x = x;
                        s.wallpaper_last_window_y = y;
                    }
                }
            });
        }
    })
    .detach();
}
