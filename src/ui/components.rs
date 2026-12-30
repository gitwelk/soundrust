use crate::artwork::{decode_embedded_image, placeholder_accent_for, placeholder_gradient_for};
use crate::theme::Theme;
use gpui::{
    AnyElement, App, BorderStyle, Bounds, ContentMask, Corners, Div, Edges, ElementId, FontWeight,
    Hsla, IntoElement, MouseButton, ObjectFit, ParentElement, Pixels, Point, RenderImage,
    SharedString, Stateful, Styled, Window, canvas, div, fill, img, linear_color_stop,
    linear_gradient, point, prelude::*, px, quad, size, svg, transparent_black,
};
use image::{Frame, ImageBuffer, Rgba};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

const APP_ICON_BYTES: &[u8] = include_bytes!("../../assets/icons/soundrust-icon-128.png");

fn app_icon_image() -> Option<Arc<RenderImage>> {
    static ICON: OnceLock<Option<Arc<RenderImage>>> = OnceLock::new();
    ICON.get_or_init(|| decode_embedded_image(APP_ICON_BYTES))
        .clone()
}

pub type SeekCallback = Rc<dyn Fn(f32, &mut Window, &mut App)>;

pub fn obsidian_slab() -> Div {
    div()
        .relative()
        .rounded(px(18.0))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(Theme::bg_slab_top(), 0.0),
            linear_color_stop(Theme::bg_slab_bot(), 1.0),
        ))
        .border_1()
        .border_color(Theme::hairline_strong())
        .shadow(Theme::shadow_slab())
        .overflow_hidden()
}

pub fn obsidian_prism() -> Div {
    div()
        .relative()
        .rounded(px(22.0))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(Theme::bg_prism_top(), 0.0),
            linear_color_stop(Theme::bg_prism_bot(), 1.0),
        ))
        .border_1()
        .border_color(Theme::hairline_prism())
        .shadow(Theme::shadow_prism())
        .overflow_hidden()
}

pub fn obsidian_well() -> Div {
    div()
        .bg(Theme::bg_well())
        .border_1()
        .border_color(Theme::hairline())
        .shadow(Theme::shadow_well())
}

pub fn specular_meniscus(rim_accent: Hsla, inset_x: f32) -> Div {
    let transparent = Theme::with_alpha(rim_accent, 0.0);
    let peak = Theme::with_alpha(rim_accent, 0.78);
    div()
        .w_full()
        .h(px(1.0))
        .px(px(inset_x))
        .flex()
        .flex_shrink_0()
        .child(
            div().flex_1().h_full().bg(linear_gradient(
                90.0,
                linear_color_stop(transparent, 0.0),
                linear_color_stop(peak, 1.0),
            )),
        )
        .child(
            div().flex_1().h_full().bg(linear_gradient(
                90.0,
                linear_color_stop(peak, 0.0),
                linear_color_stop(transparent, 1.0),
            )),
        )
}

pub fn hairline_h() -> Div {
    div().w_full().h(px(1.0)).flex_shrink_0().bg(Theme::hairline())
}

pub fn hairline_v() -> Div {
    div().w(px(1.0)).h_full().flex_shrink_0().bg(Theme::hairline())
}

pub fn brand_mark() -> Div {
    if let Some(icon) = app_icon_image() {
        div()
            .w(px(36.0))
            .h(px(36.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(img(icon).w(px(36.0)).h(px(36.0)))
    } else {
        div()
            .w(px(34.0))
            .h(px(34.0))
            .flex_shrink_0()
            .rounded(px(9.0))
            .bg(Theme::bg_slab_top())
            .border_1()
            .border_color(Theme::hairline_strong())
    }
}

pub fn cover_art(
    image: Option<Arc<RenderImage>>,
    seed: u64,
    size_px: f32,
    radius_px: f32,
) -> AnyElement {
    if let Some(rendered) = image {
        let inner_radius = (radius_px - 1.0).max(0.0);
        div()
            .w(px(size_px))
            .h(px(size_px))
            .flex_shrink_0()
            .rounded(px(radius_px))
            .overflow_hidden()
            .border_1()
            .border_color(Theme::with_alpha(Theme::text_primary(), 0.16))
            .shadow(Theme::shadow_artwork())
            .child(
                img(rendered)
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded(px(inner_radius)),
            )
            .into_any_element()
    } else {
        let (a, b) = placeholder_gradient_for(seed);
        let rim = placeholder_accent_for(seed);
        let ring_size = (size_px * 0.42).clamp(12.0, 72.0);
        let core_size = (ring_size * 0.56).max(6.0);
        div()
            .w(px(size_px))
            .h(px(size_px))
            .flex_shrink_0()
            .rounded(px(radius_px))
            .overflow_hidden()
            .relative()
            .bg(linear_gradient(
                145.0,
                linear_color_stop(a, 0.0),
                linear_color_stop(b, 1.0),
            ))
            .border_1()
            .border_color(Theme::with_alpha(Theme::text_primary(), 0.16))
            .shadow(Theme::shadow_artwork())
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(ring_size))
                    .h(px(ring_size))
                    .rounded_full()
                    .border_1()
                    .border_color(Theme::with_alpha(rim, 0.72))
                    .bg(Theme::with_alpha(rim, 0.08))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .w(px(core_size))
                            .h(px(core_size))
                            .rounded_full()
                            .bg(Theme::bg_void())
                            .border_1()
                            .border_color(Theme::with_alpha(Theme::text_primary(), 0.18)),
                    ),
            )
            .into_any_element()
    }
}

