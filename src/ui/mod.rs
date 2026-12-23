//! 界面公共组件：主题、标题栏、按钮、卡片、弹窗遮罩等。

pub mod main_window;
pub mod settings_window;
pub mod todo_window;
pub mod note_window;
pub mod clipboard_window;
pub mod tools_window;
pub mod wallpaper_window;

use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, Theme, ThemeMode};
use gpui_kit::InteractiveElement as _;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::sync::{Arc, OnceLock};

pub const TITLE_BAR_HEIGHT: f32 = 48.0;

pub fn system_dark() -> bool {
    let subkey = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    crate::platform::reg_get_dword(crate::platform::registry_hkcu(), subkey, "AppsUseLightTheme")
        .map(|v| v == 0)
        .unwrap_or(false)
}

pub fn resolved_dark(mode: crate::models::ThemeMode) -> bool {
    use crate::models::ThemeMode as M;
    match mode {
        M::Light => false,
        M::Dark => true,
        M::System => system_dark(),
    }
}

fn solid_rgba(v: u32) -> Hsla {
    Hsla::from(rgba(v))
}

/// 参照 Argus fluent 半透明表面体系：窗口根背景透明，让 DWM 亚克力/云母透出来；
/// 卡片/控件使用低透明度白色或黑色叠加层，深浅色都保持清晰对比。
pub fn is_dark(cx: &App) -> bool {
    cx.theme().mode == ThemeMode::Dark
}

pub fn accent_color(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0x4cc2ffff) } else { solid_rgba(0x0067c0ff) }
}

pub fn on_accent(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0x00213bff) } else { solid_rgba(0xffffffff) }
}

pub fn window_bg(_cx: &App) -> Hsla {
    solid_rgba(0x00000000)
}

pub fn layer_bg(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xffffff0d) } else { solid_rgba(0xffffff8c) }
}

pub fn layer_strong(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xffffff1a) } else { solid_rgba(0xffffffc7) }
}

pub fn control_bg(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xffffff0f) } else { solid_rgba(0xffffffb8) }
}

pub fn hover_bg(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xffffff0c) } else { solid_rgba(0x0000000a) }
}

pub fn hover_strong_bg(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xffffff14) } else { solid_rgba(0x0000000f) }
}

pub fn press_bg(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xffffff08) } else { solid_rgba(0x00000012) }
}

pub fn stroke_bg(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xffffff12) } else { solid_rgba(0x00000013) }
}

pub fn stroke_strong_bg(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xffffff20) } else { solid_rgba(0x00000024) }
}

pub fn flyout_bg(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0x282930f2) } else { solid_rgba(0xfafafce8) }
}

pub fn text_muted(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xa9adbbff) } else { solid_rgba(0x5b5f6dff) }
}

pub fn text_faint(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0x6f7384ff) } else { solid_rgba(0x8e92a0ff) }
}

pub fn danger_color(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xff6a5cff) } else { solid_rgba(0xc42b1cff) }
}

pub fn on_danger(_cx: &App) -> Hsla {
    solid_rgba(0xffffffff)
}

pub fn logo_image(size: u32) -> Arc<Image> {
    static LOGO: OnceLock<Arc<Image>> = OnceLock::new();
    let _ = size;
    LOGO.get_or_init(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../../assets/logo/logo_64.png").to_vec(),
        ))
    })
    .clone()
}

pub fn logo_large_image() -> Arc<Image> {
    static LOGO: OnceLock<Arc<Image>> = OnceLock::new();
    LOGO.get_or_init(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../../assets/logo/logo_1024.png").to_vec(),
        ))
    })
    .clone()
}

thread_local! {
    static IMAGE_CACHE: std::cell::RefCell<std::collections::HashMap<String, Arc<Image>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

pub fn png_image(bytes: &[u8]) -> Arc<Image> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    let key = format!("{:x}", hasher.finish());
    IMAGE_CACHE.with(|cache| {
        if let Some(img) = cache.borrow().get(&key) {
            return img.clone();
        }
        let img = Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()));
        cache.borrow_mut().insert(key, img.clone());
        img
    })
}

