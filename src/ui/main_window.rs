//! 主窗口：分类 / 子分类 / 项目列表 / 搜索 / 右键菜单 / 拖拽 / 对话框。

use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::InteractiveElement as _;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::*;
use windows::Win32::Foundation::HWND;

use crate::{
    app::spawn_geometry_watcher,
    i18n::t,
    launcher_paths::*,
    models::*,
    platform,
    services::{
        icon_service::{get_group_folders, get_system_icons, save_uploaded_icon},
        launcher as launcher_service,
    },
    state::{AuxWindow, Host, HostEvent, SettingsPage},
    ui,
};

/// 滚轮每行滚动距离（与 Chromium / Argus 一致：3 行 ≈ 100px）。
const PANEL_SCROLL_LINE_PX: f32 = 100.0 / 3.0;
/// 平滑滚动临界阻尼弹簧角频率（Argus 同款 55 rad/s，约 170ms 停稳）。
const PANEL_SCROLL_SPRING_OMEGA: f32 = 55.0;

#[derive(Clone)]
struct ItemDrag {
    from_sub_id: String,
    item_id: String,
}

/// 拖拽过程中的实时排序预览（只在源子分类内生效，松手才写盘）。
struct DragPreview {
    sub_id: String,
    item_id: String,
    /// 该子分类项目的预览顺序（项目 id）。
    order: Vec<String>,
}

#[derive(Clone)]
struct CategoryDrag {
    cat_id: String,
}

struct GhostView;
impl Render for GhostView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(12.))
            .py(px(8.))
            .rounded(px(6.))
            .bg(ui::hsla_u32(0x3b82f6cc))
            .text_color(ui::hsla_u32(0xffffffff))
            .text_size(px(12.))
            .child("⋯")
    }
}

/// 拖动项目时跟随鼠标的“快照”：显示真实图标 + 名称（对齐 C# 版拖拽预览）。
struct ItemGhostView {
    name: String,
    icon: Option<Arc<Image>>,
    glyph: &'static str,
}

impl Render for ItemGhostView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = cx.theme().colors.foreground;
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(8.))
            .border_1()
            .border_color(ui::stroke_strong_bg(cx))
            .bg(ui::flyout_bg(cx))
            .opacity(0.92)
            .child(match &self.icon {
                Some(icon) => img(icon.clone())
                    .w(px(26.))
                    .h(px(26.))
                    .into_any_element(),
                None => div()
                    .w(px(26.))
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(18.))
                    .child(self.glyph)
                    .into_any_element(),
            })
            .child(div().text_size(px(13.)).text_color(text).child(self.name.clone()))
    }
}

#[derive(Clone)]
struct MenuState {
    pos: Point<Pixels>,
    kind: MenuKind,
}

#[derive(Clone)]
enum MenuKind {
    Category(usize),
    CategoryBlank,
    Item {
        cat_id: String,
        sub_id: String,
        item_id: String,
    },
    BlankPanel {
        sub_id: String,
        add_open: bool,
    },
    MoreFeatures,
}

enum PendingAction {
    OpenCategoryNew,
    OpenCategoryEdit(Option<String>),
    OpenSubNew(String),
    OpenSubEdit(String, String),
    OpenItemEdit { cat_id: String, sub_id: String, item_id: String },
    Launch(LauncherItem, bool),
    AddFromMenu { sub_id: String, kind: String },
    RefreshSub(String),
}

enum MainDialog {
    CategoryEdit {
        category_id: Option<String>,
        name: Entity<InputState>,
        icon: String,
        emoji_input: Entity<InputState>,
    },
    SubEdit {
        cat_id: String,
        sub_id: Option<String>,
        name: Entity<InputState>,
        icon: String,
        emoji_input: Entity<InputState>,
    },
    ManageSubs {
        cat_id: String,
    },
    ItemEdit {
        cat_id: String,
        sub_id: String,
        item_id: String,
        item_type: LauncherItemType,
        name: Entity<InputState>,
        path: Entity<InputState>,
        remark: Entity<InputState>,
        arguments: Entity<InputState>,
        run_as_admin: bool,
    },
    AddText {
        sub_id: String,
        item_type: LauncherItemType,
        path: Entity<InputState>,
        name: Entity<InputState>,
        remark: Entity<InputState>,
        name_edited: bool,
        auto_filling: bool,
    },
    UwpPicker {
        sub_id: String,
        search: Entity<InputState>,
        apps: Vec<crate::services::icon_service::InstalledApp>,
        selected: Option<String>,
        loading: bool,
    },
    Confirm {
        title: String,
        message: String,
        action: ConfirmAction,
    },
    Message {
        title: String,
        message: String,
    },
}

#[derive(Clone)]
enum ConfirmAction {
    DeleteCategory(String),
    DeleteItem {
        cat_id: String,
        sub_id: String,
        item_id: String,
    },
}

pub struct MainWindow {
    host: Host,
    hwnd: HWND,
    selected_category: usize,
    current_sub: Option<String>,
    left_pane_width: f64,
    search_input: Entity<InputState>,
    search_open: bool,
    search_selected: usize,
    menu: Option<MenuState>,
    dialog: Option<MainDialog>,
    dialog_error: Option<String>,
    pending_action: Option<PendingAction>,
    splitter_dragging: bool,
    suppress_click_until: Option<Instant>,
    // ===== 主面板平滑滚动状态 =====
    /// 当前绘制偏移（向下为正，单位 px）。
    panel_scroll_y: f32,
    /// 弹簧速度（px/s），用于连续滚轮时的平滑衔接。
    panel_scroll_velocity: f32,
    /// 目标偏移（向下为正）。
    panel_scroll_target: f32,
    /// 是否已有滚动动画循环在运行。
    panel_scroll_animating: bool,
    /// 视口高度（由 on_prepaint 实时测量）。
    panel_scroll_viewport: Rc<Cell<f32>>,
    /// 内容总高度（由 on_prepaint 实时测量）。
    panel_scroll_content: Rc<Cell<f32>>,
    /// 项目拖拽时的实时排序预览。
    drag_preview: Option<DragPreview>,
    emoji_input: Entity<InputState>,
    focus_handle: FocusHandle,
    _subs: Vec<Subscription>,
}

const EMOJI_LIST: [&str; 60] = [
    "😀", "😃", "😄", "😁", "😆", "😅", "😂", "🙂", "😉", "😊", "😍", "🥰", "😘", "😜", "🤔",
    "🤗", "😎", "🥳", "😴", "😢", "😡", "👍", "👎", "👌", "✌️", "🤝", "👏", "🙏", "💪", "🧠",
    "❤️", "🧡", "💛", "💚", "💙", "💜", "⭐", "🔥", "✨", "🎉", "🎮", "🎵", "📁", "📄", "📌",
    "📝", "🔧", "⚙️", "💻", "🖥️", "🌐", "🔗", "📷", "🎨", "🕒", "☁️", "🚀", "💡", "🔒", "📊",
];

impl MainWindow {
    pub fn new(host: Host, hwnd: HWND, window: &mut Window, cx: &mut Context<Self>) -> Self {
        ui::install_hide_on_close(window, cx);
        window.set_window_title(&crate::state::display_title());
        let search_input = ui::new_input(window, cx, &t("Main.Search.Placeholder"), "");
        let emoji_input = ui::new_input(window, cx, &t("IconPicker.EmojiInput"), "");
        let focus_handle = cx.focus_handle();
        let subs = vec![
            cx.subscribe(&search_input, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.search_selected = 0;
                    cx.notify();
                }
            }),
            cx.subscribe(&emoji_input, |_this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        let settings = host.settings_snapshot();
        let mut this = Self {
            host,
            hwnd,
            selected_category: 0,
            current_sub: None,
            left_pane_width: settings.left_pane_width.max(120.0),
            search_input,
            search_open: false,
            search_selected: 0,
            menu: None,
            dialog: None,
            dialog_error: None,
            pending_action: None,
            splitter_dragging: false,
            suppress_click_until: None,
            panel_scroll_y: 0.0,
            panel_scroll_velocity: 0.0,
            panel_scroll_target: 0.0,
            panel_scroll_animating: false,
            panel_scroll_viewport: Rc::new(Cell::new(0.0)),
            panel_scroll_content: Rc::new(Cell::new(0.0)),
            drag_preview: None,
            emoji_input,
            focus_handle,
            _subs: subs,
        };
        this.ensure_selection();
        ui::apply_theme_and_backdrop(window, cx);
        let host = this.host.clone();
        let rx = host.subscribe();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                if this
                    .update_in(cx, |this, window, cx| this.on_host_event(event, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        spawn_geometry_watcher(crate::app::WindowKind::Main, hwnd, window, cx);
        let start_show = settings.start_behavior == StartBehavior::Show;
        let host2 = this.host.clone();
        cx.spawn_in(window, async move |this, cx| {
            smol::Timer::after(std::time::Duration::from_millis(80)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                window.focus(&this.focus_handle, cx);
            });
            if start_show {
                let s = host2.settings_snapshot();
                platform::position_window(
                    hwnd,
                    s.show_position,
                    s.window_width,
                    s.window_height,
                    s.last_window_x,
                    s.last_window_y,
                );
                platform::set_always_on_top(hwnd, s.always_on_top);
                platform::show_window(hwnd, s.always_on_top);
            }
        })
        .detach();
        this
    }

    fn ensure_selection(&mut self) {
        let data = self.host.launcher_snapshot();
        if self.selected_category >= data.categories.len() {
            self.selected_category = 0;
        }
        let valid_sub = self.current_sub.as_ref().and_then(|id| {
            data.categories
                .get(self.selected_category)?
                .sub_categories
                .iter()
                .any(|s| &s.id == id)
                .then(|| id.clone())
        });
        self.current_sub = valid_sub.or_else(|| {
            data.categories
                .get(self.selected_category)?
                .sub_categories
                .first()
                .map(|s| s.id.clone())
        });
    }

    fn on_host_event(&mut self, event: HostEvent, window: &mut Window, cx: &mut Context<Self>) {
        match &event {
            HostEvent::LauncherChanged | HostEvent::LauncherCategoriesChanged => {
                self.ensure_selection();
                self.host.prefetch_icons();
            }
            HostEvent::SettingsChanged | HostEvent::LanguageChanged => {
                ui::apply_theme_and_backdrop(window, cx);
                self.left_pane_width = self.host.settings_snapshot().left_pane_width.max(120.0);
            }
            HostEvent::UwpAppsLoaded(apps) => {
                if let Some(MainDialog::UwpPicker {
                    apps: list,
                    loading,
                    ..
                }) = &mut self.dialog
                {
                    *list = apps.clone();
                    *loading = false;
                }
            }
            _ => {}
        }
        crate::app::route_host_event(event, cx);
        cx.notify();
    }

    fn title(&self) -> String {
        crate::state::display_title()
    }

    fn make_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        placeholder: &str,
        value: &str,
    ) -> Entity<InputState> {
        let entity = ui::new_input(window, cx, placeholder, value);
        let sub = cx.subscribe(&entity, |_this, _, _: &InputEvent, cx| {
            cx.notify();
        });
        self._subs.push(sub);
        entity
    }

    // ===== 主面板平滑滚动 =====

    /// 当前可滚动的最大距离（内容高度 - 视口高度）。
    fn panel_scroll_max(&self) -> f32 {
        (self.panel_scroll_content.get() - self.panel_scroll_viewport.get()).max(0.0)
    }

    /// 切换分类/子分类后回到顶部。
    fn reset_panel_scroll(&mut self) {
        self.panel_scroll_y = 0.0;
        self.panel_scroll_velocity = 0.0;
        self.panel_scroll_target = 0.0;
        self.panel_scroll_content.set(0.0);
    }

    /// 处理面板滚轮事件：只累计目标位置，由动画循环用临界阻尼弹簧追上，产生平滑滚动。
    fn on_panel_scroll(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let delta_y = match event.delta {
            ScrollDelta::Lines(p) => {
                if p.y != 0.0 {
                    p.y * PANEL_SCROLL_LINE_PX
                } else {
                    p.x * PANEL_SCROLL_LINE_PX
                }
            }
            ScrollDelta::Pixels(p) => {
                let y = f32::from(p.y);
                if y != 0.0 {
                    y
                } else {
                    f32::from(p.x)
                }
            }
        };
        if delta_y == 0.0 {
            return;
        }
        // GPUI 滚轮向上为正，而这里的 panel_scroll_y 向下为正。
        let max_scroll = self.panel_scroll_max();
        self.panel_scroll_target =
            (self.panel_scroll_target - delta_y).clamp(0.0, max_scroll);
        self.ensure_panel_scroll_animation(window, cx);
        cx.notify();
    }