pub fn artist_avatar(
    image: Option<Arc<RenderImage>>,
    seed: u64,
    name: &str,
    size_px: f32,
) -> AnyElement {
    if let Some(rendered) = image {
        div()
            .w(px(size_px))
            .h(px(size_px))
            .flex_shrink_0()
            .rounded_full()
            .overflow_hidden()
            .border_1()
            .border_color(Theme::with_alpha(Theme::text_primary(), 0.22))
            .shadow(Theme::shadow_artwork())
            .child(
                img(rendered)
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded_full(),
            )
            .into_any_element()
    } else {
        let (a, b) = placeholder_gradient_for(seed);
        let rim = placeholder_accent_for(seed);
        let initial = name
            .chars()
            .find(|c| !c.is_whitespace())
            .map(|c| c.to_ascii_uppercase().to_string())
            .unwrap_or_else(|| "A".to_string());
        let font_sz = (size_px * 0.36).clamp(11.0, 40.0);
        div()
            .w(px(size_px))
            .h(px(size_px))
            .flex_shrink_0()
            .rounded_full()
            .overflow_hidden()
            .bg(linear_gradient(
                145.0,
                linear_color_stop(a, 0.0),
                linear_color_stop(b, 1.0),
            ))
            .border_1()
            .border_color(Theme::with_alpha(rim, 0.55))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(font_sz))
            .font_weight(FontWeight::BOLD)
            .text_color(Theme::text_primary())
            .child(initial)
            .into_any_element()
    }
}

pub fn verified_mark() -> Div {
    div()
        .w(px(14.0))
        .h(px(14.0))
        .flex_shrink_0()
        .rounded_full()
        .bg(Theme::sc_orange())
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(9.0))
        .font_weight(FontWeight::BOLD)
        .text_color(Theme::text_primary())
        .child("✓")
}

pub const ICON_PLAY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M8.5 5.5L18.5 12l-10 6.5z" fill="#000" stroke="#000" stroke-width="1.6" stroke-linejoin="round"/></svg>"##;
pub const ICON_PAUSE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#000"><rect x="6.5" y="5" width="4" height="14" rx="1.2"/><rect x="13.5" y="5" width="4" height="14" rx="1.2"/></svg>"##;
pub const ICON_PREV: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="5" y="5.5" width="2.2" height="13" rx="1.1" fill="#000"/><path d="M18 6.5L9.5 12l8.5 5.5z" fill="#000" stroke="#000" stroke-width="1.6" stroke-linejoin="round"/></svg>"##;
pub const ICON_NEXT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="16.8" y="5.5" width="2.2" height="13" rx="1.1" fill="#000"/><path d="M6 6.5L14.5 12L6 17.5z" fill="#000" stroke="#000" stroke-width="1.6" stroke-linejoin="round"/></svg>"##;
pub const ICON_SHUFFLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M16 4h4v4"/><path d="M4 20L20 4"/><path d="M20 16v4h-4"/><path d="M15 15l5 5"/><path d="M4 4l5 5"/></svg>"##;
pub const ICON_REPEAT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 3l3 3-3 3"/><path d="M4 11V9a3 3 0 0 1 3-3h13"/><path d="M7 21l-3-3 3-3"/><path d="M20 13v2a3 3 0 0 1-3 3H4"/></svg>"##;
pub const ICON_REPEAT_ONE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 3l3 3-3 3"/><path d="M4 11V9a3 3 0 0 1 3-3h13"/><path d="M7 21l-3-3 3-3"/><path d="M20 13v2a3 3 0 0 1-3 3H4"/><path d="M11 10.6L12.3 9.5v5" stroke-width="1.8"/></svg>"##;
pub const ICON_DISCOVER: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M15.9 8.1l-2.05 5.75-5.75 2.05 2.05-5.75z"/></svg>"##;
pub const ICON_PLAYLISTS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 5.8h12.2"/><path d="M3.5 12h7.6"/><path d="M3.5 18.2h7.6"/><path d="M20.5 16V5.8"/><circle cx="18" cy="16" r="2.5"/></svg>"##;
pub const ICON_LIKES: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M18.3 13.7c1.34-1.31 2.7-2.89 2.7-4.95a4.95 4.95 0 0 0-4.95-4.95c-1.58 0-2.7.45-4.05 1.8C10.65 4.25 9.53 3.8 7.95 3.8A4.95 4.95 0 0 0 3 8.75c0 2.06 1.36 3.64 2.7 4.95L12 20Z"/></svg>"##;
pub const ICON_FOLLOWING: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><circle cx="9.3" cy="7.5" r="3.6"/><path d="M15.6 20.1v-1.8a3.6 3.6 0 0 0-3.6-3.6H6.6a3.6 3.6 0 0 0-3.6 3.6v1.8"/><path d="M21 20.1v-1.8a3.6 3.6 0 0 0-2.7-3.48"/><path d="M15.6 4.02a3.6 3.6 0 0 1 0 6.97"/></svg>"##;
pub const ICON_HISTORY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M3.4 12a8.6 8.6 0 1 0 2.52-6.08L3.4 8.5"/><path d="M3.4 4.1v4.4h4.4"/><path d="M12 7.5v4.5l3 1.8"/></svg>"##;
pub const ICON_SEARCH: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><circle cx="10.8" cy="10.8" r="7.2"/><path d="M20.2 20.2l-4.1-4.1"/></svg>"##;
pub const ICON_SETTINGS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="2.7"/><path d="M18.66 14.7a1.49 1.49 0 0 0 .3 1.64l.05.05a1.8 1.8 0 0 1-2.55 2.55l-.05-.05a1.49 1.49 0 0 0-1.64-.3 1.49 1.49 0 0 0-.9 1.36v.15a1.8 1.8 0 0 1-3.6 0v-.08a1.49 1.49 0 0 0-.97-1.36 1.49 1.49 0 0 0-1.64.3l-.05.05a1.8 1.8 0 0 1-2.55-2.55l.05-.05a1.49 1.49 0 0 0 .3-1.64 1.49 1.49 0 0 0-1.36-.9h-.15a1.8 1.8 0 0 1 0-3.6h.08a1.49 1.49 0 0 0 1.36-.97 1.49 1.49 0 0 0-.3-1.64l-.05-.05a1.8 1.8 0 0 1 2.55-2.55l.05.05a1.49 1.49 0 0 0 1.64.3h.07a1.49 1.49 0 0 0 .9-1.36v-.15a1.8 1.8 0 0 1 3.6 0v.08a1.49 1.49 0 0 0 .9 1.36 1.49 1.49 0 0 0 1.64-.3l.05-.05a1.8 1.8 0 0 1 2.55 2.55l-.05.05a1.49 1.49 0 0 0-.3 1.64v.07a1.49 1.49 0 0 0 1.36.9h.15a1.8 1.8 0 0 1 0 3.6h-.08a1.49 1.49 0 0 0-1.36.9z"/></svg>"##;
pub const ICON_AUTH: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="14.5" r="4.2"/><path d="M11 11.5L19.5 3"/><path d="M16.5 6l2.5 2.5"/><path d="M13.8 8.7l2 2"/></svg>"##;
pub const ICON_EQUALIZER: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M5 4v6"/><path d="M5 14v6"/><circle cx="5" cy="12" r="2"/><path d="M12 4v10"/><path d="M12 18v2"/><circle cx="12" cy="16" r="2"/><path d="M19 4v3"/><path d="M19 11v9"/><circle cx="19" cy="9" r="2"/></svg>"##;
pub const ICON_APP: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="3"/><path d="M3 9h18"/><path d="M7.5 6.5h.01"/><path d="M10.5 6.5h.01"/></svg>"##;
pub const ICON_ARROW_LEFT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M19 12H5"/><path d="M11 6l-6 6 6 6"/></svg>"##;
pub const ICON_ARROW_RIGHT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="M13 6l6 6-6 6"/></svg>"##;
pub const ICON_EXTERNAL: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M7 17L17 7"/><path d="M9 7h8v8"/></svg>"##;
pub const ICON_EXPAND: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 3h6v6"/><path d="M9 21H3v-6"/><path d="M21 3l-7 7"/><path d="M3 21l7-7"/></svg>"##;
pub const ICON_CHEVRON_DOWN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M6 9l6 6 6-6"/></svg>"##;
pub const ICON_LYRICS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6.5h13"/><path d="M4 12h16"/><path d="M4 17.5h9"/></svg>"##;

