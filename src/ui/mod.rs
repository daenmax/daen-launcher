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

use crate::models::BackdropKind;

// Arke 的 4 种背景材质：Mica / Mica Alt / Acrylic / Solid。
// 以下 frame/paper/card/overlay 的底色与透明度均按 Arke `crates/ui/src/theme.rs` 复刻：
//   frame  = 侧栏/标题栏：浅色 Mica 0.35、深色 0.5；Acrylic 再覆盖 20% 的剩余透出
//   paper  = 内容纸面：浅色 0.70、深色 0.45；Acrylic 再覆盖 42% 的剩余透出
//   card   = 浅色 80% 白 / 深色 4.5% 白
//   solid  = 完全不透明（浅色 #f3f3f3 / 深色 #101012 的 ground）
const GROUND_LIGHT: u32 = 0xf3f3f3;
const GROUND_DARK: u32 = 0x101012;
const SURFACE_LIGHT: u32 = 0xfbfbfb;
const SURFACE_DARK: u32 = 0x18191b;
const OVERLAY_LIGHT: u32 = 0xffffff;
const OVERLAY_DARK: u32 = 0x222326;
const MICA_PAPER_LIGHT: u32 = 0xffffff;
const MICA_PAPER_DARK: u32 = 0x1e1f22;
const PAPER_OVER_MICA_LIGHT: f32 = 0.70;
const PAPER_OVER_MICA_DARK: f32 = 0.45;
const FRAME_OVER_MICA_LIGHT: f32 = 0.35;
const FRAME_OVER_MICA_DARK: f32 = 0.50;
const ACRYLIC_FRAME_COVER: f32 = 0.20;
const ACRYLIC_PAPER_COVER: f32 = 0.42;

pub fn is_dark(cx: &App) -> bool {
    cx.theme().mode == ThemeMode::Dark
}

/// 当前设置的窗口材质（未初始化 Host 时与 C# 默认一致：亚克力）。
pub fn material(cx: &App) -> BackdropKind {
    crate::state::try_host()
        .map(|h| h.settings_snapshot().backdrop)
        .unwrap_or(BackdropKind::Acrylic)
}

pub fn is_translucent(cx: &App) -> bool {
    material(cx) != BackdropKind::Solid
}

fn over_material(cx: &App, mica_alpha: f32, cover: f32) -> f32 {
    if material(cx) == BackdropKind::Acrylic {
        mica_alpha + (1.0 - mica_alpha) * cover
    } else {
        mica_alpha
    }
}

fn rgba_alpha(rgb: u32, alpha: f32) -> Rgba {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    rgba((rgb << 8) | a)
}

/// 侧栏/标题栏的底色（含材质对应的透明度）。
pub fn frame_color(cx: &App) -> Rgba {
    let dark = is_dark(cx);
    let base = if dark { GROUND_DARK } else { GROUND_LIGHT };
    if !is_translucent(cx) {
        return rgba_alpha(base, 1.0);
    }
    let mica_alpha = if dark { FRAME_OVER_MICA_DARK } else { FRAME_OVER_MICA_LIGHT };
    rgba_alpha(base, over_material(cx, mica_alpha, ACRYLIC_FRAME_COVER))
}

/// 内容纸面（列表/编辑区域）的底色（含材质对应的透明度）。
pub fn paper_color(cx: &App) -> Rgba {
    let dark = is_dark(cx);
    if !is_translucent(cx) {
        let surface = if dark { SURFACE_DARK } else { SURFACE_LIGHT };
        return rgba_alpha(surface, 1.0);
    }
    let base = if dark { MICA_PAPER_DARK } else { MICA_PAPER_LIGHT };
    let mica_alpha = if dark { PAPER_OVER_MICA_DARK } else { PAPER_OVER_MICA_LIGHT };
    rgba_alpha(base, over_material(cx, mica_alpha, ACRYLIC_PAPER_COVER))
}

pub fn frame_bg(cx: &App) -> Hsla {
    Hsla::from(frame_color(cx))
}

pub fn paper_bg(cx: &App) -> Hsla {
    Hsla::from(paper_color(cx))
}

/// 窗口根背景：半透明材质下透明（由 frame_layer 的 grain 画布绘制底色），Solid 用不透明 ground。
pub fn window_bg(cx: &App) -> Hsla {
    if is_translucent(cx) {
        solid_rgba(0x00000000)
    } else if is_dark(cx) {
        solid_rgba((GROUND_DARK << 8) | 0xff)
    } else {
        solid_rgba((GROUND_LIGHT << 8) | 0xff)
    }
}

