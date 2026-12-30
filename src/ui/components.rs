use crate::artwork::{decode_embedded_image, placeholder_accent_for, placeholder_gradient_for};
use crate::theme::Theme;
use gpui::{
    Animation, AnimationElement, AnimationExt, AnyElement, App, Div, ElementId, FontWeight, Hsla,
    IntoElement, MouseButton, ObjectFit, ParentElement, RenderImage, SharedString, Stateful,
    Styled, Window, div, img, linear_color_stop, linear_gradient, prelude::*, pulsating_between,
    px, svg,
};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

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

pub fn mirrored_waveform(
    id_prefix: impl Into<SharedString>,
    samples: &[f32],
    progress: f32,
    height_px: f32,
    gap_px: f32,
    on_seek: Option<SeekCallback>,
) -> Div {
    mirrored_waveform_with_markers(id_prefix, samples, progress, height_px, gap_px, &[], on_seek)
}

pub fn mirrored_waveform_with_markers(
    id_prefix: impl Into<SharedString>,
    samples: &[f32],
    progress: f32,
    height_px: f32,
    gap_px: f32,
    marker_ratios: &[f32],
    on_seek: Option<SeekCallback>,
) -> Div {
    let prefix = id_prefix.into();
    let total = samples.len().max(1);
    let clamped = progress.clamp(0.0, 1.0);
    let upper_max = (height_px * 0.66 - 1.0).max(4.0);
    let lower_max = (height_px * 0.30 - 1.0).max(2.0);
    let reflect_played = Theme::with_alpha(Theme::sc_orange(), 0.34);

    let mut marker_bins = vec![false; total];
    for &r in marker_ratios {
        if (0.0..=1.0).contains(&r) {
            let bin = ((r * total as f32) as usize).min(total - 1);
            marker_bins[bin] = true;
        }
    }

    div()
        .flex()
        .items_stretch()
        .h(px(height_px))
        .w_full()
        .gap(px(gap_px))
        .children(samples.iter().enumerate().map(|(i, amp)| {
            let bar_ratio = (i as f32 + 0.5) / total as f32;
            let bar_fill = (clamped * total as f32 - i as f32).clamp(0.0, 1.0);
            let has_marker = marker_bins[i];
            let up_h = (amp * upper_max).clamp(2.0, upper_max);
            let low_h = (amp * lower_max * 0.86).clamp(1.5, lower_max);

            let orange_grad = || {
                linear_gradient(
                    180.0,
                    linear_color_stop(Theme::sc_orange_bright(), 0.0),
                    linear_color_stop(Theme::sc_orange(), 1.0),
                )
            };

            let upper_bar = if bar_fill >= 1.0 {
                div().w_full().h(px(up_h)).rounded_t(px(1.0)).bg(orange_grad())
            } else if bar_fill <= 0.0 {
                div()
                    .w_full()
                    .h(px(up_h))
                    .rounded_t(px(1.0))
                    .bg(Theme::wave_unplayed())
            } else {
                div()
                    .w_full()
                    .h(px(up_h))
                    .rounded_t(px(1.0))
                    .bg(Theme::wave_unplayed())
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(bar_fill))
                            .rounded_tl(px(1.0))
                            .bg(orange_grad()),
                    )
            };

            let lower_bar = if bar_fill >= 1.0 {
                div()
                    .w_full()
                    .h(px(low_h))
                    .rounded_b(px(1.0))
                    .bg(reflect_played)
            } else if bar_fill <= 0.0 {
                div()
                    .w_full()
                    .h(px(low_h))
                    .rounded_b(px(1.0))
                    .bg(Theme::wave_unplayed_reflect())
            } else {
                div()
                    .w_full()
                    .h(px(low_h))
                    .rounded_b(px(1.0))
                    .bg(Theme::wave_unplayed_reflect())
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(bar_fill))
                            .rounded_bl(px(1.0))
                            .bg(reflect_played),
                    )
            };

            let cb = on_seek.clone();
            div()
                .id(SharedString::from(format!("{prefix}-b-{i}")))
                .flex_1()
                .min_w(px(2.0))
                .h_full()
                .flex()
                .flex_col()
                .when(cb.is_some(), |el| el.cursor_pointer())
                .when_some(cb, |el, seek| {
                    el.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        seek(bar_ratio, window, cx);
                    })
                })
                .child(
                    div()
                        .h(px(upper_max + 1.0))
                        .w_full()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .items_center()
                        .when(has_marker, |el| {
                            el.child(
                                div()
                                    .w(px(3.0))
                                    .h(px(3.0))
                                    .mb(px(2.0))
                                    .rounded_full()
                                    .bg(Theme::sc_orange_bright()),
                            )
                        })
                        .child(upper_bar),
                )
                .child(div().h(px(1.5)).w_full())
                .child(
                    div()
                        .h(px(lower_max + 1.0))
                        .w_full()
                        .flex()
                        .flex_col()
                        .justify_start()
                        .child(lower_bar),
                )
        }))
}