const SPOTLIGHT_GLOW_TEX_SIZE: u32 = 256;
const SPOTLIGHT_GLOW_TEX_MARGIN: f32 = 6.0;
const SPOTLIGHT_BORDER_RADIUS: f32 = 180.0;
const SPOTLIGHT_BORDER_ALPHA: f32 = 0.82;
const SPOTLIGHT_BORDER_POWER: f32 = 2.2;
const SPOTLIGHT_SURFACE_RADIUS: f32 = 210.0;
const SPOTLIGHT_SURFACE_ALPHA: f32 = 0.11;
const SPOTLIGHT_SURFACE_POWER: f32 = 2.4;

fn build_radial_glow(
    size_px: u32,
    r: u8,
    g: u8,
    b: u8,
    peak_alpha: f32,
    power: f32,
) -> Arc<RenderImage> {
    let mut img = ImageBuffer::<Rgba<u8>, Vec<u8>>::new(size_px, size_px);
    let center = (size_px as f32 - 1.0) * 0.5;
    let radius = (center - SPOTLIGHT_GLOW_TEX_MARGIN).max(1.0);
    let inv_r = 1.0 / radius;
    for (x, y, pixel) in img.enumerate_pixels_mut() {
        let dx = (x as f32 - center) * inv_r;
        let dy = (y as f32 - center) * inv_r;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist >= 1.0 {
            *pixel = Rgba([0, 0, 0, 0]);
        } else {
            let alpha = ((1.0 - dist).powf(power) * peak_alpha * 255.0).round() as u8;
            // RenderImage expects BGRA byte order.
            *pixel = if alpha == 0 {
                Rgba([0, 0, 0, 0])
            } else {
                Rgba([b, g, r, alpha])
            };
        }
    }
    Arc::new(RenderImage::new(vec![Frame::new(img)]))
}

fn radial_glow_alpha_at(
    sample_pt: Point<Pixels>,
    center: Point<Pixels>,
    draw_radius: f32,
    peak_alpha: f32,
    power: f32,
) -> f32 {
    let tex_center = (SPOTLIGHT_GLOW_TEX_SIZE as f32 - 1.0) * 0.5;
    let effective_r = (draw_radius * ((tex_center - SPOTLIGHT_GLOW_TEX_MARGIN) / tex_center)).max(1.0);
    let dx = f32::from(sample_pt.x) - f32::from(center.x);
    let dy = f32::from(sample_pt.y) - f32::from(center.y);
    let dist = (dx * dx + dy * dy).sqrt() / effective_r;
    if dist >= 1.0 {
        0.0
    } else {
        (1.0 - dist).powf(power) * peak_alpha
    }
}

fn spotlight_border_glow() -> Arc<RenderImage> {
    static GLOW: OnceLock<Arc<RenderImage>> = OnceLock::new();
    GLOW.get_or_init(|| {
        build_radial_glow(
            SPOTLIGHT_GLOW_TEX_SIZE,
            255,
            108,
            38,
            SPOTLIGHT_BORDER_ALPHA,
            SPOTLIGHT_BORDER_POWER,
        )
    })
    .clone()
}

fn spotlight_surface_glow() -> Arc<RenderImage> {
    static GLOW: OnceLock<Arc<RenderImage>> = OnceLock::new();
    GLOW.get_or_init(|| {
        build_radial_glow(
            SPOTLIGHT_GLOW_TEX_SIZE,
            255,
            138,
            76,
            SPOTLIGHT_SURFACE_ALPHA,
            SPOTLIGHT_SURFACE_POWER,
        )
    })
    .clone()
}