/// 按设置应用主题与窗口材质（参考 Argus + WinUI BackdropService）：
/// 亚克力用 DWM DWMSBT_TRANSIENTWINDOW(3)，云母用 DWMSBT_MAINWINDOW(2)；
/// Windows 10 不支持 DWM SystemBackdrop 时回退 GPUI Blurred 兼容亚克力。
pub fn apply_theme_and_backdrop(window: &mut Window, cx: &mut App) {
    let settings = crate::state::try_host()
        .map(|h| h.settings_snapshot())
        .unwrap_or_default();
    let dark = resolved_dark(settings.theme);
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        Some(window),
        cx,
    );
    let acrylic = settings.backdrop == crate::models::BackdropKind::Acrylic;
    let hwnd = crate::platform::hwnd_of(window);
    let dwm_ok = hwnd
        .map(|hwnd| crate::platform::apply_window_backdrop(hwnd, acrylic, dark))
        .unwrap_or(false);
    if acrylic {
        // 参照 WinUI DesktopAcrylicController 的效果：关闭 DWM backdrop，
        // 使用 GPUI 的 Blurred → SetWindowCompositionAttribute(ACRYLICBLURBEHIND)，
        // 在透明根表面下产生真正的模糊亚克力（不是仅透明）。
        window.set_background_appearance(WindowBackgroundAppearance::Blurred);
    } else if dwm_ok {
        window.set_background_appearance(WindowBackgroundAppearance::MicaBackdrop);
    } else {
        // 旧版 Windows（< 22621）：Mica 不支持时按 C# 版回退亚克力
        window.set_background_appearance(WindowBackgroundAppearance::Blurred);
    }
    if let Some(hwnd) = hwnd {
        crate::platform::apply_app_icon(hwnd);
    }
}

/// 注册“关闭窗口 = 隐藏到后台”的拦截（退出应用时放行）。
/// 参照 Argus `ProductSurface`：gpui-component 的默认 RootPlugin 会把根表面
/// 刷成不透明主题背景，遮住 DWM 亚克力/云母。注册此插件把根表面清成透明，
/// 才能让 `WindowBackgroundAppearance` + DWM SystemBackdrop 透出来。
struct AppSurface;
impl Render for AppSurface {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
impl gpui_kit::base::RootPlugin for AppSurface {
    fn style(&self, surface: &mut Stateful<Div>, _window: &mut Window, _cx: &mut App) {
        use gpui_kit::Refineable as _;
        surface
            .style()
            .refine(&StyleRefinement::default().bg(transparent_black()));
    }
}

pub fn install_root_surface(cx: &mut App) {
    gpui_kit::base::Root::register_plugin(cx, |_, _| AppSurface);
}

pub fn install_hide_on_close<T: 'static>(window: &mut Window, cx: &mut Context<T>) {
    window.on_window_should_close(cx, |window, _cx| {
        let exiting = crate::state::try_host()
            .map(|h| h.is_exiting())
            .unwrap_or(true);
        if exiting {
            true
        } else {
            if let Some(hwnd) = crate::platform::hwnd_of(window) {
                crate::platform::hide_window(hwnd);
            }
            false
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TitleButtons {
    CloseOnly,
    Full,
}

/// 参照 Argus `caption::title_row`：标题内容区使用原生 `WindowControlArea::Drag`
/// （Windows 命中测试返回 HTCAPTION，系统直接处理拖动/双击最大化），
/// 最小化/最大化/关闭使用原生 Min/Max/Close 命中区域。
pub fn title_bar(
    title: &str,
    buttons: TitleButtons,
    cx: &mut App,
) -> impl IntoElement {
    let colors = cx.theme().colors;
    let hover = hover_bg(cx);
    let close_hover = Hsla::from(rgba(0xc42b1cff));
    let close_fg = on_danger(cx);
    let mut bar = div()
        .id("title-bar")
        .flex()
        .flex_row()
        .items_center()
        .w_full()
        .h(px(TITLE_BAR_HEIGHT))
        .flex_shrink_0()
        .child(
            div()
                .id("title-drag-area")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .pl(px(12.))
                .h_full()
                .flex_1()
                .min_w(px(0.))
                .window_control_area(WindowControlArea::Drag)
                .child(img(logo_image(64)).w(px(20.)).h(px(20.)).flex_shrink_0())
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.foreground)
                        .child(title.to_string()),
                ),
        );
    let caption = |id: &'static str, area: WindowControlArea, glyph: IconName| {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .w(px(46.))
            .h(px(32.))
            .flex_shrink_0()
            .window_control_area(area)
            .text_color(colors.foreground)
            .hover(move |s| s.bg(hover))
            .child(Icon::new(glyph).small())
    };
    match buttons {
        TitleButtons::Full => {
            bar = bar
                .child(caption("win-min", WindowControlArea::Min, IconName::WindowMinimize))
                .child(caption("win-max", WindowControlArea::Max, IconName::WindowMaximize))
                .child(
                    div()
                        .id("win-close")
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(46.))
                        .h(px(32.))
                        .flex_shrink_0()
                        .window_control_area(WindowControlArea::Close)
                        .text_color(colors.foreground)
                        .hover(move |s| s.bg(close_hover).text_color(close_fg))
                        .child(Icon::new(IconName::WindowClose).small()),
                );
        }
        TitleButtons::CloseOnly => {
            bar = bar.child(
                div()
                    .id("win-close")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(46.))
                    .h(px(32.))
                    .flex_shrink_0()
                    .window_control_area(WindowControlArea::Close)
                    .text_color(colors.foreground)
                    .hover(move |s| s.bg(close_hover).text_color(close_fg))
                    .child(Icon::new(IconName::WindowClose).small()),
            );
        }
    }
    bar
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Danger,
    Ghost,
}