pub fn eq_bars(is_playing: bool) -> Div {
    let heights = if is_playing {
        [7.0f32, 13.0, 9.0]
    } else {
        [4.0f32, 4.0, 4.0]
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

pub fn empty_artwork_well(size_px: f32, radius_px: f32) -> Div {
    div()
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
        .rounded(px(radius_px))
        .bg(Theme::bg_well())
        .border_1()
        .border_color(Theme::hairline())
        .flex()
        .items_center()
        .justify_center()
        .text_size(px((size_px * 0.36).clamp(12.0, 22.0)))
        .text_color(Theme::text_muted())
        .child("♪")
}

pub fn flat_waveform(bars: usize, height_px: f32, gap_px: f32) -> Div {
    let upper_max = (height_px * 0.66 - 1.0).max(3.0);
    let lower_max = (height_px * 0.30 - 1.0).max(2.0);
    div()
        .flex()
        .items_stretch()
        .h(px(height_px))
        .w_full()
        .gap(px(gap_px))
        .children((0..bars).map(|_| {
            div()
                .flex_1()
                .min_w(px(2.0))
                .h_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .h(px(upper_max + 1.0))
                        .w_full()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .child(
                            div()
                                .w_full()
                                .h(px(2.5))
                                .rounded_t(px(1.0))
                                .bg(Theme::hairline_strong()),
                        ),
                )
                .child(div().h(px(1.5)).w_full())
                .child(
                    div()
                        .h(px(lower_max + 1.0))
                        .w_full()
                        .flex()
                        .flex_col()
                        .justify_start()
                        .child(
                            div()
                                .w_full()
                                .h(px(1.5))
                                .rounded_b(px(1.0))
                                .bg(Theme::hairline()),
                        ),
                )
        }))
}

pub fn skeleton_pulse(id: impl Into<ElementId>, content: Div) -> AnimationElement<Div> {
    content.with_animation(
        id,
        Animation::new(Duration::from_millis(1400))
            .repeat_synced()
            .with_easing(pulsating_between(0.45, 1.0))
            .with_max_fps(30.0),
        |el, opacity| el.opacity(opacity),
    )
}

pub fn skeleton_box(width_px: f32, height_px: f32, radius_px: f32) -> Div {
    div()
        .w(px(width_px))
        .h(px(height_px))
        .flex_shrink_0()
        .rounded(px(radius_px))
        .bg(Theme::skeleton_surface())
}

pub fn skeleton_bar_pct(width_pct: f32, height_px: f32) -> Div {
    div()
        .w(gpui::relative(width_pct))
        .h(px(height_px))
        .rounded_full()
        .bg(Theme::skeleton_bar())
}

pub fn skeleton_waveform(bars: usize, height_px: f32, gap_px: f32, seed: u64) -> Div {
    let upper_max = (height_px * 0.66 - 1.0).max(4.0);
    let lower_max = (height_px * 0.30 - 1.0).max(2.0);
    let mut state = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);

    div()
        .flex()
        .items_stretch()
        .h(px(height_px))
        .w_full()
        .gap(px(gap_px))
        .children((0..bars).map(|i| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let noise = ((state >> 33) as f32) / (u32::MAX as f32);
            let t = i as f32 / bars.max(1) as f32;
            let amp = (0.28 + 0.52 * (t * std::f32::consts::PI).sin().powf(0.8) * (0.45 + 0.55 * noise))
                .clamp(0.16, 0.92);
            let up_h = (amp * upper_max).clamp(2.0, upper_max);
            let low_h = (amp * lower_max * 0.86).clamp(1.5, lower_max);

            div()
                .flex_1()
                .min_w(px(2.0))
                .h_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .h(px(upper_max + 1.0))
                        .w_full()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .child(
                            div()
                                .w_full()
                                .h(px(up_h))
                                .rounded_t(px(1.0))
                                .bg(Theme::skeleton_surface()),
                        ),
                )
                .child(div().h(px(1.5)).w_full())
                .child(
                    div()
                        .h(px(lower_max + 1.0))
                        .w_full()
                        .flex()
                        .flex_col()
                        .justify_start()
                        .child(
                            div()
                                .w_full()
                                .h(px(low_h))
                                .rounded_b(px(1.0))
                                .bg(Theme::skeleton_reflect()),
                        ),
                )
        }))
}