pub fn spotlight_card(
    id: impl Into<SharedString>,
    pointer_pos: Option<Point<Pixels>>,
    radius_px: f32,
    content: impl IntoElement,
) -> Stateful<Div> {
    let id = id.into();
    let group_name = id.clone();
    let inner_radius = (radius_px - 1.0).max(0.0);
    let border_glow = spotlight_border_glow();
    let surface_glow = spotlight_surface_glow();

    div()
        .id(id)
        .group(group_name)
        .relative()
        .p(px(1.0))
        .rounded(px(radius_px))
        .bg(Theme::hairline_strong())
        .overflow_hidden()
        .cursor_pointer()
        .child(
            div().absolute().inset_0().child(
                canvas(
                    |bounds, _, _| bounds,
                    move |bounds: Bounds<Pixels>, _, window, _| {
                        if let Some(pos) = pointer_pos {
                            let x = f32::from(bounds.origin.x);
                            let y = f32::from(bounds.origin.y);
                            let w = f32::from(bounds.size.width);
                            let h = f32::from(bounds.size.height);
                            let r_corner = radius_px.min(w * 0.5).min(h * 0.5).max(0.0);
                            let strip_t = 2.0_f32.min(w * 0.5).min(h * 0.5).max(1.0);
                            let draw_r = px(SPOTLIGHT_BORDER_RADIUS);
                            let img_bounds =
                                Bounds::centered_at(pos, size(draw_r * 2.0, draw_r * 2.0));
                            let safe_bounds = Bounds::new(
                                point(img_bounds.origin.x + px(3.0), img_bounds.origin.y + px(3.0)),
                                size(
                                    img_bounds.size.width - px(6.0),
                                    img_bounds.size.height - px(6.0),
                                ),
                            );

                            let edge_w = (w - 2.0 * r_corner).max(0.0);
                            let edge_h = (h - 2.0 * r_corner).max(0.0);
                            let strips = [
                                Bounds::new(
                                    point(px(x + r_corner), px(y)),
                                    size(px(edge_w), px(strip_t)),
                                ),
                                Bounds::new(
                                    point(px(x + r_corner), px(y + h - strip_t)),
                                    size(px(edge_w), px(strip_t)),
                                ),
                                Bounds::new(
                                    point(px(x), px(y + r_corner)),
                                    size(px(strip_t), px(edge_h)),
                                ),
                                Bounds::new(
                                    point(px(x + w - strip_t), px(y + r_corner)),
                                    size(px(strip_t), px(edge_h)),
                                ),
                            ];
                            for strip in strips {
                                let clip = strip.intersect(&safe_bounds);
                                if clip.size.width > px(0.0) && clip.size.height > px(0.0) {
                                    let _ = window.paint_image(
                                        clip,
                                        img_bounds,
                                        Corners::all(px(0.0)),
                                        border_glow.clone(),
                                        0,
                                        false,
                                    );
                                }
                            }

                            if r_corner > 0.0 {
                                let arc_offset = r_corner * (1.0 - std::f32::consts::FRAC_1_SQRT_2);
                                let corners = [
                                    (
                                        Bounds::new(point(px(x), px(y)), size(px(r_corner), px(r_corner))),
                                        point(px(x + arc_offset), px(y + arc_offset)),
                                    ),
                                    (
                                        Bounds::new(
                                            point(px(x + w - r_corner), px(y)),
                                            size(px(r_corner), px(r_corner)),
                                        ),
                                        point(px(x + w - arc_offset), px(y + arc_offset)),
                                    ),
                                    (
                                        Bounds::new(
                                            point(px(x + w - r_corner), px(y + h - r_corner)),
                                            size(px(r_corner), px(r_corner)),
                                        ),
                                        point(px(x + w - arc_offset), px(y + h - arc_offset)),
                                    ),
                                    (
                                        Bounds::new(
                                            point(px(x), px(y + h - r_corner)),
                                            size(px(r_corner), px(r_corner)),
                                        ),
                                        point(px(x + arc_offset), px(y + h - arc_offset)),
                                    ),
                                ];
                                let corner_radii = Corners::all(px(r_corner));
                                for (corner_mask, sample_pt) in corners {
                                    let alpha = radial_glow_alpha_at(
                                        sample_pt,
                                        pos,
                                        SPOTLIGHT_BORDER_RADIUS,
                                        SPOTLIGHT_BORDER_ALPHA,
                                        SPOTLIGHT_BORDER_POWER,
                                    );
                                    if alpha > 0.002 {
                                        let glow_color = gpui::Rgba {
                                            r: 1.0,
                                            g: 108.0 / 255.0,
                                            b: 38.0 / 255.0,
                                            a: alpha,
                                        };
                                        window.with_content_mask(
                                            Some(ContentMask {
                                                bounds: corner_mask,
                                            }),
                                            |window| {
                                                window.paint_quad(quad(
                                                    bounds,
                                                    corner_radii,
                                                    transparent_black(),
                                                    Edges::all(px(strip_t)),
                                                    glow_color,
                                                    BorderStyle::Solid,
                                                ));
                                            },
                                        );
                                    }
                                }
                            }
                        }
                    },
                )
                .size_full(),
            ),
        )
        .child(
            div()
                .relative()
                .w_full()
                .h_full()
                .rounded(px(inner_radius))
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(Theme::bg_slab_top(), 0.0),
                    linear_color_stop(Theme::bg_slab_bot(), 1.0),
                ))
                .overflow_hidden()
                .child(
                    div().absolute().inset_0().child(
                        canvas(
                            |bounds, _, _| bounds,
                            move |bounds: Bounds<Pixels>, _, window, _| {
                                if let Some(pos) = pointer_pos
                                    && bounds.contains(&pos)
                                {
                                    let r = px(SPOTLIGHT_SURFACE_RADIUS);
                                    let img_bounds =
                                        Bounds::centered_at(pos, size(r * 2.0, r * 2.0));
                                    let safe_bounds = Bounds::new(
                                        point(
                                            img_bounds.origin.x + px(3.0),
                                            img_bounds.origin.y + px(3.0),
                                        ),
                                        size(
                                            img_bounds.size.width - px(6.0),
                                            img_bounds.size.height - px(6.0),
                                        ),
                                    );
                                    let visible = bounds.intersect(&safe_bounds);
                                    let eps = px(0.5);
                                    let at_left = visible.origin.x <= bounds.origin.x + eps;
                                    let at_top = visible.origin.y <= bounds.origin.y + eps;
                                    let at_right = visible.origin.x + visible.size.width
                                        >= bounds.origin.x + bounds.size.width - eps;
                                    let at_bottom = visible.origin.y + visible.size.height
                                        >= bounds.origin.y + bounds.size.height - eps;
                                    let corner_r = px(inner_radius);
                                    let corner_radii = Corners {
                                        top_left: if at_left && at_top { corner_r } else { px(0.0) },
                                        top_right: if at_right && at_top { corner_r } else { px(0.0) },
                                        bottom_right: if at_right && at_bottom {
                                            corner_r
                                        } else {
                                            px(0.0)
                                        },
                                        bottom_left: if at_left && at_bottom {
                                            corner_r
                                        } else {
                                            px(0.0)
                                        },
                                    };
                                    let _ = window.paint_image(
                                        visible,
                                        img_bounds,
                                        corner_radii,
                                        surface_glow.clone(),
                                        0,
                                        false,
                                    );
                                }
                            },
                        )
                        .size_full(),
                    ),
                )
                .child(div().relative().w_full().h_full().child(content)),
        )
}