    /// 启动/复用弹簧动画任务：按临界阻尼解析解推进偏移，结束后自动停下。
    fn ensure_panel_scroll_animation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel_scroll_animating {
            return;
        }
        self.panel_scroll_animating = true;
        cx.spawn_in(window, async move |this, cx| {
            let mut last = Instant::now();
            loop {
                smol::Timer::after(Duration::from_millis(16)).await;
                let now = Instant::now();
                let dt = now.duration_since(last).as_secs_f32().clamp(0.001, 0.05);
                last = now;
                let keep = this
                    .update_in(cx, |this, _window, cx| {
                        let target = this
                            .panel_scroll_target
                            .clamp(0.0, this.panel_scroll_max());
                        let omega = PANEL_SCROLL_SPRING_OMEGA;
                        // 临界阻尼弹簧解析解：不会有任何过冲/回弹。
                        let d = this.panel_scroll_y - target;
                        let b = this.panel_scroll_velocity + omega * d;
                        let decay = (-omega * dt).exp();
                        let new_y = target + (d + b * dt) * decay;
                        let new_v = (this.panel_scroll_velocity - omega * b * dt) * decay;
                        if (new_y - target).abs() < 0.35 && new_v.abs() < 4.0 {
                            this.panel_scroll_y = target;
                            this.panel_scroll_velocity = 0.0;
                            this.panel_scroll_animating = false;
                            cx.notify();
                            false
                        } else {
                            this.panel_scroll_y = new_y;
                            this.panel_scroll_velocity = new_v;
                            cx.notify();
                            true
                        }
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    /// 包裹一个可平滑滚动的区域：内部内容绝对定位并按弹簧偏移平移，右侧画细滚动条。
    fn panel_scroll_view(
        &self,
        id: &'static str,
        content: impl IntoElement + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let viewport_h = self.panel_scroll_viewport.get();
        let content_h = self.panel_scroll_content.get();
        let max_scroll = (content_h - viewport_h).max(0.0);
        let y = self.panel_scroll_y.clamp(0.0, max_scroll);
        let viewport_cell = Rc::clone(&self.panel_scroll_viewport);
        let content_cell = Rc::clone(&self.panel_scroll_content);

        let scrollbar = (max_scroll > 0.5 && viewport_h > 0.0).then(|| {
            let track_h = (viewport_h - 16.0).max(1.0);
            let thumb_h = (track_h * viewport_h / content_h.max(1.0)).clamp(24.0, track_h);
            let progress = if max_scroll > 0.0 {
                (y / max_scroll).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let thumb_top = 8.0 + (track_h - thumb_h) * progress;
            div()
                .absolute()
                .right(px(3.))
                .top(px(thumb_top))
                .w(px(4.))
                .h(px(thumb_h))
                .rounded_full()
                .bg(ui::text_muted(cx).opacity(0.45))
                .into_any_element()
        });

        div()
            .id(id)
            .relative()
            .w_full()
            .flex_1()
            .min_h(px(0.))
            .overflow_hidden()
            .on_prepaint(move |bounds, _, _| {
                viewport_cell.set(f32::from(bounds.size.height));
            })
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                cx.stop_propagation();
                this.on_panel_scroll(event, window, cx);
            }))
            .child(
                div()
                    .id("panel-scroll-content")
                    .absolute()
                    .top(px(-y))
                    .left(px(0.))
                    .right(px(0.))
                    .on_prepaint(move |bounds, _, _| {
                        content_cell.set(f32::from(bounds.size.height));
                    })
                    .child(content),
            )
            .children(scrollbar)
            .into_any_element()
    }

    fn hide_window(&mut self) {
        self.menu = None;
        self.search_open = false;
        self.dialog = None;
        platform::hide_window(self.hwnd);
    }

    fn launch_item(
        &mut self,
        item: &LauncherItem,
        as_admin: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ok = launcher_service::launch_item(item, as_admin).is_ok();
        if ok && !as_admin {
            let settings = self.host.settings_snapshot();
            let keep_open = window.modifiers().control;
            if settings.after_launch == AfterLaunchBehavior::Hide && !keep_open {
                self.hide_window();
            }
        } else if !ok && !as_admin {
            self.dialog = Some(MainDialog::Message {
                title: t("Dialog.Error"),
                message: crate::i18n::tf("Main.LaunchFailed", &[&item.name]),
            });
        }
        cx.notify();
    }

    fn save_data(&self, data: LauncherData) {
        self.host.set_launcher_data(data);
    }

    fn current_category_id(&self) -> String {
        let data = self.host.launcher_snapshot();
        data.categories
            .get(self.selected_category)
            .map(|c| c.id.clone())
            .unwrap_or_default()
    }

    fn add_items_to_sub(&self, sub_id: &str, items: Vec<LauncherItem>) {
        let mut data = self.host.launcher_snapshot();
        for cat in &mut data.categories {
            for sub in &mut cat.sub_categories {
                if sub.id == sub_id {
                    sub.items.extend(items);
                    self.save_data(data);
                    return;
                }
            }
        }
    }

    fn open_category_dialog(
        &mut self,
        category_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let data = self.host.launcher_snapshot();
        let (name_val, icon_val) = category_id
            .as_ref()
            .and_then(|id| {
                data.categories
                    .iter()
                    .find(|c| &c.id == id)
                    .map(|c| (c.name.clone(), c.icon.clone()))
            })
            .unwrap_or_default();
        let name = self.make_input(window, cx, &t("Dialog.CategoryName"), &name_val);
        let emoji_input = self.make_input(window, cx, &t("IconPicker.EmojiInput"), "");
        self.dialog_error = None;
        self.dialog = Some(MainDialog::CategoryEdit {
            category_id,
            name,
            icon: icon_val,
            emoji_input,
        });
        cx.notify();
    }

    fn open_sub_dialog(
        &mut self,
        cat_id: String,
        sub_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let data = self.host.launcher_snapshot();
        let (name_val, icon_val) = sub_id
            .as_ref()
            .and_then(|id| {
                data.categories
                    .iter()
                    .find(|c| c.id == cat_id)?
                    .sub_categories
                    .iter()
                    .find(|s| &s.id == id)
                    .map(|s| (s.name.clone(), s.icon.clone()))
            })
            .unwrap_or_default();
        let name = self.make_input(window, cx, &t("Dialog.SubCategoryName"), &name_val);
        let emoji_input = self.make_input(window, cx, &t("IconPicker.EmojiInput"), "");
        self.dialog_error = None;
        self.dialog = Some(MainDialog::SubEdit {
            cat_id,
            sub_id,
            name,
            icon: icon_val,
            emoji_input,
        });
        cx.notify();
    }

    fn open_item_edit_dialog(
        &mut self,
        cat_id: String,
        sub_id: String,
        item_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let data = self.host.launcher_snapshot();
        let Some(item) = data
            .categories
            .iter()
            .find(|c| c.id == cat_id)
            .and_then(|c| c.sub_categories.iter().find(|s| s.id == sub_id))
            .and_then(|s| s.items.iter().find(|i| i.id == item_id))
            .cloned()
        else {
            return;
        };
        let name = self.make_input(window, cx, &t("Dialog.ItemName"), &item.name);
        let path = self.make_input(window, cx, &t("Dialog.ItemPath"), &item.path);
        let remark = self.make_input(window, cx, &t("Dialog.ItemRemark"), &item.remark);
        let arguments = self.make_input(window, cx, &t("Dialog.ItemArguments"), &item.arguments);
        self.dialog_error = None;
        self.dialog = Some(MainDialog::ItemEdit {
            cat_id,
            sub_id,
            item_id,
            item_type: item.item_type,
            name,
            path,
            remark,
            arguments,
            run_as_admin: item.run_as_admin,
        });
        cx.notify();
    }

    fn open_add_text_dialog(
        &mut self,
        sub_id: String,
        item_type: LauncherItemType,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let placeholder = if item_type == LauncherItemType::Url {
            t("Dialog.ItemUrl")
        } else {
            t("Dialog.ItemProtocol")
        };
        let path = self.make_input(window, cx, &placeholder, "");
        let name = self.make_input(window, cx, &t("Dialog.ItemName"), "");
        let remark = self.make_input(window, cx, &t("Dialog.ItemRemark"), "");
        // 路径/名称变化：网址输入合法时若名称未被手动填写，自动用主机名回填（与 C# 版一致）
        let path_sub = cx.subscribe_in(&path, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                let Some(MainDialog::AddText {
                    item_type,
                    path,
                    name,
                    name_edited,
                    auto_filling,
                    ..
                }) = this.dialog.as_mut()
                else {
                    return;
                };
                if *item_type != LauncherItemType::Url || *name_edited || *auto_filling {
                    cx.notify();
                    return;
                }
                let text = path.read(cx).value().trim().to_string();
                if !is_valid_url_input(&text) {
                    cx.notify();
                    return;
                }
                let normalized = normalize_url_input(&text);
                let auto = url::Url::parse(&normalized)
                    .ok()
                    .and_then(|u| u.host_str().filter(|h| !h.is_empty()).map(|h| h.to_string()))
                    .unwrap_or_else(|| normalized.clone());
                if *auto_filling {
                    cx.notify();
                    return;
                }
                *auto_filling = true;
                name.update(cx, |st, cx| st.set_value(auto, window, cx));
                // 程序回填可能同步触发 Change 回调，恢复标记后手动写入不覆盖 name_edited
                if let Some(MainDialog::AddText { auto_filling, .. }) = this.dialog.as_mut() {
                    *auto_filling = false;
                }
            }
            cx.notify();
        });
        let name_sub = cx.subscribe_in(&name, window, |this, _, event: &InputEvent, _w, cx| {
            if matches!(event, InputEvent::Change) {
                if let Some(MainDialog::AddText {
                    name,
                    name_edited,
                    auto_filling,
                    ..
                }) = this.dialog.as_mut()
                {
                    if !*auto_filling {
                        *name_edited = !name.read(cx).value().is_empty();
                    }
                }
            }
            cx.notify();
        });
        self._subs.push(path_sub);
        self._subs.push(name_sub);
        self.dialog_error = None;
        self.dialog = Some(MainDialog::AddText {
            sub_id,
            item_type,
            path,
            name,
            remark,
            name_edited: false,
            auto_filling: false,
        });
        cx.notify();
    }

    fn open_uwp_picker(&mut self, sub_id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let search = self.make_input(window, cx, &t("Main.UwpPicker.Search"), "");
        self.dialog_error = None;
        self.dialog = Some(MainDialog::UwpPicker {
            sub_id,
            search,
            apps: Vec::new(),
            selected: None,
            loading: true,
        });
        let host = self.host.clone();
        std::thread::spawn(move || {
            let apps = crate::services::icon_service::get_installed_apps(false);
            host.emit(HostEvent::UwpAppsLoaded(apps.clone()));
            let mut any = false;
            for app in &apps {
                if host.cache_uwp_app_icon(&app.aumid) {
                    any = true;
                }
                if any && apps.len() > 24 {
                    // 分块通知界面，避免一次性提取过久
                    host.emit(HostEvent::IconCacheUpdated);
                    any = false;
                }
            }
            if any {
                host.emit(HostEvent::IconCacheUpdated);
            }
        });
        cx.notify();
    }

    fn flush_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self.pending_action.take() else {
            return;
        };
        match action {
            PendingAction::OpenCategoryNew => self.open_category_dialog(None, window, cx),
            PendingAction::OpenCategoryEdit(id) => self.open_category_dialog(id, window, cx),
            PendingAction::OpenSubNew(cat_id) => self.open_sub_dialog(cat_id, None, window, cx),
            PendingAction::OpenSubEdit(cat_id, sub_id) => {
                self.open_sub_dialog(cat_id, Some(sub_id), window, cx)
            }
            PendingAction::OpenItemEdit {
                cat_id,
                sub_id,
                item_id,
            } => self.open_item_edit_dialog(cat_id, sub_id, item_id, window, cx),
            PendingAction::Launch(item, admin) => self.launch_item(&item, admin, window, cx),
            PendingAction::AddFromMenu { sub_id, kind } => match kind.as_str() {
                "url" => self.open_add_text_dialog(sub_id, LauncherItemType::Url, window, cx),
                "protocol" => {
                    self.open_add_text_dialog(sub_id, LauncherItemType::Protocol, window, cx)
                }
                "uwp" => self.open_uwp_picker(sub_id, window, cx),
                other => {
                    let picked = match other {
                        "folder" => platform::pick_folder(None),
                        "exe" => platform::pick_open_file(Some("exe")),
                        "lnk" => platform::pick_open_file(Some("lnk")),
                        _ => platform::pick_open_file(None),
                    };
                    let Some(path) = picked else { return };
                    let mut items =
                        crate::services::launcher::resolve_dropped_paths(&[path.clone()]);
                    if items.is_empty() {
                        let ext = std::path::Path::new(&path)
                            .extension()
                            .map(|e| e.to_string_lossy().to_lowercase())
                            .unwrap_or_default();
                        let item_type = match other {
                            "folder" => LauncherItemType::Folder,
                            "exe" => LauncherItemType::Exe,
                            "lnk" => LauncherItemType::Lnk,
                            _ if ext == "exe" => LauncherItemType::Exe,
                            _ => LauncherItemType::File,
                        };
                        items.push(LauncherItem {
                            name: item_default_name(&path),
                            path,
                            item_type,
                            ..Default::default()
                        });
                    }
                    self.add_items_to_sub(&sub_id, items);
                }
            },
            PendingAction::RefreshSub(sub_id) => {
                let (total, missing) = self.host.recheck_missing_async(sub_id);
                if total == 0 {
                    self.dialog = Some(MainDialog::Message {
                        title: t("Main.Item.RefreshItems"),
                        message: t("Main.Item.RefreshItems.Empty"),
                    });
                } else if missing > 0 {
                    self.dialog = Some(MainDialog::Message {
                        title: t("Main.Item.RefreshItems"),
                        message: crate::i18n::tf(
                            "Main.Item.RefreshItems.FoundMissing",
                            &[&total.to_string(), &missing.to_string()],
                        ),
                    });
                }
            }
        }
    }