pub fn skeleton_spotlight() -> Div {
    obsidian_slab()
        .flex()
        .flex_col()
        .child(specular_meniscus(Theme::hairline_prism(), 18.0))
        .child(skeleton_pulse(
            "skel-spotlight",
            div()
                .p(px(22.0))
                .flex()
                .items_stretch()
                .gap(px(24.0))
                .child(skeleton_box(164.0, 164.0, 14.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .justify_between()
                        .gap(px(14.0))
                        .child(
                            div()
                                .flex()
                                .items_start()
                                .justify_between()
                                .gap(px(16.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(14.0))
                                        .child(skeleton_box(46.0, 46.0, 23.0))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap(px(8.0))
                                                .child(skeleton_bar_pct(0.28, 11.0))
                                                .child(skeleton_bar_pct(0.58, 20.0))
                                                .child(skeleton_bar_pct(0.42, 11.0)),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .flex_shrink_0()
                                        .child(skeleton_box(32.0, 32.0, 8.0))
                                        .child(skeleton_box(32.0, 32.0, 8.0)),
                                ),
                        )
                        .child(skeleton_waveform(64, 64.0, 2.0, 101))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .child(hairline_h())
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(skeleton_box(190.0, 10.0, 5.0))
                                        .child(skeleton_box(76.0, 10.0, 5.0)),
                                ),
                        ),
                ),
        ))
}

pub fn skeleton_playlist_grid(prefix: &'static str, count: usize) -> AnimationElement<Div> {
    skeleton_pulse(
        SharedString::from(format!("skel-pl-grid-{prefix}")),
        skeleton_card_grid(count, 196.0),
    )
}