pub fn play_orb(id: impl Into<ElementId>, is_playing: bool, size_px: f32) -> Stateful<Div> {
    let icon = if is_playing { ICON_PAUSE } else { ICON_PLAY };
    let icon_size = (size_px * 0.5).clamp(15.0, 24.0);
    div()
        .id(id)
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(linear_gradient(
            155.0,
            linear_color_stop(Theme::sc_orange_bright(), 0.0),
            linear_color_stop(Theme::sc_orange_deep(), 1.0),
        ))
        .border_1()
        .border_color(Theme::with_alpha(Theme::text_primary(), 0.32))
        .shadow(Theme::shadow_orange_orb())
        .cursor_pointer()
        .hover(|s| s.opacity(0.92))
        .child(
            svg()
                .data(icon)
                .w(px(icon_size))
                .h(px(icon_size))
                .text_color(Theme::text_primary()),
        )
}

pub fn obsidian_svg_btn(
    id: impl Into<SharedString>,
    icon: &'static [u8],
    icon_size: f32,
    active: bool,
) -> Stateful<Div> {
    let id = id.into();
    let group_name = id.clone();
    let bg = if active {
        Theme::active_tint_bg()
    } else {
        Theme::with_alpha(Theme::text_primary(), 0.0)
    };
    let border = if active {
        Theme::active_tint_border()
    } else {
        Theme::with_alpha(Theme::text_primary(), 0.0)
    };
    let text = if active {
        Theme::sc_orange()
    } else {
        Theme::text_secondary()
    };
    let hover_text = if active {
        Theme::sc_orange_bright()
    } else {
        Theme::text_primary()
    };

    div()
        .id(id)
        .group(group_name.clone())
        .w(px(32.0))
        .h(px(32.0))
        .flex_shrink_0()
        .rounded(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .border_1()
        .border_color(border)
        .cursor_pointer()
        .hover(|s| {
            s.bg(Theme::bg_hover())
                .border_color(Theme::hairline_strong())
        })
        .child(
            svg()
                .data(icon)
                .w(px(icon_size))
                .h(px(icon_size))
                .text_color(text)
                .group_hover(group_name, move |s| s.text_color(hover_text)),
        )
}

pub fn obsidian_icon_btn(
    id: impl Into<ElementId>,
    label: &'static str,
    active: bool,
) -> Stateful<Div> {
    let bg = if active {
        Theme::active_tint_bg()
    } else {
        Theme::with_alpha(Theme::text_primary(), 0.0)
    };
    let border = if active {
        Theme::active_tint_border()
    } else {
        Theme::with_alpha(Theme::text_primary(), 0.0)
    };
    let text = if active {
        Theme::sc_orange()
    } else {
        Theme::text_secondary()
    };

    div()
        .id(id)
        .w(px(32.0))
        .h(px(32.0))
        .flex_shrink_0()
        .rounded(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(px(14.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(text)
        .cursor_pointer()
        .hover(|s| {
            s.bg(Theme::bg_hover())
                .border_color(Theme::hairline_strong())
                .text_color(if active {
                    Theme::sc_orange_bright()
                } else {
                    Theme::text_primary()
                })
        })
        .child(label)
}

pub fn primary_cta_btn(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(38.0))
        .px(px(18.0))
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(linear_gradient(
            180.0,
            linear_color_stop(Theme::sc_orange_bright(), 0.0),
            linear_color_stop(Theme::sc_orange_deep(), 1.0),
        ))
        .border_1()
        .border_color(Theme::with_alpha(Theme::text_primary(), 0.28))
        .shadow(Theme::shadow_orange_orb())
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(Theme::text_primary())
        .cursor_pointer()
        .hover(|s| s.opacity(0.92))
        .child(label.into())
}

pub fn obsidian_btn(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(36.0))
        .px(px(15.0))
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(linear_gradient(
            180.0,
            linear_color_stop(Theme::bg_prism_top(), 0.0),
            linear_color_stop(Theme::bg_slab_bot(), 1.0),
        ))
        .border_1()
        .border_color(Theme::hairline_strong())
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(Theme::text_primary())
        .cursor_pointer()
        .hover(|s| {
            s.bg(Theme::bg_hover())
                .border_color(Theme::hairline_prism())
        })
        .child(label.into())
}

pub fn toggle_action_btn(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    let base = div()
        .id(id)
        .h(px(34.0))
        .px(px(14.0))
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer();

    if active {
        base.bg(Theme::active_tint_bg())
            .border_color(Theme::sc_orange())
            .text_color(Theme::sc_orange_bright())
            .hover(|s| s.opacity(0.9))
    } else {
        base.bg(linear_gradient(
            180.0,
            linear_color_stop(Theme::bg_prism_top(), 0.0),
            linear_color_stop(Theme::bg_slab_bot(), 1.0),
        ))
        .border_color(Theme::hairline_strong())
        .text_color(Theme::text_primary())
        .hover(|s| s.bg(Theme::bg_hover()).border_color(Theme::hairline_prism()))
    }
    .child(label.into())
}

pub fn filter_pill(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(30.0))
        .px(px(12.0))
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .cursor_pointer()
        .text_size(px(12.5))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .when(active, |el| {
            el.bg(Theme::active_tint_bg())
                .border_color(Theme::sc_orange())
                .text_color(Theme::sc_orange_bright())
        })
        .when(!active, |el| {
            el.bg(Theme::bg_well())
                .border_color(Theme::hairline())
                .text_color(Theme::text_secondary())
                .hover(|s| {
                    s.border_color(Theme::hairline_strong())
                        .text_color(Theme::text_primary())
                })
        })
        .child(label.into())
}

pub fn danger_btn(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(34.0))
        .px(px(14.0))
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(Theme::with_alpha(Theme::danger(), 0.14))
        .border_1()
        .border_color(Theme::with_alpha(Theme::danger(), 0.55))
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(Theme::danger())
        .cursor_pointer()
        .hover(|s| s.bg(Theme::with_alpha(Theme::danger(), 0.24)))
        .child(label.into())
}