pub fn button(id: impl Into<ElementId>, label: impl Into<String>, kind: ButtonKind, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors;
    let (bg, fg, hover) = match kind {
        ButtonKind::Primary => (colors.primary, colors.primary_foreground, colors.primary_hover),
        ButtonKind::Danger => (
            Hsla::from(rgba(0xe5484dff)),
            Hsla::from(rgba(0xffffffff)),
            Hsla::from(rgba(0xc93d42ff)),
        ),
        ButtonKind::Secondary => (
            colors.secondary,
            colors.secondary_foreground,
            colors.secondary_hover,
        ),
        ButtonKind::Ghost => (
            colors.background.opacity(0.0),
            colors.foreground,
            colors.list_hover,
        ),
    };
    let label = label.into();
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .px(px(12.))
        .py(px(6.))
        .rounded(px(6.))
        .border_1()
        .border_color(if kind == ButtonKind::Secondary { colors.border } else { bg.opacity(0.0) })
        .bg(bg)
        .text_color(fg)
        .text_size(px(13.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(label)
}

pub fn clickable_row(id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors;
    div()
        .id(id)
        .rounded(px(6.))
        .cursor_pointer()
        .hover(move |s| s.bg(colors.list_hover))
}

pub fn card(cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .bg(colors.group_box)
        .border_1()
        .border_color(colors.border)
        .rounded(px(8.))
        .p(px(12.))
}

pub fn text_label(text: impl Into<String>, size: f32, opacity: f32, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .text_size(px(size))
        .text_color(colors.foreground.opacity(opacity))
        .child(text.into())
}

pub fn section_title(text: impl Into<String>, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .w_full()
        .mb(px(4.))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.foreground)
        .child(text.into())
}

/// 模态遮罩容器（覆盖整个窗口）。
pub fn modal_overlay(
    window: &Window,
    panel_width: f32,
    panel: impl IntoElement,
    cx: &App,
) -> impl IntoElement {
    let colors = cx.theme().colors;
    let size = window.viewport_size();
    div()
        .id("modal-overlay")
        .absolute()
        .left(px(0.))
        .top(px(0.))
        .w(size.width)
        .h(size.height)
        .flex()
        .items_center()
        .justify_center()
        .bg(Hsla::from(rgba(0x00000080)))
        .child(
            div()
                .id("modal-panel")
                .w(px(panel_width.min(f32::from(size.width) - 32.0)))
                .max_h(px((f32::from(size.height) - 32.0).max(100.0)))
                .overflow_y_scroll()
                .bg(colors.popover)
                .border_1()
                .border_color(colors.border)
                .rounded(px(10.))
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(panel),
        )
}

/// 输入框内容读取辅助。
pub fn hsla_u32(v: u32) -> Hsla {
    Hsla::from(rgba(v))
}

pub fn input_value(state: &Entity<InputState>, cx: &App) -> String {
    state.read(cx).value().to_string()
}

pub fn textarea_value(state: &Entity<TextareaState>, cx: &App) -> String {
    state.read(cx).value().to_string()
}

/// 创建单行输入框实体。
pub fn new_input<T: 'static>(window: &mut Window, cx: &mut Context<T>, placeholder: &str, value: &str) -> Entity<InputState> {
    let placeholder = placeholder.to_string();
    let value = value.to_string();
    cx.new(|cx| {
        let mut state = InputState::new(window, cx).placeholder(placeholder);
        if !value.is_empty() {
            state.set_value(value.clone(), window, cx);
        }
        state
    })
}

/// 创建多行输入框实体。
pub fn new_textarea<T: 'static>(window: &mut Window, cx: &mut Context<T>, placeholder: &str, value: &str) -> Entity<TextareaState> {
    let placeholder = placeholder.to_string();
    let value = value.to_string();
    cx.new(|cx| {
        let mut state = TextareaState::new(window, cx).placeholder(placeholder);
        if !value.is_empty() {
            state.set_value(value.clone(), window, cx);
        }
        state
    })
}