    fn save_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog_ref) = self.dialog.as_ref() else {
            return;
        };
        enum Kind {
            Category,
            Sub,
            Manage,
            Item,
            AddText,
            Uwp,
            Confirm,
            Message,
        }
        let kind = match dialog_ref {
            MainDialog::CategoryEdit { .. } => Kind::Category,
            MainDialog::SubEdit { .. } => Kind::Sub,
            MainDialog::ManageSubs { .. } => Kind::Manage,
            MainDialog::ItemEdit { .. } => Kind::Item,
            MainDialog::AddText { .. } => Kind::AddText,
            MainDialog::UwpPicker { .. } => Kind::Uwp,
            MainDialog::Confirm { .. } => Kind::Confirm,
            MainDialog::Message { .. } => Kind::Message,
        };
        match kind {
            Kind::Category => {
                let Some(MainDialog::CategoryEdit {
                    category_id,
                    name,
                    icon,
                    ..
                }) = self.dialog.take()
                else {
                    return;
                };
                let name_val = name.read(cx).value().trim().to_string();
                if name_val.is_empty() {
                    cx.notify();
                    return;
                }
                let mut data = self.host.launcher_snapshot();
                if let Some(id) = category_id {
                    if let Some(cat) = data.categories.iter_mut().find(|c| c.id == id) {
                        cat.name = name_val;
                        cat.icon = icon;
                    }
                } else {
                    let mut sub = LauncherSubCategory::default();
                    sub.name = t("Main.DefaultSubCategory");
                    let mut cat = LauncherCategory::default();
                    cat.name = name_val;
                    cat.icon = icon;
                    cat.sub_categories.push(sub);
                    data.categories.push(cat);
                    self.selected_category = data.categories.len() - 1;
                    self.current_sub = None;
                    self.reset_panel_scroll();
                }
                self.save_data(data);
                self.ensure_selection();
            }
            Kind::Sub => {
                let Some(MainDialog::SubEdit {
                    cat_id,
                    sub_id,
                    name,
                    icon,
                    ..
                }) = self.dialog.take()
                else {
                    return;
                };
                let name_val = name.read(cx).value().trim().to_string();
                if name_val.is_empty() {
                    cx.notify();
                    return;
                }
                let mut data = self.host.launcher_snapshot();
                if let Some(cat) = data.categories.iter_mut().find(|c| c.id == cat_id) {
                    if let Some(id) = sub_id {
                        if let Some(sub) = cat.sub_categories.iter_mut().find(|s| s.id == id) {
                            sub.name = name_val;
                            sub.icon = icon;
                        }
                    } else {
                        let mut sub = LauncherSubCategory::default();
                        sub.name = name_val;
                        sub.icon = icon;
                        cat.sub_categories.push(sub);
                    }
                }
                self.save_data(data);
                self.ensure_selection();
            }
            Kind::Manage | Kind::Message => {
                self.dialog = None;
            }
            Kind::Item => {
                let Some(MainDialog::ItemEdit {
                    cat_id,
                    sub_id,
                    item_id,
                    name,
                    path,
                    remark,
                    arguments,
                    run_as_admin,
                    ..
                }) = self.dialog.take()
                else {
                    return;
                };
                let name_val = name.read(cx).value().trim().to_string();
                let path_val = path.read(cx).value().trim().to_string();
                let remark_val = remark.read(cx).value().to_string();
                let args_val = arguments.read(cx).value().to_string();
                let mut data = self.host.launcher_snapshot();
                for cat in &mut data.categories {
                    if cat.id != cat_id {
                        continue;
                    }
                    for sub in &mut cat.sub_categories {
                        if sub.id != sub_id {
                            continue;
                        }
                        if let Some(item) = sub.items.iter_mut().find(|i| i.id == item_id) {
                            item.name = name_val.clone();
                            item.path = path_val.clone();
                            item.remark = remark_val.clone();
                            item.arguments = args_val.clone();
                            item.run_as_admin = run_as_admin;
                            item.is_missing = is_item_missing(item.item_type, &item.path);
                            break;
                        }
                        break;
                    }
                }
                crate::services::icon_service::delete_item_icon_cache(&item_id);
                self.save_data(data);
            }
            Kind::AddText => {
                let Some(MainDialog::AddText {
                    sub_id,
                    item_type,
                    path,
                    name,
                    remark,
                    ..
                }) = self.dialog.as_ref()
                else {
                    return;
                };
                let path_text = path.read(cx).value().trim().to_string();
                let valid = if *item_type == LauncherItemType::Url {
                    is_valid_url_input(&path_text)
                } else {
                    is_valid_protocol_input(&path_text)
                };
                if !valid {
                    if !path_text.is_empty() {
                        self.dialog_error = Some(if *item_type == LauncherItemType::Url {
                            t("Dialog.UrlInvalid")
                        } else {
                            t("Dialog.ProtocolInvalid")
                        });
                    }
                    cx.notify();
                    return;
                }
                let sub_id = sub_id.clone();
                let item_type = *item_type;
                let normalized = if item_type == LauncherItemType::Url {
                    normalize_url_input(&path_text)
                } else {
                    path_text
                };
                let mut name_val = name.read(cx).value().trim().to_string();
                if name_val.is_empty() {
                    if item_type == LauncherItemType::Url {
                        if let Ok(uri) = url::Url::parse(&normalized) {
                            if let Some(host) = uri.host_str().filter(|h| !h.is_empty()) {
                                name_val = host.to_string();
                            } else {
                                name_val = normalized.clone();
                            }
                        } else {
                            name_val = normalized.clone();
                        }
                    } else {
                        name_val = normalized.clone();
                    }
                }
                let remark_val = remark.read(cx).value().trim().to_string();
                self.dialog = None;
                self.dialog_error = None;
                self.add_items_to_sub(
                    &sub_id,
                    vec![LauncherItem {
                        name: name_val,
                        path: normalized,
                        item_type,
                        remark: remark_val,
                        ..Default::default()
                    }],
                );
            }
            Kind::Uwp => {
                let Some(MainDialog::UwpPicker {
                    sub_id,
                    apps,
                    selected,
                    ..
                }) = self.dialog.as_ref()
                else {
                    return;
                };
                let Some(aumid) = selected.clone() else {
                    return;
                };
                let app_name = apps
                    .iter()
                    .find(|a| a.aumid == aumid)
                    .map(|a| a.name.clone())
                    .unwrap_or_else(|| aumid.clone());
                let sub_id = sub_id.clone();
                self.dialog = None;
                self.add_items_to_sub(
                    &sub_id,
                    vec![LauncherItem {
                        name: app_name,
                        path: format!("{UWP_PATH_PREFIX}{aumid}"),
                        item_type: LauncherItemType::Uwp,
                        ..Default::default()
                    }],
                );
            }
            Kind::Confirm => {
                let Some(MainDialog::Confirm { action, .. }) = self.dialog.take() else {
                    return;
                };
                match action {
                    ConfirmAction::DeleteCategory(cat_id) => {
                        let mut data = self.host.launcher_snapshot();
                        data.categories.retain(|c| c.id != cat_id);
                        self.selected_category = 0;
                        self.current_sub = None;
                        self.reset_panel_scroll();
                        self.save_data(data);
                        self.ensure_selection();
                    }
                    ConfirmAction::DeleteItem {
                        cat_id,
                        sub_id,
                        item_id,
                    } => {
                        let mut data = self.host.launcher_snapshot();
                        for cat in &mut data.categories {
                            if cat.id != cat_id {
                                continue;
                            }
                            for sub in &mut cat.sub_categories {
                                if sub.id == sub_id {
                                    sub.items.retain(|i| i.id != item_id);
                                    crate::services::icon_service::delete_item_icon_cache(
                                        &item_id,
                                    );
                                }
                            }
                        }
                        self.save_data(data);
                    }
                }
            }
        }
        let _ = window;
        cx.notify();
    }

    fn cancel_dialog(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.dialog, Some(MainDialog::Message { .. }) | Some(MainDialog::ManageSubs { .. })) {
            self.dialog = None;
        } else {
            self.dialog = None;
        }
        self.dialog_error = None;
        cx.notify();
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.control && keystroke.key.eq_ignore_ascii_case("f") {
            self.search_open = true;
            self.search_selected = 0;
            self.menu = None;
            self.search_input.update(cx, |state, cx| {
                state.set_value("", window, cx);
                state.focus(window, cx);
            });
            cx.notify();
            return;
        }
        if self.search_open {
            match keystroke.key.as_str() {
                "escape" => {
                    self.search_open = false;
                    cx.notify();
                }
                "down" => {
                    let (_, results) = self.search_results(cx);
                    if !results.is_empty() {
                        self.search_selected =
                            (self.search_selected + 1).min(results.len() - 1);
                    }
                    cx.notify();
                }
                "up" => {
                    self.search_selected = self.search_selected.saturating_sub(1);
                    cx.notify();
                }
                "enter" => {
                    let (_, results) = self.search_results(cx);
                    if let Some((item, _, _)) = results.get(self.search_selected).cloned() {
                        self.search_open = false;
                        self.launch_item(&item, false, window, cx);
                    }
                }
                _ => {}
            }
            return;
        }
        if keystroke.key == "escape" {
            if self.dialog.is_some() {
                self.dialog = None;
                self.dialog_error = None;
                cx.notify();
            } else if self.menu.is_some() {
                self.menu = None;
                cx.notify();
            } else {
                self.hide_window();
            }
        }
    }

    fn search_results(&self, cx: &Context<Self>) -> (String, Vec<(LauncherItem, String, String)>) {
        let query = self
            .search_input
            .read(cx)
            .value()
            .to_string()
            .trim()
            .to_lowercase();
        if query.is_empty() {
            return (query, Vec::new());
        }
        let pinyin_query: String = query.chars().filter(|c| !c.is_whitespace()).collect();
        let data = self.host.launcher_snapshot();
        let mut results = Vec::new();
        for cat in &data.categories {
            for sub in &cat.sub_categories {
                for item in &sub.items {
                    let name_lower = item.name.to_lowercase();
                    let (full_py, initials) = name_pinyin(&item.name);
                    let matched = name_lower.contains(&query)
                        || (!pinyin_query.is_empty()
                            && (full_py.contains(&pinyin_query)
                                || initials.contains(&pinyin_query)));
                    if matched {
                        results.push((item.clone(), cat.name.clone(), sub.name.clone()));
                        if results.len() >= 50 {
                            return (query, results);
                        }
                    }
                }
            }
        }
        (query, results)
    }

    fn render_category_icon(&self, icon: &str, size: f64, cx: &Context<Self>) -> AnyElement {
        let _ = cx;
        if size <= 0.0 || icon.trim().is_empty() {
            return div().into_any_element();
        }
        if crate::services::icon_service::is_emoji_icon(icon) {
            return div()
                .w(px(size as f32))
                .h(px(size as f32))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px((size as f32 - 2.0).max(12.0)))
                .child(icon.to_string())
                .into_any_element();
        }
        if let Some(png) = self.host.category_icon_png(icon) {
            return img(ui::png_image(&png))
                .w(px(size as f32))
                .h(px(size as f32))
                .into_any_element();
        }
        div().into_any_element()
    }

    fn render_item_icon(&self, item: &LauncherItem, size: f64) -> AnyElement {
        if size <= 0.0 {
            return div().into_any_element();
        }
        if let Some(png) = self.host.cached_item_icon(item) {
            return img(ui::png_image(&png))
                .w(px(size as f32))
                .h(px(size as f32))
                .into_any_element();
        }
        let glyph = match item.item_type {
            LauncherItemType::Url | LauncherItemType::Protocol | LauncherItemType::Uwp => "🔗",
            LauncherItemType::Folder => "📁",
            _ => "📄",
        };
        div()
            .w(px(size as f32))
            .h(px(size as f32))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px((size as f32).min(24.0)))
            .child(glyph)
            .into_any_element()
    }

    fn render_item_button(
        &self,
        item: &LauncherItem,
        sub_id: &str,
        settings: &AppSettings,
        list_mode: bool,
        button_h: f64,
        max_text_w: f64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors;
        let icon_size = settings.item_icon_size;
        let text_size = settings.item_text_size;
        let icon_el = self.render_item_icon(item, icon_size);
        // 平铺模式下按钮宽度 = 格子宽度（含左右间距）减去间距，行内用 gap 留出间距。
        let button_w = if list_mode {
            0.0
        } else {
            (settings.compute_item_cell_width() - settings.item_horizontal_spacing).max(40.0)
        };
        // 文字块使用确定的宽度 + 最多行数裁切，超出部分显示省略号（对齐 C# MaxLines + CharacterEllipsis）。
        let max_lines = settings.item_text_max_lines.clamp(1, 3) as usize;
        let text_el = (text_size > 0.0).then(|| {
            let text = div()
                .w(px(max_text_w as f32))
                .text_size(px(text_size as f32))
                .line_height(px(text_size as f32 * 1.35))
                .text_color(colors.foreground)
                .text_align(if list_mode {
                    TextAlign::Left
                } else {
                    TextAlign::Center
                })
                .line_clamp(max_lines)
                .text_ellipsis()
                .overflow_hidden()
                .child(item.name.clone());
            text.into_any_element()
        });
        let content = match settings.item_text_position {
            ItemTextPosition::Below => div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .child(icon_el)
                .when_some(text_el, |d, t| d.child(t)),
            ItemTextPosition::Left => div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.))
                .when_some(text_el, |d, t| d.child(t))
                .child(icon_el),
            ItemTextPosition::Right => div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.))
                .child(icon_el)
                .when_some(text_el, |d, t| d.child(t)),
        };
        let tooltip_text = {
            let mut s = item.name.clone();
            s.push('\n');
            s.push_str(&format!("{}: {}", t("Main.Item.Tooltip.Path"), item.path));
            if !item.remark.trim().is_empty() {
                s.push('\n');
                s.push_str(&format!("{}: {}", t("Main.Item.Tooltip.Remark"), item.remark));
            }
            if !item.arguments.trim().is_empty() {
                s.push('\n');
                s.push_str(&format!(
                    "{}: {}",
                    t("Main.Item.Tooltip.Arguments"),
                    item.arguments
                ));
            }
            s
        };
        let item_click = item.clone();
        let item_ctx = item.clone();
        let sub_id_ctx = sub_id.to_string();
        let item_drop = item.clone();
        let sub_for_drop = sub_id.to_string();
        let activate_double = settings.item_activate_mode == ItemActivateMode::DoubleClick;
        let align = settings.item_content_alignment;
        let item_hover_bg = ui::hover_bg(cx);
        let item_hover_border = ui::stroke_bg(cx);
        // 正在拖拽的源项目降低不透明度，实时重排时能看出哪一项在移动。
        let is_dragging = self
            .drag_preview
            .as_ref()
            .is_some_and(|p| p.sub_id == sub_id && p.item_id == item.id);
        let ghost_name = item.name.clone();
        let ghost_icon = self.host.cached_item_icon(item).map(|b| ui::png_image(&b));
        let ghost_glyph = match item.item_type {
            LauncherItemType::Url | LauncherItemType::Protocol | LauncherItemType::Uwp => "🔗",
            LauncherItemType::Folder => "📁",
            _ => "📄",
        };
        let button = div()
            .id(format!("item-{}", item.id))
            .flex()
            .items_center()
            .px(px(6.))
            .py(px(6.))
            .rounded(px(6.))
            .border_1()
            .border_color(transparent_black())
            .bg(transparent_black())
            .overflow_hidden()
            .cursor_pointer()
            .hover(move |s| s.bg(item_hover_bg).border_color(item_hover_border))
            .when(list_mode, |d| d.w_full())
            .when(!list_mode, |d| d.w(px(button_w as f32)))
            .h(px(button_h as f32))
            .when(is_dragging, |d| d.opacity(0.32))
            .when(align == ItemHorizontalAlignment::Left, |d| d.justify_start())
            .when(align == ItemHorizontalAlignment::Center, |d| d.justify_center())
            .when(align == ItemHorizontalAlignment::Right, |d| d.justify_end())
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tooltip_text.clone()).build(window, cx)
            })
            .on_drag(
                ItemDrag {
                    from_sub_id: sub_id.to_string(),
                    item_id: item.id.clone(),
                },
                move |_, _, _, cx| {
                    cx.new(|_| ItemGhostView {
                        name: ghost_name.clone(),
                        icon: ghost_icon.clone(),
                        glyph: ghost_glyph,
                    })
                },
            )
            .on_drag_move::<ItemDrag>(cx.listener({
                let target_sub = sub_id.to_string();
                let target_item = item.id.clone();
                move |this, event: &DragMoveEvent<ItemDrag>, _window, cx| {
                    if !event.bounds.contains(&event.event.position) {
                        return;
                    }
                    let drag = event.drag(cx).clone();
                    this.preview_item_drag_move(&drag, &target_sub, &target_item, cx);
                }
            }))
            .on_drop(cx.listener(move |this, drag: &ItemDrag, _window, cx| {
                this.handle_item_drop(drag, &sub_for_drop, &item_drop.id, cx);
            }))
            .child(content)
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                {
                    cx.stop_propagation();
                    let cat_id = this.current_category_id();
                    this.menu = Some(MenuState {
                        pos: event.position,
                        kind: MenuKind::Item {
                            cat_id,
                            sub_id: sub_id_ctx.clone(),
                            item_id: item_ctx.id.clone(),
                        },
                    });
                    cx.notify();
                }
            }));
        let button = if activate_double {
            button.on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.click_count() >= 2 {
                    this.launch_item(&item_click, false, window, cx);
                }
            }))
        } else {
            button.on_click(cx.listener(move |this, _event: &ClickEvent, window, cx| {
                if this
                    .suppress_click_until
                    .map(|until| Instant::now() < until)
                    .unwrap_or(false)
                {
                    return;
                }
                this.launch_item(&item_click, false, window, cx);
            }))
        };
        button.into_any_element()
    }

    /// 拖动经过某个项目上方时，实时更新该子分类的预览顺序（拖到目标项目原来的格子）。
    fn preview_item_drag_move(
        &mut self,
        drag: &ItemDrag,
        target_sub: &str,
        target_item: &str,
        cx: &mut Context<Self>,
    ) {
        if drag.from_sub_id != target_sub || drag.item_id == target_item {
            return;
        }
        // 第一次进入预览时，从当前数据快照初始化顺序。
        let need_init = self
            .drag_preview
            .as_ref()
            .map(|p| p.sub_id != drag.from_sub_id || p.item_id != drag.item_id)
            .unwrap_or(true);
        if need_init {
            let data = self.host.launcher_snapshot();
            let Some(sub) = data
                .categories
                .iter()
                .flat_map(|c| c.sub_categories.iter())
                .find(|s| s.id == drag.from_sub_id)
            else {
                return;
            };
            self.drag_preview = Some(DragPreview {
                sub_id: drag.from_sub_id.clone(),
                item_id: drag.item_id.clone(),
                order: sub.items.iter().map(|i| i.id.clone()).collect(),
            });
        }
        let Some(preview) = self.drag_preview.as_mut() else {
            return;
        };
        let Some(old_idx) = preview.order.iter().position(|id| id == &drag.item_id) else {
            return;
        };
        let Some(target_idx) = preview.order.iter().position(|id| id == target_item) else {
            return;
        };
        if old_idx != target_idx {
            let moved = preview.order.remove(old_idx);
            preview.order.insert(target_idx.min(preview.order.len()), moved);
            cx.notify();
        }
    }

    /// 把当前预览顺序写回该子分类数据；返回是否有变化。
    fn commit_drag_preview(&mut self, preview: &DragPreview) -> bool {
        let mut data = self.host.launcher_snapshot();
        let mut changed = false;
        'outer: for cat in &mut data.categories {
            for sub in &mut cat.sub_categories {
                if sub.id != preview.sub_id {
                    continue;
                }
                let current_ids: Vec<String> = sub.items.iter().map(|i| i.id.clone()).collect();
                if current_ids != preview.order {
                    let mut old = std::mem::take(&mut sub.items);
                    let mut ordered = Vec::with_capacity(old.len());
                    for id in &preview.order {
                        if let Some(pos) = old.iter().position(|i| &i.id == id) {
                            ordered.push(old.remove(pos));
                        }
                    }
                    // 兜底保留预览期间新增/遗漏的项目。
                    ordered.append(&mut old);
                    sub.items = ordered;
                    changed = true;
                }
                break 'outer;
            }
        }
        if changed {
            self.save_data(data);
        }
        changed
    }

    fn handle_item_drop(
        &mut self,
        drag: &ItemDrag,
        target_sub: &str,
        target_item: &str,
        cx: &mut Context<Self>,
    ) {
        // 同子分类：直接提交拖拽过程中看到的实时预览顺序（所见即所得）。
        if drag.from_sub_id == target_sub {
            if let Some(preview) = self.drag_preview.take() {
                if preview.sub_id == drag.from_sub_id && preview.item_id == drag.item_id {
                    self.commit_drag_preview(&preview);
                    self.suppress_click_until =
                        Some(Instant::now() + Duration::from_millis(400));
                    cx.notify();
                    return;
                }
            }
            // 没有预览（如没有经过其它项目就松手）：落在空白处不改顺序。
            if target_item.is_empty() || target_item == drag.item_id {
                return;
            }
        }
        self.drag_preview = None;
        // 跨子分类或没有预览时的兜底：按目标位置插入。
        let mut data = self.host.launcher_snapshot();
        let mut moved: Option<LauncherItem> = None;
        'outer: for cat in &mut data.categories {
            for sub in &mut cat.sub_categories {
                if sub.id == drag.from_sub_id {
                    if let Some(pos) = sub.items.iter().position(|i| i.id == drag.item_id) {
                        moved = Some(sub.items.remove(pos));
                        break 'outer;
                    }
                }
            }
        }
        let Some(item) = moved else { return };
        for cat in &mut data.categories {
            for sub in &mut cat.sub_categories {
                if sub.id == target_sub {
                    let insert_at = if target_item.is_empty() {
                        sub.items.len()
                    } else {
                        sub.items
                            .iter()
                            .position(|i| i.id == target_item)
                            .map(|p| p + 1)
                            .unwrap_or(sub.items.len())
                    };
                    let idx = insert_at.min(sub.items.len());
                    sub.items.insert(idx, item);
                    self.save_data(data);
                    self.suppress_click_until =
                        Some(Instant::now() + Duration::from_millis(400));
                    cx.notify();
                    return;
                }
            }
        }
    }

    fn handle_category_drop(&mut self, drag: &CategoryDrag, target_cat: &str, cx: &mut Context<Self>) {
        let mut data = self.host.launcher_snapshot();
        let Some(from) = data.categories.iter().position(|c| c.id == drag.cat_id) else {
            return;
        };
        let Some(to) = data.categories.iter().position(|c| c.id == target_cat) else {
            return;
        };
        if from == to {
            return;
        }
        let cat = data.categories.remove(from);
        data.categories.insert(to.min(data.categories.len()), cat);
        self.save_data(data);
        self.ensure_selection();
        cx.notify();
    }

    fn render_panel(
        &self,
        settings: &AppSettings,
        data: &LauncherData,
        panel_width: f64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors;
        let paper_bg = ui::paper_bg(cx);
        let hover_bg = ui::hover_bg(cx);
        let Some(category) = data.categories.get(self.selected_category) else {
            return div().into_any_element();
        };
        if category.sub_categories.is_empty() {
            return div().size_full().into_any_element();
        }
        let active_id = self
            .current_sub
            .clone()
            .filter(|id| category.sub_categories.iter().any(|s| &s.id == id))
            .unwrap_or_else(|| category.sub_categories[0].id.clone());

        let render_items = |sub: &LauncherSubCategory,
                            inner_width: f64,
                            cx: &mut Context<Self>|
         -> AnyElement {
            let list_mode = settings.item_layout == ItemLayoutMode::List;
            let cell_width = settings.compute_item_cell_width().max(40.0);
            let h_spacing = settings.item_horizontal_spacing.max(0.0);
            let v_spacing = settings.item_vertical_spacing.max(0.0);
            let icon_size = settings.item_icon_size.max(0.0);
            let text_size = settings.item_text_size.max(0.0);
            let max_lines = settings.item_text_max_lines.clamp(1, 3) as usize;
            let line_height = (text_size as f32 * 1.35).max(1.0);

            // 文字可用宽度：格子宽度（含左右间距）减去间距与按钮内边距/边框；
            // 文字在图标左侧/右侧时还要再扣除图标宽度和间距。
            let icon_extra = match settings.item_text_position {
                ItemTextPosition::Left | ItemTextPosition::Right if icon_size > 0.0 => {
                    icon_size + 4.0
                }
                _ => 0.0,
            };
            let grid_text_w = (cell_width
                - h_spacing
                - AppSettings::ITEM_BUTTON_CHROME_WIDTH
                - icon_extra)
                .max(20.0);
            let list_text_w =
                (inner_width - AppSettings::ITEM_BUTTON_CHROME_WIDTH - icon_extra).max(40.0);
            let max_text_w = if list_mode { list_text_w } else { grid_text_w };

            // 拖拽时按实时预览顺序渲染；其余情况按数据原顺序。
            let display_items: Vec<&LauncherItem> = if let Some(preview) = self
                .drag_preview
                .as_ref()
                .filter(|p| p.sub_id == sub.id)
            {
                let mut ordered = Vec::with_capacity(sub.items.len());
                for id in &preview.order {
                    if let Some(item) = sub.items.iter().find(|i| &i.id == id) {
                        ordered.push(item);
                    }
                }
                for item in &sub.items {
                    if !preview.order.iter().any(|id| id == &item.id) {
                        ordered.push(item);
                    }
                }
                ordered
            } else {
                sub.items.iter().collect()
            };

            // 同一子分类内所有项目使用统一格子高度（对齐 C# UniformWrapPanel），
            // 这样即使有名字换行，每行的图标和文字也不会上下错位。
            let max_visual_lines = if text_size <= 0.0 {
                0
            } else {
                display_items
                    .iter()
                    .map(|it| estimate_text_lines(&it.name, max_text_w, text_size, max_lines))
                    .max()
                    .unwrap_or(1)
                    .max(1)
            };
            let text_block_h = max_visual_lines as f32 * line_height;
            let content_h = match settings.item_text_position {
                ItemTextPosition::Below => {
                    let gap = if icon_size > 0.0 && text_size > 0.0 { 4.0 } else { 0.0 };
                    icon_size as f32 + gap + text_block_h
                }
                ItemTextPosition::Left | ItemTextPosition::Right => {
                    (icon_size as f32).max(text_block_h)
                }
            };
            let button_h = (content_h + AppSettings::ITEM_BUTTON_CHROME_WIDTH as f32)
                .max(48.0) as f64;

            let sub_id = sub.id.clone();
            let mut container = div()
                .id(format!("items-{}", sub.id))
                .flex()
                .flex_col()
                .gap(px(v_spacing as f32))
                .w_full()
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                    {
                        cx.stop_propagation();
                        this.current_sub = Some(sub_id.clone());
                        this.menu = Some(MenuState {
                            pos: event.position,
                            kind: MenuKind::BlankPanel {
                                sub_id: sub_id.clone(),
                                add_open: false,
                            },
                        });
                        cx.notify();
                    }
                }))
                .on_drop(cx.listener({
                    let sub_id = sub.id.clone();
                    move |this, drag: &ItemDrag, _w, cx| {
                        this.handle_item_drop(drag, &sub_id, "", cx);
                    }
                }));
            if display_items.is_empty() {
                container = container.child(
                    div()
                        .p(px(16.))
                        .text_color(colors.muted_foreground)
                        .child(t("Main.Item.RefreshItems.Empty")),
                );
            } else if list_mode {
                for item in &display_items {
                    container = container.child(self.render_item_button(
                        item,
                        &sub.id,
                        settings,
                        true,
                        button_h,
                        max_text_w,
                        cx,
                    ));
                }
            } else {
                let cols = ((inner_width / cell_width).floor().max(1.0) as usize).max(1);
                let half_gap = (h_spacing / 2.0) as f32;
                for row_items in display_items.chunks(cols) {
                    let mut row = div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .w_full()
                        .gap(px(h_spacing as f32))
                        .pl(px(half_gap))
                        .pr(px(half_gap));
                    for item in row_items {
                        row = row.child(self.render_item_button(
                            *item,
                            &sub.id,
                            settings,
                            false,
                            button_h,
                            max_text_w,
                            cx,
                        ));
                    }
                    container = container.child(row);
                }
            }
            container.into_any_element()
        };

        let header = |sub: &LauncherSubCategory, cx: &Context<Self>| -> AnyElement {
            let icon_el = self.render_category_icon(&sub.icon, settings.sub_category_icon_size, cx);
            let text = (settings.sub_category_text_size > 0.0).then(|| {
                div()
                    .text_size(px(settings.sub_category_text_size as f32))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(sub.name.clone())
                    .into_any_element()
            });
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .child(icon_el)
                .when_some(text, |d, t| d.child(t))
                .into_any_element()
        };

        match settings.sub_category_style {
            SubCategoryStyle::Card => {
                // 卡片内部可用宽度 = 面板宽度 - 滚动区左右padding(8*2) - 卡片左右padding(12*2) - 卡片边框(1*2)。
                let card_inner_w = (panel_width - 16.0 - 24.0 - 2.0).max(40.0);
                let mut stack = div()
                    .id("card-panel")
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(8.))
                    .w_full();
                for sub in &category.sub_categories {
                    let sub_for_ctx = sub.id.clone();
                    let card = div()
                        .id(format!("card-{}", sub.id))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .p(px(12.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(ui::stroke_bg(cx))
                        .bg(paper_bg)
                        .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _w, cx| {
                            {
                                cx.stop_propagation();
                                this.current_sub = Some(sub_for_ctx.clone());
                                this.menu = Some(MenuState {
                                    pos: event.position,
                                    kind: MenuKind::BlankPanel {
                                        sub_id: sub_for_ctx.clone(),
                                        add_open: false,
                                    },
                                });
                                cx.notify();
                            }
                        }))
                        .on_drop(cx.listener({
                            let sub_id = sub.id.clone();
                            move |this, drag: &ItemDrag, _w, cx| {
                                this.handle_item_drop(drag, &sub_id, "", cx);
                            }
                        }))
                        .child(header(sub, cx))
                        .child(render_items(sub, card_inner_w, cx));
                    stack = stack.child(card);
                }
                div()
                    .id("card-scroll-host")
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .child(self.panel_scroll_view("card-scroll", stack, cx))
                    .into_any_element()
            }
            SubCategoryStyle::Tab => match settings.sub_category_tab_visual {
                SubCategoryTabVisualStyle::Classic => {
                    let active = active_id.clone();
                    let mut tabs = div()
                        .flex()
                        .flex_row()
                        .gap(px(4.))
                        .px(px(8.))
                        .pt(px(8.))
                        .border_b_1()
                        .border_color(ui::stroke_bg(cx));
                    for sub in &category.sub_categories {
                        let selected = sub.id == active;
                        let sub_for_click = sub.id.clone();
                        tabs = tabs.child(
                            div()
                                .id(format!("tab-{}", sub.id))
                                .px(px(12.))
                                .py(px(6.))
                                .rounded_t(px(6.))
                                .when(selected, move |d| d.bg(paper_bg))
                                .hover(move |s| s.bg(hover_bg))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                    this.current_sub = Some(sub_for_click.clone());
                                    this.reset_panel_scroll();
                                    this.menu = None;
                                    cx.notify();
                                }))
                                .child(header(sub, cx)),
                        );
                    }
                    let active_sub = category
                        .sub_categories
                        .iter()
                        .find(|s| s.id == active)
                        .cloned();
                    let content = match active_sub {
                        Some(sub) => render_items(&sub, (panel_width - 16.0).max(40.0), cx),
                        None => div().into_any_element(),
                    };
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .child(tabs)
                        .child(self.panel_scroll_view(
                            "panel-scroll",
                            div().p(px(8.)).w_full().child(content),
                            cx,
                        ))
                        .into_any_element()
                }
                SubCategoryTabVisualStyle::Highlight => {
                    let active = active_id.clone();
                    let mut tabs = div().flex().flex_row().gap(px(6.)).p(px(8.)).flex_wrap();
                    for sub in &category.sub_categories {
                        let selected = sub.id == active;
                        let sub_for_click = sub.id.clone();
                        tabs = tabs.child(
                            div()
                                .id(format!("hl-tab-{}", sub.id))
                                .flex()
                                .flex_col()
                                .items_center()
                                .px(px(12.))
                                .py(px(6.))
                                .rounded(px(6.))
                                .when(selected, move |d| d.bg(paper_bg).font_weight(FontWeight::SEMIBOLD))
                                .hover(move |s| s.bg(hover_bg))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                    this.current_sub = Some(sub_for_click.clone());
                                    this.reset_panel_scroll();
                                    this.menu = None;
                                    cx.notify();
                                }))
                                .child(header(sub, cx))
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(3.))
                                        .mt(px(3.))
                                        .rounded(px(1.5))
                                        .bg(if selected {
                                            colors.primary
                                        } else {
                                            colors.background.opacity(0.0)
                                        }),
                                ),
                        );
                    }
                    let active_sub = category
                        .sub_categories
                        .iter()
                        .find(|s| s.id == active)
                        .cloned();
                    let content = match active_sub {
                        Some(sub) => render_items(&sub, (panel_width - 16.0).max(40.0), cx),
                        None => div().into_any_element(),
                    };
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .child(tabs)
                        .child(self.panel_scroll_view(
                            "panel-scroll",
                            div().p(px(8.)).w_full().child(content),
                            cx,
                        ))
                        .into_any_element()
                }
            },
        }
    }

    fn render_aux_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let settings = self.host.settings_snapshot();
        let visible: Vec<&AuxiliaryFeature> = settings
            .auxiliary_visible
            .iter()
            .filter_map(|id| AUXILIARY_FEATURES.iter().find(|f| f.id == id.as_str()))
            .take(AUXILIARY_MAX_VISIBLE)
            .collect();
        let hidden: Vec<&AuxiliaryFeature> = AUXILIARY_FEATURES
            .iter()
            .filter(|f| !settings.auxiliary_visible.iter().any(|id| id == f.id))
            .collect();
        let mut bar = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .pt(px(8.))
            .pb(px(4.))
            .border_t_1()
            .border_color(colors.border);
        for feature in visible {
            let id = feature.id.to_string();
            let tooltip = t(feature.name_key);
            let icon = aux_icon_image(feature.id);
            bar = bar.child(
                div()
                    .id(format!("aux-{}", feature.id))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(52.))
                    .h(px(44.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(colors.list_hover))
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.open_aux(&id, cx);
                    }))
                    .child(img(icon).w(px(26.)).h(px(26.))),
            );
        }
        if !hidden.is_empty() {
            bar = bar.child(
                div()
                    .id("aux-more")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(34.))
                    .h(px(44.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(colors.list_hover))
                    // 不挂 tooltip：点击后菜单与按钮重叠，tooltip 会遮住菜单选项
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                        this.menu = Some(MenuState {
                            pos: event.position,
                            kind: MenuKind::MoreFeatures,
                        });
                        cx.notify();
                    }))
                    .child("⋯"),
            );
        }
        bar.into_any_element()
    }

    fn open_aux(&mut self, id: &str, cx: &mut Context<Self>) {
        match id {
            "todo" => crate::app::route_host_event(HostEvent::ShowAux(AuxWindow::Todo), cx),
            "note" => crate::app::route_host_event(HostEvent::ShowAux(AuxWindow::Note), cx),
            "clipboard" => {
                crate::app::route_host_event(HostEvent::ShowAux(AuxWindow::Clipboard), cx)
            }
            "tools" => crate::app::route_host_event(HostEvent::ShowAux(AuxWindow::Tools), cx),
            "wallpaper" => {
                crate::app::route_host_event(HostEvent::ShowAux(AuxWindow::Wallpaper), cx)
            }
            _ => {
                self.dialog = Some(MainDialog::Message {
                    title: t("Dialog.Info"),
                    message: t("Main.UnderDevelopment"),
                });
            }
        }
    }

    fn render_search_overlay(
        &self,
        query: String,
        results: Vec<(LauncherItem, String, String)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors;
        let hint = if query.is_empty() {
            t("Main.Search.Hint")
        } else if results.is_empty() {
            t("Main.Search.NoResults")
        } else {
            t("Main.Search.Hint")
        };
        let mut list = div()
            .id("search-results")
            .flex()
            .flex_col()
            .gap(px(2.))
            .max_h(px(360.))
            .overflow_y_scroll();
        for (idx, (item, cat_name, sub_name)) in results.iter().enumerate() {
            let selected = idx == self.search_selected;
            let item_for_click = item.clone();
            let icon = self.host.cached_item_icon(item);
            list = list.child(
                div()
                    .id(format!("search-{}", item.id))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .when(selected, |d| d.bg(colors.secondary))
                    .hover(|s| s.bg(colors.list_hover))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.search_open = false;
                        this.launch_item(&item_for_click, false, window, cx);
                    }))
                    .when_some(icon, |d, png| {
                        d.child(img(ui::png_image(&png)).w(px(32.)).h(px(32.)))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(item.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(colors.muted_foreground)
                                    .child(format!("{cat_name} › {sub_name}")),
                            ),
                    ),
            );
        }
        div()
            .id("search-overlay")
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .size_full()
            .bg(ui::hsla_u32(0x00000066))
            .flex()
            .justify_center()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                this.search_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .mt(px(56.))
                    .w(px(560.))
                    .p(px(12.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(Input::new(&self.search_input).w_full())
                    .child(list)
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(colors.muted_foreground)
                            .child(hint),
                    ),
            )
            .into_any_element()
    }

    fn render_menu(&self, menu: MenuState, data: &LauncherData, viewport: Size<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let menu_hover_bg = ui::hover_bg(cx);
        let mut items: Vec<(String, Box<dyn Fn(&mut MainWindow, &mut Context<MainWindow>)>)> =
            Vec::new();
        match &menu.kind {
            MenuKind::Category(idx) => {
                let idx = *idx;
                let cat_id = data.categories.get(idx).map(|c| c.id.clone());
                let cat_name = data
                    .categories
                    .get(idx)
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                items.push((
                    t("Main.Category.Edit"),
                    Box::new({
                        let cat_id = cat_id.clone();
                        move |this, cx| {
                            this.pending_action = Some(PendingAction::OpenCategoryEdit(cat_id.clone()));
                            cx.notify();
                        }
                    }),
                ));
                items.push((
                    t("Main.Category.MoveUp"),
                    Box::new(move |this, cx| {
                        let mut data = this.host.launcher_snapshot();
                        if idx > 0 && idx < data.categories.len() {
                            data.categories.swap(idx - 1, idx);
                            this.selected_category = idx - 1;
                            this.reset_panel_scroll();
                            this.save_data(data);
                        }
                        cx.notify();
                    }),
                ));
                items.push((
                    t("Main.Category.MoveDown"),
                    Box::new(move |this, cx| {
                        let mut data = this.host.launcher_snapshot();
                        if idx + 1 < data.categories.len() {
                            data.categories.swap(idx, idx + 1);
                            this.selected_category = idx + 1;
                            this.reset_panel_scroll();
                            this.save_data(data);
                        }
                        cx.notify();
                    }),
                ));
                items.push((
                    t("Main.Category.Delete"),
                    Box::new({
                        let cat_id = cat_id.clone();
                        let cat_name = cat_name.clone();
                        move |this, cx| {
                            let msg =
                                crate::i18n::tf("Main.Category.DeleteConfirmContent", &[&cat_name]);
                            this.dialog = Some(MainDialog::Confirm {
                                title: t("Main.Category.DeleteConfirmTitle"),
                                message: msg,
                                action: ConfirmAction::DeleteCategory(cat_id.clone().unwrap_or_default()),
                            });
                            cx.notify();
                        }
                    }),
                ));
                items.push((
                    t("Main.SubCategory.New"),
                    Box::new({
                        let cat_id = cat_id.clone();
                        move |this, cx| {
                            if let Some(cat_id) = cat_id.clone() {
                                this.pending_action = Some(PendingAction::OpenSubNew(cat_id));
                            }
                            cx.notify();
                        }
                    }),
                ));
                items.push((
                    t("Main.SubCategory.Manage"),
                    Box::new(move |this, cx| {
                        if let Some(cat_id) = cat_id.clone() {
                            this.dialog = Some(MainDialog::ManageSubs { cat_id });
                        }
                        cx.notify();
                    }),
                ));
            }
            MenuKind::CategoryBlank => {
                items.push((
                    t("Main.Category.New"),
                    Box::new(|this, cx| {
                        this.pending_action = Some(PendingAction::OpenCategoryNew);
                        cx.notify();
                    }),
                ));
            }
            MenuKind::Item {
                cat_id,
                sub_id,
                item_id,
            } => {
                let cat_id = cat_id.clone();
                let sub_id = sub_id.clone();
                let item_id = item_id.clone();
                let item = data
                    .categories
                    .iter()
                    .find(|c| c.id == cat_id)
                    .and_then(|c| c.sub_categories.iter().find(|s| s.id == sub_id))
                    .and_then(|s| s.items.iter().find(|i| i.id == item_id))
                    .cloned();
                if let Some(item) = item {
                    items.push((
                        t("Main.Item.RunAsAdmin"),
                        Box::new({
                            let item = item.clone();
                            move |this, cx| {
                                this.pending_action = Some(PendingAction::Launch(item.clone(), true));
                                cx.notify();
                            }
                        }),
                    ));
                    items.push((
                        t("Main.Item.OpenLocation"),
                        Box::new({
                            let item = item.clone();
                            move |_this, _cx| {
                                crate::services::launcher::open_containing_folder(&item);
                            }
                        }),
                    ));
                    items.push((
                        t("Main.Item.CreateShortcut"),
                        Box::new({
                            let item = item.clone();
                            move |this, cx| {
                                if !crate::services::launcher::create_desktop_shortcut(&item) {
                                    this.dialog = Some(MainDialog::Message {
                                        title: t("Dialog.Error"),
                                        message: crate::i18n::tf(
                                            "Main.Item.CreateShortcutFailed",
                                            &[&item.name],
                                        ),
                                    });
                                }
                                cx.notify();
                            }
                        }),
                    ));
                    items.push((
                        t("Main.Item.CopyPath"),
                        Box::new({
                            let item = item.clone();
                            move |_this, _cx| {
                                crate::services::launcher::copy_full_path(&item);
                            }
                        }),
                    ));
                    items.push((
                        t("Main.Item.RefreshIcon"),
                        Box::new({
                            let item = item.clone();
                            move |this, cx| {
                                if !this.host.refresh_item_icon_async(item.clone()) {
                                    this.dialog = Some(MainDialog::Message {
                                        title: t("Dialog.Error"),
                                        message: crate::i18n::tf(
                                            "Main.Item.RefreshIconFailed",
                                            &[&item.name],
                                        ),
                                    });
                                }
                                cx.notify();
                            }
                        }),
                    ));
                    items.push((
                        t("Main.Item.Edit"),
                        Box::new({
                            let cat_id = cat_id.clone();
                            let sub_id = sub_id.clone();
                            let item_id = item_id.clone();
                            move |this, cx| {
                                this.pending_action = Some(PendingAction::OpenItemEdit {
                                    cat_id: cat_id.clone(),
                                    sub_id: sub_id.clone(),
                                    item_id: item_id.clone(),
                                });
                                cx.notify();
                            }
                        }),
                    ));
                    items.push((
                        t("Main.Item.Delete"),
                        Box::new({
                            let cat_id = cat_id.clone();
                            let sub_id = sub_id.clone();
                            let item_id = item_id.clone();
                            move |this, cx| {
                                let mut data = this.host.launcher_snapshot();
                                for cat in &mut data.categories {
                                    if cat.id != cat_id {
                                        continue;
                                    }
                                    for sub in &mut cat.sub_categories {
                                        if sub.id == sub_id {
                                            sub.items.retain(|i| i.id != item_id);
                                            crate::services::icon_service::delete_item_icon_cache(
                                                &item_id,
                                            );
                                        }
                                    }
                                }
                                this.save_data(data);
                                cx.notify();
                            }
                        }),
                    ));
                }
            }
            MenuKind::BlankPanel { sub_id, add_open } => {
                let sub_id = sub_id.clone();
                // 与 C# 版一致：右键菜单先显示"添加项目"子菜单入口（点击/展开后出现七种类型）
                items.push((
                    format!("{}  ▸", t("Main.Item.Add")),
                    Box::new(|_this, _cx| {}),
                ));
                let sub = sub_id.clone();
                items.push((
                    t("Main.Item.RefreshItems"),
                    Box::new(move |this, cx| {
                        this.pending_action = Some(PendingAction::RefreshSub(sub.clone()));
                        cx.notify();
                    }),
                ));
                let _ = add_open;
            }
            MenuKind::MoreFeatures => {
                let settings = self.host.settings_snapshot();
                for feature in AUXILIARY_FEATURES.iter() {
                    if !settings.auxiliary_visible.iter().any(|id| id == feature.id) {
                        let id = feature.id.to_string();
                        let label = t(feature.name_key);
                        items.push((
                            label,
                            Box::new(move |this, cx| {
                                this.open_aux(&id, cx);
                            }),
                        ));
                    }
                }
            }
        }
        // 参照 Argus 弹层避让：优先在指针处展开，空间不足时向左/向上翻转，
        // 避免"更多功能"在底部被窗口裁掉或只能向下展开。
        let panel_w = 196.0f32;
        let menu_h = (items.len() as f32 * 30.0 + 12.0).max(36.0);
        let raw_x = f32::from(menu.pos.x);
        let raw_y = f32::from(menu.pos.y);
        let vw = f32::from(viewport.width);
        let vh = f32::from(viewport.height);
        let menu_x = if raw_x + panel_w > vw - 6.0 { (vw - panel_w - 6.0).max(6.0) } else { raw_x.max(6.0) };
        let menu_y = if raw_y + menu_h > vh - 6.0 { (raw_y - menu_h).max(6.0) } else { raw_y.max(6.0) };
        let mut panel = div()
            .absolute()
            .left(px(menu_x))
            .top(px(menu_y))
            .w(px(panel_w))
            .bg(ui::flyout_bg(cx))
            .border_1()
            .border_color(ui::stroke_strong_bg(cx))
            .rounded(px(6.))
            .p(px(4.))
            .flex()
            .flex_col()
            .gap(px(1.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let blank_sub = match &menu.kind {
            MenuKind::BlankPanel { sub_id, .. } => Some(sub_id.clone()),
            _ => None,
        };
        let blank_add_open = matches!(&menu.kind, MenuKind::BlankPanel { add_open: true, .. });
        for (idx, (label, action)) in items.into_iter().enumerate() {
            let open_add_submenu = blank_sub.is_some() && idx == 0;
            panel = panel.child(
                div()
                    .id(format!("menu-item-{}", idx))
                    .h(px(30.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(4.))
                    .text_size(px(13.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(menu_hover_bg))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        if open_add_submenu {
                            // 打开子菜单，保留当前菜单
                            if let Some(menu) = this.menu.as_mut()
                                && let MenuKind::BlankPanel { add_open, .. } = &mut menu.kind
                            {
                                *add_open = true;
                            }
                        } else {
                            this.menu = None;
                            action(this, cx);
                        }
                        cx.notify();
                    }))
                    .child(label),
            );
        }
        // "添加项目"子菜单面板
        if blank_add_open && let Some(sub_id) = blank_sub {
            let sub_w = 180.0f32;
            let sub_h = 7.0 * 30.0 + 12.0;
            let sub_left = if menu_x + panel_w + sub_w > vw - 6.0 { -sub_w + 4.0 } else { panel_w - 4.0 };
            let sub_top = if menu_y + sub_h > vh - 6.0 { (vh - 6.0 - sub_h - menu_y).min(0.0) } else { 0.0 };
            let mut add_panel = div()
                .id("menu-add-submenu")
                .absolute()
                .left(px(sub_left))
                .top(px(sub_top))
                .w(px(sub_w))
                .bg(ui::flyout_bg(cx))
                .border_1()
                .border_color(ui::stroke_strong_bg(cx))
                .rounded(px(6.))
                .p(px(4.))
                .flex()
                .flex_col()
                .gap(px(1.))
                .occlude();
            for (idx, (key, kind)) in [
                ("Main.Item.Add.Exe", "exe"),
                ("Main.Item.Add.Lnk", "lnk"),
                ("Main.Item.Add.Folder", "folder"),
                ("Main.Item.Add.File", "file"),
                ("Main.Item.Add.Url", "url"),
                ("Main.Item.Add.Uwp", "uwp"),
                ("Main.Item.Add.Protocol", "protocol"),
            ]
            .into_iter()
            .enumerate()
            {
                let sub = sub_id.clone();
                let kind = kind.to_string();
                add_panel = add_panel.child(
                    div()
                        .id(format!("menu-add-item-{}", idx))
                        .h(px(30.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(4.))
                        .text_size(px(13.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(menu_hover_bg))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            this.menu = None;
                            this.pending_action = Some(PendingAction::AddFromMenu {
                                sub_id: sub.clone(),
                                kind: kind.clone(),
                            });
                            cx.notify();
                        }))
                        .child(t(key)),
                );
            }
            panel = panel.child(add_panel);
        }
        div()
            .id("menu-backdrop")
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .size_full()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                this.menu = None;
                cx.notify();
            }))
            .child(panel)
            .into_any_element()
    }

    fn render_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let Some(dialog) = self.dialog.as_ref() else {
            return div().into_any_element();
        };
        let content = match dialog {
            MainDialog::CategoryEdit {
                category_id,
                name,
                icon,
                emoji_input,
            } => {
                let title = if category_id.is_some() {
                    t("Main.Category.Edit")
                } else {
                    t("Main.Category.New")
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(ui::section_title(title, cx))
                    .child(Input::new(name).w_full())
                    .child(self.render_icon_picker(icon, emoji_input, cx))
                    .into_any_element()
            }
            MainDialog::SubEdit {
                sub_id,
                name,
                icon,
                emoji_input,
                ..
            } => {
                let title = if sub_id.is_some() {
                    t("Main.SubCategory.Edit")
                } else {
                    t("Main.SubCategory.New")
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(ui::section_title(title, cx))
                    .child(Input::new(name).w_full())
                    .child(self.render_icon_picker(icon, emoji_input, cx))
                    .into_any_element()
            }
            MainDialog::ManageSubs { .. } => self.render_manage_subs(cx),
            MainDialog::ItemEdit {
                item_type,
                name,
                path,
                remark,
                arguments,
                run_as_admin,
                ..
            } => div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(ui::section_title(t("Main.Item.Edit"), cx))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.muted_foreground)
                        .child(format!(
                            "{}: {}",
                            t("Dialog.ItemTypeLabel"),
                            t(item_type.label_key())
                        )),
                )
                .child(ui::text_label(t("Dialog.ItemNameLabel"), 12.0, 0.8, cx))
                .child(Input::new(name).w_full())
                .child(ui::text_label(t("Dialog.ItemPathLabel"), 12.0, 0.8, cx))
                .child(Input::new(path).w_full())
                .child(ui::text_label(t("Dialog.ItemRemarkLabel"), 12.0, 0.8, cx))
                .child(Input::new(remark).w_full())
                .child(ui::text_label(t("Dialog.ItemArgumentsLabel"), 12.0, 0.8, cx))
                .child(Input::new(arguments).w_full())
                .child(
                    div()
                        .id("item-admin-toggle")
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                            if let Some(MainDialog::ItemEdit { run_as_admin, .. }) = &mut this.dialog {
                                *run_as_admin = !*run_as_admin;
                            }
                            cx.notify();
                        }))
                        .child(if *run_as_admin { "☑" } else { "☐" })
                        .child(t("Dialog.ItemRunAsAdmin")),
                )
                .into_any_element(),
            MainDialog::AddText {
                item_type,
                path,
                name,
                remark,
                ..
            } => {
                let path_val = path.read(cx).value().to_string();
                let valid = if *item_type == LauncherItemType::Url {
                    is_valid_url_input(&path_val)
                } else {
                    is_valid_protocol_input(&path_val)
                };
                let invalid = (!valid && !path_val.trim().is_empty())
                    || self.dialog_error.is_some();
                let title = if *item_type == LauncherItemType::Url {
                    t("Main.Item.Add.Url")
                } else {
                    t("Main.Item.Add.Protocol")
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(ui::section_title(title, cx))
                    .child(ui::text_label(
                        if *item_type == LauncherItemType::Url {
                            t("Dialog.ItemUrlLabel")
                        } else {
                            t("Dialog.ItemProtocolLabel")
                        },
                        12.0,
                        0.8,
                        cx,
                    ))
                    .child(Input::new(path).w_full())
                    .when(invalid, |d| {
                        let msg = self.dialog_error.clone().unwrap_or_else(|| {
                            if *item_type == LauncherItemType::Url {
                                t("Dialog.UrlInvalid")
                            } else {
                                t("Dialog.ProtocolInvalid")
                            }
                        });
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(ui::hsla_u32(0xff6b6bff))
                                .child(msg),
                        )
                    })
                    .child(ui::text_label(t("Dialog.ItemNameLabel"), 12.0, 0.8, cx))
                    .child(Input::new(name).w_full())
                    .child(ui::text_label(t("Dialog.ItemRemarkLabel"), 12.0, 0.8, cx))
                    .child(Input::new(remark).w_full())
                    .into_any_element()
            }
            MainDialog::UwpPicker {
                search,
                apps,
                selected,
                loading,
                ..
            } => {
                let query = search.read(cx).value().to_string().to_lowercase();
                let filtered: Vec<_> = apps
                    .iter()
                    .filter(|a| {
                        query.is_empty()
                            || a.name.to_lowercase().contains(&query)
                            || a.aumid.to_lowercase().contains(&query)
                    })
                    .cloned()
                    .collect();
                let mut list = div()
                    .id("uwp-list")
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .max_h(px(320.))
                    .overflow_y_scroll();
                if *loading {
                    list = list.child(div().p(px(12.)).text_color(colors.muted_foreground).child("…"));
                } else if filtered.is_empty() {
                    list = list.child(
                        div()
                            .p(px(12.))
                            .text_color(colors.muted_foreground)
                            .child(t("Main.UwpPicker.Empty")),
                    );
                }
                for app in filtered.iter().take(80) {
                    let is_sel = selected.as_deref() == Some(app.aumid.as_str());
                    let aumid = app.aumid.clone();
                    let icon = self.host.cached_uwp_app_icon(&app.aumid);
                    list = list.child(
                        div()
                            .id(format!("uwp-{}", app.aumid))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .px(px(6.))
                            .py(px(4.))
                            .rounded(px(6.))
                            .when(is_sel, |d| d.bg(colors.secondary))
                            .hover(|s| s.bg(colors.list_hover))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                if let Some(MainDialog::UwpPicker { selected, .. }) =
                                    &mut this.dialog
                                {
                                    *selected = Some(aumid.clone());
                                }
                                cx.notify();
                            }))
                            .when_some(icon, |d, png| {
                                d.child(img(ui::png_image(&png)).w(px(28.)).h(px(28.)))
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .child(div().text_size(px(13.)).child(app.name.clone()))
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(colors.muted_foreground)
                                            .child(app.aumid.clone()),
                                    ),
                            ),
                    );
                }
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(ui::section_title(t("Main.Item.Add.Uwp"), cx))
                    .child(Input::new(search).w_full())
                    .child(list)
                    .into_any_element()
            }
            MainDialog::Confirm { title, message, .. } => div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(ui::section_title(title.clone(), cx))
                .child(div().text_size(px(13.)).child(message.clone()))
                .into_any_element(),
            MainDialog::Message { title, message } => div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(ui::section_title(title.clone(), cx))
                .child(div().text_size(px(13.)).child(message.clone()))
                .into_any_element(),
        };

        // 底部按钮
        let (primary_label, show_cancel) = match dialog {
            MainDialog::ManageSubs { .. } | MainDialog::Message { .. } => (t("Dialog.Close"), false),
            MainDialog::Confirm { .. } => (t("Dialog.Delete"), true),
            _ => (t("Dialog.Save"), true),
        };
        // 与 C# 版一致：添加网址/协议需地址合法；UWP 选择器需选中应用，否则主按钮禁用
        let save_enabled = match dialog {
            MainDialog::AddText { item_type, path, .. } => {
                let v = path.read(cx).value().to_string();
                if *item_type == LauncherItemType::Url {
                    is_valid_url_input(&v)
                } else {
                    is_valid_protocol_input(&v)
                }
            }
            MainDialog::UwpPicker { selected, .. } => selected.is_some(),
            _ => true,
        };
        let mut footer = div().flex().flex_row().justify_end().gap(px(8.)).pt(px(4.));
        if show_cancel {
            footer = footer.child(
                ui::button("dialog-cancel", t("Dialog.Cancel"), ui::ButtonKind::Secondary, cx)
                    .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.cancel_dialog(cx))),
            );
        }
        footer = footer.child(
            ui::button("dialog-save", primary_label, if save_enabled { ui::ButtonKind::Primary } else { ui::ButtonKind::Secondary }, cx)
                .when(!save_enabled, |d| d.opacity(0.45))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    if save_enabled {
                        this.save_dialog(window, cx);
                    }
                })),
        );
        div().flex().flex_col().gap(px(6.)).child(content).child(footer).into_any_element()
    }

    fn render_icon_picker(
        &self,
        icon: &str,
        emoji_input: &Entity<InputState>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors;
        let mut col = div().flex().flex_col().gap(px(6.));
        col = col.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .id("icon-none")
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(if icon.is_empty() { colors.primary } else { colors.border })
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                            this.set_dialog_icon("");
                            cx.notify();
                        }))
                        .child(t("IconPicker.None")),
                )
                .child(
                    div()
                        .id("icon-upload")
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(colors.border)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                            if let Some(path) = platform::pick_open_file(Some("png")) {
                                if let Ok(bytes) = std::fs::read(&path) {
                                    if let Ok(name) = save_uploaded_icon(&bytes) {
                                        this.set_dialog_icon(&name);
                                    }
                                }
                            }
                            cx.notify();
                        }))
                        .child(t("IconPicker.Upload")),
                )
                .child(
                    div()
                        .px(px(8.))
                        .py(px(2.))
                        .text_size(px(12.))
                        .text_color(colors.muted_foreground)
                        .child(if icon.is_empty() {
                            t("IconPicker.None")
                        } else {
                            icon.to_string()
                        }),
                ),
        );
        col = col.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .child(div().flex_1().child(Input::new(emoji_input)))
                .child(
                    div()
                        .id("emoji-use")
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .bg(colors.secondary)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                            let value = match &this.dialog {
                                Some(MainDialog::CategoryEdit { emoji_input, .. })
                                | Some(MainDialog::SubEdit { emoji_input, .. }) => {
                                    emoji_input.read(cx).value().to_string()
                                }
                                _ => String::new(),
                            };
                            if !value.trim().is_empty() {
                                this.set_dialog_icon(value.trim());
                            }
                            cx.notify();
                        }))
                        .child(t("IconPicker.EmojiUse")),
                ),
        );
        let mut grid = div()
            .id("emoji-grid")
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(2.))
            .max_h(px(100.))
            .overflow_y_scroll();
        for emoji in EMOJI_LIST {
            let selected = icon == emoji;
            grid = grid.child(
                div()
                    .id(format!("emoji-{}", emoji))
                    .w(px(30.))
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .when(selected, |d| d.bg(colors.secondary))
                    .hover(|s| s.bg(colors.list_hover))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.set_dialog_icon(emoji);
                        cx.notify();
                    }))
                    .child(emoji.to_string()),
            );
        }
        col = col.child(grid);
        let system_icons = get_system_icons();
        if !system_icons.is_empty() {
            let mut row = div()
                .id("sys-icon-row")
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(4.))
                .max_h(px(70.))
                .overflow_y_scroll();
            for name in system_icons.iter().take(60) {
                let icon_name = name.clone();
                let selected = icon == name;
                let png = crate::services::icon_service::resolve_icon_png(name);
                row = row.child(
                    div()
                        .id(format!("sysicon-{}", name))
                        .w(px(34.))
                        .h(px(34.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(if selected { colors.primary } else { colors.border })
                        .cursor_pointer()
                        .when_some(png, |d, bytes| {
                            d.child(img(ui::png_image(&bytes)).w(px(24.)).h(px(24.)))
                        })
                        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            this.set_dialog_icon(&icon_name);
                            cx.notify();
                        })),
                );
            }
            col = col.child(row);
        }
        // 自定义分组（data/icon/group_xxx）：按分组展示其中的 PNG 图标（与 C# 版分组 Tab 等价的可见列表）
        for (group_name, dir) in get_group_folders() {
            let files = crate::services::icon_service::get_group_icon_files(&dir);
            if files.is_empty() {
                continue;
            }
            let mut row = div()
                .id(format!("group-icon-row-{}", group_name))
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.muted_foreground)
                        .child(group_name.clone()),
                )
                .child(
                    div()
                        .id(format!("group-icons-{}", group_name))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(4.))
                        .max_h(px(70.))
                        .overflow_y_scroll(),
                );
            let mut tiles = div().flex().flex_row().flex_wrap().gap(px(4.));
            for name in files {
                let icon_name = name.clone();
                let selected = icon == name;
                let png = std::fs::read(dir.join(&name)).ok();
                tiles = tiles.child(
                    div()
                        .id(format!("groupicon-{}-{}", group_name, name))
                        .w(px(34.))
                        .h(px(34.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(if selected { colors.primary } else { colors.border })
                        .cursor_pointer()
                        .when_some(png, |d, bytes| {
                            d.child(img(ui::png_image(&bytes)).w(px(24.)).h(px(24.)))
                        })
                        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            this.set_dialog_icon(&icon_name);
                            cx.notify();
                        })),
                );
            }
            row = row.child(tiles);
            col = col.child(row);
        }
        col.into_any_element()
    }

    fn set_dialog_icon(&mut self, value: &str) {
        match &mut self.dialog {
            Some(MainDialog::CategoryEdit { icon, .. }) => *icon = value.to_string(),
            Some(MainDialog::SubEdit { icon, .. }) => *icon = value.to_string(),
            _ => {}
        }
    }

    fn render_manage_subs(&self, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let data = self.host.launcher_snapshot();
        let cat_id = match &self.dialog {
            Some(MainDialog::ManageSubs { cat_id }) => cat_id.clone(),
            _ => return div().into_any_element(),
        };
        let Some(cat) = data.categories.iter().find(|c| c.id == cat_id) else {
            return div().into_any_element();
        };
        let mut col = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(ui::section_title(t("Main.SubCategory.Manage"), cx));
        for (idx, sub) in cat.sub_categories.iter().enumerate() {
            let sub_id = sub.id.clone();
            let mut row = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(6.))
                .bg(colors.group_box)
                .child(div().flex_1().text_size(px(13.)).child(sub.name.clone()));
            let actions = [
                ("↑", idx > 0, 0usize),
                ("↓", idx + 1 < cat.sub_categories.len(), 1),
                ("✎", true, 2),
                ("🗑", true, 3),
            ];
            for (label, enabled, action) in actions {
                let cat_id = cat_id.clone();
                let sub_id = sub_id.clone();
                row = row.child(
                    div()
                        .id(format!("manage-sub-btn-{}-{}", sub_id, action))
                        .w(px(26.))
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.))
                        .cursor_pointer()
                        .hover(|s| s.bg(colors.list_hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            if !enabled {
                                return;
                            }
                            if action == 2 {
                                this.pending_action =
                                    Some(PendingAction::OpenSubEdit(cat_id.clone(), sub_id.clone()));
                                cx.notify();
                                return;
                            }
                            let mut data = this.host.launcher_snapshot();
                            for c in &mut data.categories {
                                if c.id != cat_id {
                                    continue;
                                }
                                match action {
                                    0 if idx > 0 => c.sub_categories.swap(idx - 1, idx),
                                    1 if idx + 1 < c.sub_categories.len() => {
                                        c.sub_categories.swap(idx, idx + 1)
                                    }
                                    3 => c.sub_categories.retain(|s| s.id != sub_id),
                                    _ => {}
                                }
                                break;
                            }
                            this.save_data(data);
                            cx.notify();
                        }))
                        .child(label),
                );
            }
            col = col.child(row);
        }
        let cat_id_add = cat_id.clone();
        col = col.child(
            div()
                .id("manage-sub-add")
                .px(px(10.))
                .py(px(6.))
                .rounded(px(6.))
                .bg(colors.secondary)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    this.pending_action = Some(PendingAction::OpenSubNew(cat_id_add.clone()));
                    cx.notify();
                }))
                .child(t("Main.SubCategory.New")),
        );
        col.into_any_element()
    }
}