pub fn obsidian_switch(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    let track_bg = if on {
        Theme::sc_orange()
    } else {
        Theme::bg_well()
    };
    let track_border = if on {
        Theme::with_alpha(Theme::text_primary(), 0.25)
    } else {
        Theme::hairline_strong()
    };
    let thumb_color = if on {
        Theme::text_primary()
    } else {
        Theme::text_secondary()
    };

    div()
        .id(id)
        .w(px(44.0))
        .h(px(24.0))
        .flex_shrink_0()
        .rounded_full()
        .p(px(2.0))
        .bg(track_bg)
        .border_1()
        .border_color(track_border)
        .flex()
        .items_center()
        .when(on, |el| el.justify_end())
        .when(!on, |el| el.justify_start())
        .cursor_pointer()
        .child(
            div()
                .w(px(18.0))
                .h(px(18.0))
                .rounded_full()
                .bg(thumb_color),
        )
}

pub type HoverCallback = Rc<dyn Fn(Option<f32>, &mut Window, &mut App)>;
pub type DragStartCallback = Rc<dyn Fn(Bounds<Pixels>, f32, &mut Window, &mut App)>;

#[derive(Clone, Default)]
pub struct WaveformVisualOptions {
    pub hover_ratio: Option<f32>,
    pub drag_ratio: Option<f32>,
    pub loading_phase: Option<f32>,
    pub duration_sec: f64,
    pub show_tooltip: bool,
    pub on_hover: Option<HoverCallback>,
    pub on_drag_start: Option<DragStartCallback>,
}