pub fn accent_color(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0x4cc2ffff) } else { solid_rgba(0x0067c0ff) }
}

pub fn on_accent(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0x00213bff) } else { solid_rgba(0xffffffff) }
}

/// Arke `theme::card()`：浅色 80% 白，深色 4.5% 白。
pub fn layer_bg(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xffffff0b) } else { solid_rgba(0xffffffcc) }
}

/// 选中/强调表面：使用 paper 层（与 Arke `here_fill()` 一致）。
pub fn layer_strong(cx: &App) -> Hsla {
    paper_bg(cx)
}

/// Arke `wash()`：ink 4.5% 的控件底色。
pub fn control_bg(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xcdd0d50b) } else { solid_rgba(0x1b1b1b0b) }
}

pub fn hover_bg(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xffffff0b) } else { solid_rgba(0x0000000b) }
}

pub fn hover_strong_bg(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xffffff14) } else { solid_rgba(0x00000014) }
}

pub fn press_bg(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xffffff08) } else { solid_rgba(0x00000012) }
}

/// Arke `line()`：ink 10%（浅色）/ 8%（深色）。
pub fn stroke_bg(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xcdd0d514) } else { solid_rgba(0x1b1b1b1a) }
}

/// Arke `line_strong()`：ink 22%（浅色）/ 16%（深色）。
pub fn stroke_strong_bg(cx: &App) -> Hsla {
    if is_dark(cx) { solid_rgba(0xcdd0d529) } else { solid_rgba(0x1b1b1b38) }
}

