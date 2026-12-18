//! The few window-level pieces this setup needs that Titanium doesn't provide as a standalone widget:
//!
//! - a window whose height follows its content up to [`MAX_HEIGHT`] (keeping header and footer reachable on every display);
//! - the 48 px product icon (built-in PNGs for each BO3MT product, file path for dev bundles, or a framed badge);
//! - a fixed-width, non-resizable window with the system title bar (`titanium::window_options` is the main window's).
#![allow(clippy::disallowed_methods)] // allow: the raw GPUI these need; nothing else in the app uses it

use std::path::Path;
use std::sync::{Arc, OnceLock};

use gpui_kit::{
    AnyElement, App, Image, ImageFormat, IntoElement, ParentElement as _, Styled as _, WindowOptions, div, img, px,
    size,
};
use titanium::icon::Icon;
use titanium::lists::Glyph;
use titanium::theme::{Intent, Theme};

/// The setup window's width: wide enough for a typical SteamLibrary Black Ops III path without truncating it.
pub const WIDTH: f32 = 600.;

/// Lays `content` out at its natural height and resizes the window to fit whenever that changes.
pub fn fit_height(content: impl IntoElement) -> impl IntoElement {
    div()
        .w_full()
        .flex()
        .flex_col()
        .child(content)
        .on_children_prepainted(|bounds, window, _| {
            let Some(height) = bounds.first().map(|b| b.size.height) else { return };
            if (window.viewport_size().height - height).abs() > px(0.5) {
                window.on_next_frame(move |window, _| window.resize(size(px(WIDTH), height)));
            }
        })
}

fn cached_png(slot: &OnceLock<Arc<Image>>, bytes: &'static [u8]) -> Arc<Image> {
    slot.get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))).clone()
}

fn builtin_icon(name: &str) -> Option<Arc<Image>> {
    static APEX: OnceLock<Arc<Image>> = OnceLock::new();
    static BLACKBIRD: OnceLock<Arc<Image>> = OnceLock::new();
    static DRAGON: OnceLock<Arc<Image>> = OnceLock::new();
    static STOCKLIB: OnceLock<Arc<Image>> = OnceLock::new();
    static ULTRASOUND: OnceLock<Arc<Image>> = OnceLock::new();
    match name.to_ascii_lowercase().as_str() {
        "apex" => Some(cached_png(&APEX, include_bytes!("../../assets/apex.png"))),
        "blackbird" => Some(cached_png(&BLACKBIRD, include_bytes!("../../assets/blackbird.png"))),
        "dragon" => Some(cached_png(&DRAGON, include_bytes!("../../assets/dragon.png"))),
        "stocklib" => Some(cached_png(&STOCKLIB, include_bytes!("../../assets/stocklib.png"))),
        "ultrasound" => Some(cached_png(&ULTRASOUND, include_bytes!("../../assets/ultrasound.png"))),
        _ => None,
    }
}

/// The bundle's 48 px product icon: an on-disk PNG for dev bundles, else a built-in product PNG, else a framed glyph.
pub fn product_icon(path: Option<&Path>, name: Option<&str>, cx: &App) -> AnyElement {
    if let Some(p) = path.filter(|p| p.is_file()) {
        return img(p.to_path_buf()).size(px(48.)).flex_none().into_any_element();
    }
    if let Some(image) = name.and_then(builtin_icon) {
        return img(image).size(px(48.)).flex_none().into_any_element();
    }
    let glyph = match name.map(str::to_ascii_lowercase).as_deref() {
        Some("blak-shaders") => Icon::Layers,
        Some("mt-patches") => Icon::Build,
        _ => Icon::Download,
    };
    let p = &Theme::get(cx).palette;
    div()
        .size(px(48.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .bg(p.raised.hsla())
        .border_1()
        .border_color(p.border.hsla())
        .child(Glyph::new(glyph, Some(Intent::Accent), ""))
        .into_any_element()
}

/// Indents a caption under a [`titanium::controls::Radio`] to align flush with its label (14 px ring + 8 px gap).
pub fn radio_caption(content: impl IntoElement) -> impl IntoElement {
    div().pl(px(22.)).child(content)
}

/// The setup window: 600 px wide, centred, as tall as its content once drawn, not resizable.
pub fn window_options(title: String, cx: &App) -> WindowOptions {
    let start = size(px(WIDTH), px(400.));
    WindowOptions {
        titlebar: Some(gpui_kit::TitlebarOptions { title: Some(title.into()), ..Default::default() }),
        window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds::centered(None, start, cx))),
        is_resizable: false,
        ..Default::default()
    }
}