pub fn skeleton_track_table(prefix: &'static str, count: usize) -> AnimationElement<Div> {
    let table = div()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(12.0))
                .pb(px(10.0))
                .flex()
                .items_center()
                .gap(px(14.0))
                .text_size(px(12.5))
                .text_color(Theme::text_muted())
                .child(div().w(px(36.0)).flex().justify_center().child("#"))
                .child(div().flex_1().min_w_0().child("Track"))
                .child(div().w(px(140.0)).child("Genre"))
                .child(div().w(px(90.0)).flex().justify_end().child("Plays"))
                .child(div().w(px(56.0)).flex().justify_end().child("Time"))
                .child(div().w(px(72.0))),
        )
        .child(hairline_h())
        .children((0..count).map(|i| {
            let title_w = match i % 3 {
                0 => 0.56,
                1 => 0.42,
                _ => 0.64,
            };
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .px(px(12.0))
                        .py(px(10.0))
                        .flex()
                        .items_center()
                        .gap(px(14.0))
                        .child(
                            div()
                                .w(px(36.0))
                                .flex()
                                .justify_center()
                                .child(skeleton_box(16.0, 10.0, 5.0)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(12.0))
                                .child(skeleton_box(40.0, 40.0, 8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(skeleton_bar_pct(title_w, 12.5))
                                        .child(skeleton_bar_pct(0.30, 10.0)),
                                ),
                        )
                        .child(
                            div()
                                .w(px(140.0))
                                .child(skeleton_box(76.0, 10.5, 5.0)),
                        )
                        .child(
                            div()
                                .w(px(90.0))
                                .flex()
                                .justify_end()
                                .child(skeleton_box(44.0, 10.5, 5.0)),
                        )
                        .child(
                            div()
                                .w(px(56.0))
                                .flex()
                                .justify_end()
                                .child(skeleton_box(34.0, 10.5, 5.0)),
                        )
                        .child(
                            div()
                                .w(px(72.0))
                                .flex()
                                .justify_end()
                                .gap(px(4.0))
                                .child(skeleton_box(32.0, 32.0, 8.0))
                                .child(skeleton_box(32.0, 32.0, 8.0)),
                        ),
                )
                .child(hairline_h())
        }));
    skeleton_pulse(SharedString::from(format!("skel-table-{prefix}")), table)
}

pub fn skeleton_sidebar_playlists(count: usize) -> AnimationElement<Div> {
    let list = div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .children((0..count).map(|i| {
            let title_w = if i % 2 == 0 { 0.74 } else { 0.56 };
            div()
                .px(px(8.0))
                .py(px(7.0))
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(skeleton_box(30.0, 30.0, 7.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(skeleton_bar_pct(title_w, 11.5))
                        .child(skeleton_bar_pct(0.48, 9.5)),
                )
        }));
    skeleton_pulse("skel-sidebar-pl", list)
}

pub fn skeleton_inspector_queue(count: usize) -> AnimationElement<Div> {
    let content = div()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(skeleton_box(84.0, 11.0, 5.5))
                .child(
                    div()
                        .p(px(8.0))
                        .rounded(px(10.0))
                        .bg(Theme::bg_row_active_bot())
                        .border_1()
                        .border_color(Theme::hairline())
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(skeleton_box(38.0, 38.0, 7.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(skeleton_bar_pct(0.76, 11.5))
                                .child(skeleton_bar_pct(0.48, 9.5)),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(skeleton_box(112.0, 11.0, 5.5))
                .children((0..count).map(|i| {
                    let w = match i % 3 {
                        0 => 0.72,
                        1 => 0.58,
                        _ => 0.66,
                    };
                    div()
                        .p(px(7.0))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(skeleton_box(36.0, 36.0, 7.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(skeleton_bar_pct(w, 11.5))
                                .child(skeleton_bar_pct(0.46, 9.5)),
                        )
                        .child(skeleton_box(30.0, 10.0, 5.0))
                })),
        );
    skeleton_pulse("skel-insp-queue", content)
}

pub fn skeleton_inspector_info() -> AnimationElement<Div> {
    let content = div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .flex()
                .justify_center()
                .child(skeleton_box(260.0, 260.0, 14.0)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(skeleton_bar_pct(0.72, 16.0))
                .child(skeleton_bar_pct(0.44, 12.0)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(skeleton_box(92.0, 36.0, 18.0))
                .child(skeleton_box(96.0, 36.0, 18.0)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .children((0..5).map(|_| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(hairline_h())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(skeleton_box(68.0, 11.0, 5.5))
                                .child(skeleton_box(74.0, 11.0, 5.5)),
                        )
                })),
        );
    skeleton_pulse("skel-insp-info", content)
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