pub fn mirrored_waveform(
    id_prefix: impl Into<SharedString>,
    samples: Arc<[f32]>,
    progress: f32,
    height_px: f32,
    gap_px: f32,
    on_seek: Option<SeekCallback>,
) -> Div {
    mirrored_waveform_enhanced(
        id_prefix,
        samples,
        progress,
        height_px,
        gap_px,
        &[],
        on_seek,
        WaveformVisualOptions::default(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn mirrored_waveform_enhanced(
    id_prefix: impl Into<SharedString>,
    samples: Arc<[f32]>,
    progress: f32,
    height_px: f32,
    gap_px: f32,
    marker_ratios: &[f32],
    on_seek: Option<SeekCallback>,
    opts: WaveformVisualOptions,
) -> Div {
    let prefix = id_prefix.into();
    let total = samples.len().max(1);
    let display_progress = opts.drag_ratio.unwrap_or(progress).clamp(0.0, 1.0);
    let hover_ratio = opts.drag_ratio.or(opts.hover_ratio).map(|r| r.clamp(0.0, 1.0));
    let loading_phase = opts.loading_phase;
    let upper_max = (height_px * 0.66 - 1.0).max(4.0);
    let lower_max = (height_px * 0.30 - 1.0).max(2.0);
    let reflect_played = Theme::with_alpha(Theme::sc_orange(), 0.34);
    let unplayed = Theme::wave_unplayed();
    let unplayed_reflect = Theme::wave_unplayed_reflect();
    let marker_color = Theme::sc_orange_bright();
    let hover_line_color = Theme::with_alpha(Theme::text_primary(), 0.72);
    let hover_bar_tint = Theme::with_alpha(Theme::text_primary(), 0.20);
    let orange_grad = linear_gradient(
        180.0,
        linear_color_stop(Theme::sc_orange_bright(), 0.0),
        linear_color_stop(Theme::sc_orange(), 1.0),
    );

    let marker_bins: Vec<bool> = if marker_ratios.is_empty() {
        Vec::new()
    } else {
        let mut bins = vec![false; total];
        for &r in marker_ratios {
            if (0.0..=1.0).contains(&r) {
                let bin = ((r * total as f32) as usize).min(total - 1);
                bins[bin] = true;
            }
        }
        bins
    };

    let bounds_cell = Rc::new(Cell::new(Bounds::default()));
    let bounds_for_paint = bounds_cell.clone();
    let bounds_for_move = bounds_cell.clone();

    let upper_radii = Corners {
        top_left: px(1.0),
        top_right: px(1.0),
        bottom_right: px(0.0),
        bottom_left: px(0.0),
    };
    let upper_partial_radii = Corners {
        top_left: px(1.0),
        top_right: px(0.0),
        bottom_right: px(0.0),
        bottom_left: px(0.0),
    };
    let lower_radii = Corners {
        top_left: px(0.0),
        top_right: px(0.0),
        bottom_right: px(1.0),
        bottom_left: px(1.0),
    };
    let lower_partial_radii = Corners {
        top_left: px(0.0),
        top_right: px(0.0),
        bottom_right: px(0.0),
        bottom_left: px(1.0),
    };

    let wf_canvas = canvas(
        move |bounds, _, _| bounds,
        move |bounds: Bounds<Pixels>, _, window, _| {
            bounds_for_paint.set(bounds);
            let width_f = f32::from(bounds.size.width);
            if width_f <= 0.0 || samples.is_empty() {
                return;
            }
            let total_gaps = gap_px * (total.saturating_sub(1) as f32);
            let bar_w = ((width_f - total_gaps) / total as f32).max(1.0);
            let step = bar_w + gap_px;
            let origin_x = f32::from(bounds.origin.x);
            let origin_y = f32::from(bounds.origin.y);
            let upper_bottom = origin_y + upper_max + 1.0;
            let lower_top = upper_bottom + 1.5;
            let played_cursor = display_progress * total as f32;
            let hover_cursor = hover_ratio.map(|r| r * total as f32);

            for (i, &amp) in samples.iter().enumerate() {
                let x = origin_x + i as f32 * step;
                let bar_fill = (played_cursor - i as f32).clamp(0.0, 1.0);
                let up_h = (amp * upper_max).clamp(2.0, upper_max);
                let low_h = (amp * lower_max * 0.86).clamp(1.5, lower_max);
                let up_y = upper_bottom - up_h;

                if marker_bins.get(i).copied().unwrap_or(false) {
                    let dot_x = x + (bar_w - 3.5) * 0.5;
                    let dot_y = up_y - 5.5;
                    window.paint_quad(
                        fill(
                            Bounds::new(point(px(dot_x), px(dot_y)), size(px(3.5), px(3.5))),
                            marker_color,
                        )
                        .corner_radii(Corners::all(px(1.75))),
                    );
                }

                let up_bounds = Bounds::new(point(px(x), px(up_y)), size(px(bar_w), px(up_h)));
                if bar_fill >= 1.0 {
                    window.paint_quad(fill(up_bounds, orange_grad).corner_radii(upper_radii));
                } else if bar_fill <= 0.0 {
                    window.paint_quad(fill(up_bounds, unplayed).corner_radii(upper_radii));
                } else {
                    window.paint_quad(fill(up_bounds, unplayed).corner_radii(upper_radii));
                    let fill_bounds = Bounds::new(
                        point(px(x), px(up_y)),
                        size(px(bar_w * bar_fill), px(up_h)),
                    );
                    window.paint_quad(
                        fill(fill_bounds, orange_grad).corner_radii(upper_partial_radii),
                    );
                }

                if let Some(hc) = hover_cursor
                    && i as f32 >= played_cursor
                    && (i as f32) < hc
                {
                    window.paint_quad(fill(up_bounds, hover_bar_tint).corner_radii(upper_radii));
                }

                if let Some(lp) = loading_phase {
                    let frac = i as f32 / total as f32;
                    let head = (lp * 0.65).rem_euclid(1.4) - 0.2;
                    let dist = (frac - head).abs();
                    if dist < 0.22 {
                        let shimmer = (1.0 - dist / 0.22).powf(2.0) * 0.58;
                        let shimmer_color =
                            Theme::with_alpha(Theme::sc_orange_bright(), shimmer);
                        window.paint_quad(
                            fill(up_bounds, shimmer_color).corner_radii(upper_radii),
                        );
                    }
                }

                let low_bounds =
                    Bounds::new(point(px(x), px(lower_top)), size(px(bar_w), px(low_h)));
                if bar_fill >= 1.0 {
                    window.paint_quad(
                        fill(low_bounds, reflect_played).corner_radii(lower_radii),
                    );
                } else if bar_fill <= 0.0 {
                    window.paint_quad(
                        fill(low_bounds, unplayed_reflect).corner_radii(lower_radii),
                    );
                } else {
                    window.paint_quad(
                        fill(low_bounds, unplayed_reflect).corner_radii(lower_radii),
                    );
                    let fill_bounds = Bounds::new(
                        point(px(x), px(lower_top)),
                        size(px(bar_w * bar_fill), px(low_h)),
                    );
                    window.paint_quad(
                        fill(fill_bounds, reflect_played).corner_radii(lower_partial_radii),
                    );
                }
            }

            if let Some(hr) = hover_ratio {
                let hx = origin_x + (hr * width_f).clamp(0.0, (width_f - 1.5).max(0.0));
                let line_bounds =
                    Bounds::new(point(px(hx), px(origin_y)), size(px(1.5), px(height_px)));
                window.paint_quad(
                    fill(line_bounds, hover_line_color).corner_radii(Corners::all(px(1.0))),
                );
            }
        },
    )
    .size_full();

    let tooltip = if opts.show_tooltip && opts.duration_sec > 0.0 {
        hover_ratio.map(|hr| {
            let secs = (hr as f64 * opts.duration_sec).clamp(0.0, opts.duration_sec);
            let label = crate::models::format_seconds(secs);
            let pct = hr.clamp(0.06, 0.94);
            div()
                .absolute()
                .top(px(-24.0))
                .left(gpui::relative(pct))
                .ml(px(-20.0))
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(5.0))
                .bg(gpui::rgba(0x0c0c12f0))
                .border_1()
                .border_color(Theme::hairline_prism())
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Theme::text_primary())
                .child(label)
        })
    } else {
        None
    };

    let on_hover = opts.on_hover;
    let on_hover_exit = on_hover.clone();
    let on_drag_start = opts.on_drag_start;
    let seek_for_click = on_seek;

    div().relative().w_full().h(px(height_px)).child(
        div()
            .id(prefix)
            .size_full()
            .when(seek_for_click.is_some(), |el| el.cursor_pointer())
            .when_some(on_hover, |el, hover_cb| {
                el.on_mouse_move(move |event, window, cx| {
                    let bounds = bounds_for_move.get();
                    let w = f32::from(bounds.size.width);
                    if w > 0.0 {
                        let ratio =
                            ((f32::from(event.position.x) - f32::from(bounds.origin.x)) / w)
                                .clamp(0.0, 1.0);
                        hover_cb(Some(ratio), window, cx);
                    }
                })
            })
            .when_some(on_hover_exit, |el, hover_cb| {
                el.on_hover(move |hovered, window, cx| {
                    if !*hovered {
                        hover_cb(None, window, cx);
                    }
                })
            })
            .when_some(seek_for_click, |el, seek| {
                el.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    let bounds = bounds_cell.get();
                    let w = f32::from(bounds.size.width);
                    if w > 0.0 {
                        let ratio =
                            ((f32::from(event.position.x) - f32::from(bounds.origin.x)) / w)
                                .clamp(0.0, 1.0);
                        if let Some(drag_cb) = &on_drag_start {
                            drag_cb(bounds, ratio, window, cx);
                        } else {
                            seek(ratio, window, cx);
                        }
                    }
                })
            })
            .child(wf_canvas),
    )
    .when_some(tooltip, |el, tip| el.child(tip))
}