fn name_pinyin(name: &str) -> (String, String) {
    use pinyin::ToPinyin;
    let mut full = String::new();
    let mut initials = String::new();
    for c in name.chars() {
        let lower = c.to_lowercase().next().unwrap_or(c);
        if let Some(py) = lower.to_pinyin() {
            let plain = py.plain().to_lowercase();
            full.push_str(&plain);
            if let Some(first) = plain.chars().next() {
                initials.push(first);
            }
        } else if c.is_ascii_alphanumeric() {
            full.push(lower);
            initials.push(lower);
        }
    }
    (full, initials)
}

fn aux_icon_image(id: &str) -> Arc<Image> {
    let bytes: &[u8] = match id {
        "todo" => include_bytes!("../../assets/Icons/待办_64.png"),
        "note" => include_bytes!("../../assets/Icons/随记_64.png"),
        "clipboard" => include_bytes!("../../assets/Icons/剪贴板_64.png"),
        "tools" => include_bytes!("../../assets/Icons/常用工具_64.png"),
        "wallpaper" => include_bytes!("../../assets/Icons/必应每日壁纸_64.png"),
        _ => include_bytes!("../../assets/logo/logo_64.png"),
    };
    ui::png_image(bytes)
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 拖拽如果在空白/窗口外结束，GPUI 会清掉 active_drag；这里同步清理预览顺序。
        if self.drag_preview.is_some() && !cx.has_active_drag() {
            self.drag_preview = None;
        }
        self.flush_pending(window, cx);
        let colors = cx.theme().colors;
        let settings = self.host.settings_snapshot();
        let data = self.host.launcher_snapshot();
        let title = self.title();
        let viewport = window.viewport_size();
        let right_width = (f32::from(viewport.width) as f64 - self.left_pane_width - 24.0).max(100.0);
        let panel_bg = ui::window_bg(cx);
        let paper_bg = ui::paper_bg(cx);
        let hover_bg = ui::hover_bg(cx);

        // 标题栏：参照 Argus，内容区注册原生 Drag 命中区（系统处理拖动/双击最大化），
        // 设置与关闭按钮独立于拖动区。
        let main_title_hover = ui::hover_bg(cx);
        let main_close_hover = ui::hsla_u32(0xc42b1cff);
        let main_close_fg = ui::hsla_u32(0xffffffff);
        let title_bar = div()
            .id("main-titlebar")
            .flex()
            .flex_row()
            .items_center()
            .w_full()
            .h(px(48.))
            .flex_shrink_0()
            .child(
                div()
                    .id("main-title-drag")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .pl(px(12.))
                    .h_full()
                    .flex_1()
                    .min_w(px(0.))
                    .window_control_area(WindowControlArea::Drag)
                    .child(img(ui::logo_image(64)).w(px(20.)).h(px(20.)).flex_shrink_0())
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.foreground)
                            .child(title),
                    ),
            )
            .child(
                div()
                    .id("main-settings-btn")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(42.))
                    .h(px(32.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(main_title_hover))
                    .tooltip(|window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(t("Main.SettingsTooltip"))
                            .build(window, cx)
                    })
                    .on_click(cx.listener(|_this, _: &ClickEvent, _window, cx| {
                        crate::app::open_settings(Some(SettingsPage::General), cx);
                    }))
                    .child(div().text_size(px(15.)).child("⚙")),
            )
            .child(
                div()
                    .id("main-close-btn")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(46.))
                    .h(px(32.))
                    .flex_shrink_0()
                    .window_control_area(WindowControlArea::Close)
                    .hover(move |s| s.bg(main_close_hover).text_color(main_close_fg))
                    .child(div().text_size(px(14.)).child("✕")),
            );

        // 左侧分类列表：参照 Argus section rail，选中背景卡片 + 左侧蓝色 3×18 竖条
        // 随分类切换在 250ms Fluent move 曲线上滑动。
        let nav_item_gap = 2.0f32;
        let nav_row_h = ((settings.category_icon_size.max(settings.category_text_size * 1.35))
            .max(18.0) as f32
            + 12.0)
            .max(36.0);
        let nav_mark_y = gpui_kit::base::motion::transition(
            SharedString::from("main-cat-nav-mark"),
            self.selected_category as f32 * (nav_row_h + nav_item_gap),
            gpui_kit::base::motion::Transition::new(Duration::from_millis(250)),
            window,
            cx,
        );
        let nav_mark_bg = paper_bg;
        let nav_mark_border = ui::stroke_strong_bg(cx);
        let nav_accent = ui::accent_color(cx);
        let nav_text = colors.foreground;
        let nav_muted = ui::text_muted(cx);
        let nav_hover = hover_bg;
        let mut left_list = div()
            .id("category-list")
            .relative()
            .flex()
            .flex_col()
            .gap(px(nav_item_gap))
            .p(px(6.))
            .child(
                div()
                    .absolute()
                    .left(px(4.))
                    .right(px(4.))
                    .top(px(6.0 + nav_mark_y))
                    .h(px(nav_row_h))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(nav_mark_border)
                    .bg(nav_mark_bg)
                    .child(
                        div()
                            .absolute()
                            .left(px(0.))
                            .top(px(((nav_row_h - 18.0) / 2.0).max(0.0)))
                            .w(px(3.))
                            .h(px(18.))
                            .rounded(px(1.5))
                            .bg(nav_accent),
                    ),
            );
        for (idx, cat) in data.categories.iter().enumerate() {
            let selected = idx == self.selected_category;
            let cat_id = cat.id.clone();
            let cat_id_click = cat.id.clone();
            let icon_pos = settings.category_icon_position;
            let icon_size = settings.category_icon_size;
            let text_size = settings.category_text_size;
            let align = settings.category_alignment;
            let icon_el = self.render_category_icon(&cat.icon, icon_size, cx);
            let text_el = (text_size > 0.0).then(|| {
                div()
                    .text_size(px(text_size as f32))
                    .line_height(px(text_size as f32 * 1.35))
                    .child(cat.name.clone())
                    .into_any_element()
            });
            let row_text = if selected { nav_text } else { nav_muted };
            let mut row = div()
                .id(format!("cat-{}", cat.id))
                .relative()
                .h(px(nav_row_h))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .rounded(px(6.))
                .text_color(row_text)
                .cursor_pointer()
                .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                .when(!selected, move |d| {
                    d.hover(move |s| s.bg(nav_hover).text_color(nav_text))
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    let _ = &cat_id_click;
                    this.selected_category = idx;
                    this.current_sub = None;
                    this.ensure_selection();
                    this.reset_panel_scroll();
                    this.menu = None;
                    cx.notify();
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _w, cx| {
                    {
                        cx.stop_propagation();
                        this.selected_category = idx;
                        this.current_sub = None;
                        this.ensure_selection();
                        this.reset_panel_scroll();
                        this.menu = Some(MenuState {
                            pos: event.position,
                            kind: MenuKind::Category(idx),
                        });
                        cx.notify();
                    }
                }))
                .on_drag(
                    CategoryDrag {
                        cat_id: cat_id.clone(),
                    },
                    |_, _, _, cx| cx.new(|_| GhostView),
                )
                .on_drop(cx.listener({
                    let cat_id = cat_id.clone();
                    move |this, drag: &CategoryDrag, _w, cx| {
                        this.handle_category_drop(drag, &cat_id, cx);
                    }
                }));
            match icon_pos {
                CategoryIconPosition::Left => {
                    row = row.child(icon_el).when_some(text_el, |d, t| d.child(t));
                }
                CategoryIconPosition::Right => {
                    row = row.when_some(text_el, |d, t| d.child(t)).child(icon_el);
                }
            }
            let row = match align {
                ItemHorizontalAlignment::Left => row.justify_start(),
                ItemHorizontalAlignment::Center => row.justify_center(),
                ItemHorizontalAlignment::Right => row.justify_end(),
            };
            left_list = left_list.child(row);
        }
        let aux_bar = self.render_aux_bar(cx);
        let left_pane = div()
            .id("left-pane")
            .w(px(self.left_pane_width as f32))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Right, cx.listener(|this, event: &MouseDownEvent, _w, cx| {
                this.menu = Some(MenuState {
                    pos: event.position,
                    kind: MenuKind::CategoryBlank,
                });
                cx.notify();
            }))
            .child(
                div()
                    .id("cat-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .child(left_list),
            )
            .child(aux_bar);

        // 分隔条
        let splitter = div()
            .id("main-splitter")
            .w(px(8.))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .cursor_col_resize()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _w, cx| {
                if event.button == MouseButton::Left
                    && !this.host.settings_snapshot().lock_size
                {
                    this.splitter_dragging = true;
                    cx.notify();
                }
            }))
            .child(div().w(px(1.)).h_full().bg(colors.border));

        let panel = self.render_panel(&settings, &data, right_width, cx);
        // 面板任意空白处右键都弹出"添加项目/刷新项目"菜单（对齐 C# 版 PanelHost 右键行为）：
        // 项目/卡片自身的右键菜单会 stop_propagation，因此这里只会收到真正的空白区域右键。
        let fallback_sub = data
            .categories
            .get(self.selected_category)
            .and_then(|cat| {
                cat.sub_categories
                    .iter()
                    .find(|s| Some(&s.id) == self.current_sub.as_ref())
                    .or_else(|| cat.sub_categories.first())
                    .map(|s| s.id.clone())
            });

        let root_content = div()
            .flex()
            .flex_row()
            .flex_1()
            .min_h(px(0.))
            .px(px(8.))
            .pb(px(8.))
            .child(left_pane)
            .child(splitter)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _w, cx| {
                        if let Some(sub_id) = fallback_sub.clone() {
                            cx.stop_propagation();
                            this.current_sub = Some(sub_id.clone());
                            this.menu = Some(MenuState {
                                pos: event.position,
                                kind: MenuKind::BlankPanel {
                                    sub_id,
                                    add_open: false,
                                },
                            });
                            cx.notify();
                        }
                    }))
                    .child(panel),
            );

        let mut root = div()
            .id("main-root")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(panel_bg)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_key_down(event, window, cx);
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if this.splitter_dragging && event.dragging() {
                    let x = f32::from(event.position.x) as f64 + 8.0;
                    let max = (f32::from(window.viewport_size().width) as f64 - 300.0).max(120.0);
                    this.left_pane_width = x.clamp(120.0, max);
                    let width = this.left_pane_width;
                    this.host.update_settings_quiet(|s| s.left_pane_width = width);
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _event: &MouseUpEvent, _window, cx| {
                if this.splitter_dragging {
                    this.splitter_dragging = false;
                    let width = this.left_pane_width;
                    this.host.update_settings_quiet(|s| s.left_pane_width = width);
                    cx.notify();
                }
                if this.drag_preview.is_some() {
                    this.drag_preview = None;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _window, cx| {
                let paths: Vec<String> = paths
                    .paths()
                    .iter()
                    .map(|p| p.to_string_lossy().to_string())
                    .collect();
                let items = crate::services::launcher::resolve_dropped_paths(&paths);
                if !items.is_empty() {
                    if let Some(sub_id) = this.current_sub.clone() {
                        this.add_items_to_sub(&sub_id, items);
                    }
                }
                cx.notify();
            }))
            .children(ui::frame_layer(cx))
            .child(title_bar)
            .child(root_content);

        if self.search_open {
            let (query, results) = self.search_results(cx);
            root = root.child(self.render_search_overlay(query, results, cx));
        }
        if let Some(menu) = self.menu.clone() {
            root = root.child(self.render_menu(menu, &data, viewport, cx));
        }
        if self.dialog.is_some() {
            let panel_el = self.render_dialog(cx);
            root = root.child(
                div()
                    .id("dialog-modal")
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w(viewport.width)
                    .h(viewport.height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(ui::hsla_u32(0x00000080))
                    .occlude()
                    .child(
                        div()
                            .id("main-dialog-panel")
                            .max_h(viewport.height - px(40.))
                            .overflow_y_scroll()
                            .bg(colors.popover)
                            .border_1()
                            .border_color(colors.border)
                            .rounded(px(10.))
                            .p(px(16.))
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .w(px(match &self.dialog {
                                Some(MainDialog::CategoryEdit { .. }) | Some(MainDialog::SubEdit { .. }) => 460.,
                                Some(MainDialog::UwpPicker { .. }) => 480.,
                                _ => 420.,
                            }))
                            .child(panel_el),
                    ),
            );
        }
        root
    }
}