/// Arke `overlay()`：浅色纯白，深色 #222326（菜单/弹窗/下拉框不透明，浮在材质之上）。
pub fn flyout_bg(cx: &App) -> Hsla {
    if is_dark(cx) {
        solid_rgba((OVERLAY_DARK << 8) | 0xff)
    } else {
        solid_rgba((OVERLAY_LIGHT << 8) | 0xff)
    }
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

// ===== Arke 风格 frame 颗粒层（`workspace/grain.rs` 复刻）=====
//
// Mica/Acrylic 下 frame 是一层半透明纯色，露出模糊桌面的渐变色阶，平滑壁纸上会出现色带。
// 用 512×512 的白噪声瓦片覆盖整个窗口：四分之一像素亮一档、四分之一暗一档（约 1 个色阶），
// 平均颜色与 opacity 保持 frame 的值，打散色带。

const GRAIN_TILE: u32 = 512;

thread_local! {
    static GRAIN_TILE_CACHE: std::cell::RefCell<Option<(u32, Arc<RenderImage>)>> =
        const { std::cell::RefCell::new(None) };
}

/// 半透明材质下的窗口底层 frame + 颗粒；Solid 时返回 None（根背景已经是纯色）。
pub fn frame_layer(cx: &App) -> Option<AnyElement> {
    if !is_translucent(cx) {
        return None;
    }
    let color = frame_color(cx);
    Some(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _cx| paint_grain(bounds, color, window),
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element(),
    )
}

fn paint_grain(bounds: Bounds<Pixels>, color: Rgba, window: &mut Window) {
    let Some(tile) = grain_tile_for(color) else {
        window.paint_quad(fill(bounds, color));
        return;
    };
    let side = px(GRAIN_TILE as f32 / window.scale_factor());
    let mut y = bounds.top();
    while y < bounds.bottom() {
        let mut x = bounds.left();
        while x < bounds.right() {
            let at = Bounds::new(point(x, y), size(side, side));
            let drawn = window
                .paint_image(bounds, at, Corners::default(), Arc::clone(&tile), 0, false)
                .is_ok();
            if !drawn {
                window.paint_quad(fill(bounds, color));
                return;
            }
            x += side;
        }
        y += side;
    }
}

fn pack_rgba(color: Rgba) -> u32 {
    let c = |v: f32| (v.clamp(0., 1.) * 255.).round() as u32;
    (c(color.r) << 24) | (c(color.g) << 16) | (c(color.b) << 8) | c(color.a)
}

fn grain_tile_for(color: Rgba) -> Option<Arc<RenderImage>> {
    let key = pack_rgba(color);
    GRAIN_TILE_CACHE.with(|cache| {
        let mut slot = cache.borrow_mut();
        if let Some((made_for, tile)) = slot.as_ref()
            && *made_for == key
        {
            return Some(Arc::clone(tile));
        }
        let tile = Arc::new(make_grain_tile(color)?);
        *slot = Some((key, Arc::clone(&tile)));
        Some(tile)
    })
}

fn make_grain_tile(color: Rgba) -> Option<RenderImage> {
    let channel = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    let alpha = channel(color.a);
    let step = (1.0 / color.a.max(0.2)).round().clamp(1., 3.) as i16;
    let base = [channel(color.b), channel(color.g), channel(color.r)];
    let mut bytes = Vec::with_capacity((GRAIN_TILE * GRAIN_TILE * 4) as usize);
    for y in 0..GRAIN_TILE {
        for x in 0..GRAIN_TILE {
            let shift = match grain_noise(x, y) & 3 {
                0 => -step,
                3 => step,
                _ => 0,
            };
            for c in base {
                bytes.push((i16::from(c) + shift).clamp(0, 255) as u8);
            }
            bytes.push(alpha);
        }
    }
    let buffer = image::RgbaImage::from_raw(GRAIN_TILE, GRAIN_TILE, bytes)?;
    Some(RenderImage::new(vec![image::Frame::new(buffer)]))
}

fn grain_noise(x: u32, y: u32) -> u32 {
    let mut h = x.wrapping_mul(0x9e37_79b9) ^ y.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    h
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

/// 按设置应用主题与窗口材质（严格参照 Arke `workspace/look.rs` + `ui/theme.rs`）：
/// - Windows 11 22H2+：Mica=DWM 2、MicaAlt=DWM 4、Acrylic=DWM 3、Solid=DWM 1/Opaque。
/// - Windows 10（不支持 DWM SystemBackdrop）：Solid 保持不透明，其余回退 GPUI Blurred 亚克力。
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
    let material = settings.backdrop;
    let hwnd = crate::platform::hwnd_of(window);
    let system_backdrop = crate::platform::supports_system_backdrop();
    if system_backdrop {
        match material {
            BackdropKind::Solid => {
                window.set_background_appearance(WindowBackgroundAppearance::Opaque);
            }
            BackdropKind::Mica => {
                window.set_background_appearance(WindowBackgroundAppearance::MicaBackdrop);
            }
            BackdropKind::MicaAlt => {
                window.set_background_appearance(WindowBackgroundAppearance::MicaAltBackdrop);
            }
            BackdropKind::Acrylic => {
                // gpui 0.3 公开版没有 AcrylicBackdrop 枚举；先用 MicaBackdrop 让渲染器清屏
                // alpha=0，再由 DWM SystemBackdrop 设为 DWMSBT_TRANSIENTWINDOW(3)。
                window.set_background_appearance(WindowBackgroundAppearance::MicaBackdrop);
            }
        }
        if let Some(hwnd) = hwnd {
            crate::platform::apply_window_backdrop(hwnd, material, dark);
        }
    } else if material == BackdropKind::Solid {
        window.set_background_appearance(WindowBackgroundAppearance::Opaque);
        if let Some(hwnd) = hwnd {
            crate::platform::apply_window_backdrop(hwnd, material, dark);
        }
    } else {
        // Win10 无 DWM SystemBackdrop：参照 C# BackdropService 回退亚克力糊化
        window.set_background_appearance(WindowBackgroundAppearance::Blurred);
        if let Some(hwnd) = hwnd {
            crate::platform::apply_window_backdrop(hwnd, material, dark);
        }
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

/// 附属窗口（设置/待办/随手记/剪贴板/常用工具/壁纸）关闭时销毁窗口，
/// 释放该窗口的 D3D11 渲染器、交换链和 GPU 纹理；下次打开按需重建。
/// 数据都保存在 Host/磁盘中，窗口重建后会重新读取；主窗口仍使用「隐藏到托盘」。
pub fn install_destroy_on_close<T: 'static>(
    window: &mut Window,
    cx: &mut Context<T>,
    kind: crate::app::WindowKind,
) {
    window.on_window_should_close(cx, move |window, _cx| {
        if let Some(hwnd) = crate::platform::hwnd_of(window) {
            crate::app::unregister_hwnd(kind, hwnd);
        }
        if kind == crate::app::WindowKind::Settings {
            crate::app::clear_settings_entity();
        }
        true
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