pub fn eq_bars_animated(is_playing: bool, phase: f32, animated: bool) -> Div {
    let heights = if !is_playing {
        [4.0f32, 4.0, 4.0]
    } else if animated {
        [
            4.5 + 8.5 * ((phase * 5.2).sin() * 0.5 + 0.5),
            4.0 + 10.0 * ((phase * 6.7 + 1.4).sin() * 0.5 + 0.5),
            4.5 + 8.5 * ((phase * 4.8 + 2.7).sin() * 0.5 + 0.5),
        ]
    } else {
        [7.0f32, 13.0, 9.0]
    };
    div()
        .w(px(16.0))
        .h(px(14.0))
        .flex()
        .items_end()
        .justify_center()
        .gap(px(2.5))
        .children(heights.into_iter().map(|h| {
            div()
                .w(px(2.5))
                .h(px(h))
                .rounded(px(2.0))
                .bg(Theme::sc_orange())
        }))
}

pub fn skeleton_stream_rows(count: usize) -> Div {
    div()
        .flex()
        .flex_col()
        .child(hairline_h())
        .children((0..count).map(|i| {
            let wf_bars: [f32; 22] = [
                12.0, 18.0, 24.0, 16.0, 20.0, 28.0, 14.0, 22.0, 26.0, 15.0, 19.0, 25.0, 13.0, 21.0,
                27.0, 17.0, 23.0, 14.0, 19.0, 22.0, 15.0, 11.0,
            ];
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(13.0))
                        .flex()
                        .items_center()
                        .gap(px(16.0))
                        .child(
                            div()
                                .w(px(56.0))
                                .h(px(56.0))
                                .flex_shrink_0()
                                .rounded(px(10.0))
                                .bg(Theme::skeleton_surface()),
                        )
                        .child(
                            div()
                                .w(px(210.0))
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .gap(px(7.0))
                                .child(
                                    div()
                                        .w(px(130.0 + ((i * 19) % 55) as f32))
                                        .h(px(12.0))
                                        .rounded(px(5.0))
                                        .bg(Theme::skeleton_bar()),
                                )
                                .child(
                                    div()
                                        .w(px(96.0 + ((i * 13) % 40) as f32))
                                        .h(px(9.0))
                                        .rounded(px(4.0))
                                        .bg(Theme::skeleton_reflect()),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h(px(34.0))
                                .flex()
                                .items_center()
                                .gap(px(3.0))
                                .children(wf_bars.iter().enumerate().map(|(bi, h)| {
                                    div()
                                        .flex_1()
                                        .h(px(*h * if (bi + i) % 3 == 0 { 0.8 } else { 1.0 }))
                                        .rounded(px(2.0))
                                        .bg(Theme::skeleton_surface())
                                })),
                        )
                        .child(
                            div()
                                .w(px(108.0))
                                .h(px(10.0))
                                .rounded(px(4.0))
                                .bg(Theme::skeleton_reflect()),
                        ),
                )
                .child(hairline_h())
        }))
}

pub fn skeleton_card_grid(count: usize, card_width: f32) -> Div {
    div()
        .flex()
        .flex_wrap()
        .gap(px(16.0))
        .children((0..count).map(|_| {
            obsidian_slab()
                .w(px(card_width))
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .w(px(card_width - 26.0))
                        .h(px(card_width - 26.0))
                        .rounded(px(12.0))
                        .bg(Theme::skeleton_surface()),
                )
                .child(
                    div()
                        .w(px(card_width * 0.65))
                        .h(px(12.0))
                        .rounded(px(4.0))
                        .bg(Theme::skeleton_bar()),
                )
                .child(
                    div()
                        .w(px(card_width * 0.42))
                        .h(px(10.0))
                        .rounded(px(4.0))
                        .bg(Theme::skeleton_reflect()),
                )
        }))
}