/// 估算文字在限定宽度内会显示的行数（用于同一子分类内统一格子高度，避免每行错位）。
/// 只用于布局预留高度，实际文本仍由 GPUI 的 line_clamp 精确裁切。
fn estimate_text_lines(text: &str, max_width: f64, font_size: f64, max_lines: usize) -> usize {
    let max_lines = max_lines.max(1);
    if text.is_empty() || font_size <= 0.0 || max_width <= 0.0 {
        return 1;
    }
    let mut lines = 1usize;
    let mut line_w = 0.0f64;
    for ch in text.chars() {
        if ch == '\n' || ch == '\r' {
            if ch == '\n' {
                lines += 1;
                line_w = 0.0;
            }
            if lines >= max_lines {
                break;
            }
            continue;
        }
        // 中文/全角按 1 个字号宽，西文约 0.56 个字号宽，空格约 0.32。
        let em = if ch.is_whitespace() {
            0.32
        } else if (ch as u32) > 0x2E7F {
            1.0
        } else {
            0.56
        };
        let w = font_size * em;
        if line_w > 0.0 && line_w + w > max_width {
            lines += 1;
            line_w = w;
        } else {
            line_w += w;
        }
        if lines >= max_lines {
            break;
        }
    }
    lines.clamp(1, max_lines)
}
