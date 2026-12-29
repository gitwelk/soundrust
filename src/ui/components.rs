use crate::artwork::{placeholder_accent_for, placeholder_gradient_for};
use crate::theme::Theme;
use gpui::{
    AnyElement, App, Div, ElementId, FontWeight, Hsla, IntoElement, MouseButton, ParentElement,
    RenderImage, SharedString, Stateful, Styled, Window, div, img, linear_color_stop,
    linear_gradient, prelude::*, px,
};
use std::rc::Rc;
use std::sync::Arc;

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
    let bars = [8.0f32, 15.0, 19.0, 12.0, 16.0];
    div()
        .w(px(32.0))
        .h(px(32.0))
        .flex_shrink_0()
        .rounded(px(9.0))
        .flex()
        .items_end()
        .justify_center()
        .gap(px(2.5))
        .pb(px(6.5))
        .bg(linear_gradient(
            155.0,
            linear_color_stop(Theme::sc_orange_bright(), 0.0),
            linear_color_stop(Theme::sc_orange_deep(), 1.0),
        ))
        .border_1()
        .border_color(Theme::with_alpha(Theme::text_primary(), 0.28))
        .shadow(Theme::shadow_orange_orb())
        .children(bars.into_iter().map(|h| {
            div()
                .w(px(2.5))
                .h(px(h))
                .rounded(px(2.0))
                .bg(Theme::text_primary())
        }))
}

pub fn cover_art(
    image: Option<Arc<RenderImage>>,
    seed: u64,
    size_px: f32,
    radius_px: f32,
) -> AnyElement {
    if let Some(rendered) = image {
        div()
            .w(px(size_px))
            .h(px(size_px))
            .flex_shrink_0()
            .rounded(px(radius_px))
            .overflow_hidden()
            .border_1()
            .border_color(Theme::with_alpha(Theme::text_primary(), 0.16))
            .shadow(Theme::shadow_artwork())
            .child(img(rendered).w(px(size_px)).h(px(size_px)))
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

pub fn play_orb(id: impl Into<ElementId>, is_playing: bool, size_px: f32) -> Stateful<Div> {
    let label = if is_playing { "❚❚" } else { "▶" };
    let font_size = (size_px * 0.34).clamp(12.0, 17.0);
    div()
        .id(id)
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .when(!is_playing, |el| el.pl(px(2.0)))
        .bg(linear_gradient(
            155.0,
            linear_color_stop(Theme::sc_orange_bright(), 0.0),
            linear_color_stop(Theme::sc_orange_deep(), 1.0),
        ))
        .border_1()
        .border_color(Theme::with_alpha(Theme::text_primary(), 0.32))
        .shadow(Theme::shadow_orange_orb())
        .text_size(px(font_size))
        .font_weight(FontWeight::BOLD)
        .text_color(Theme::text_primary())
        .cursor_pointer()
        .hover(|s| s.opacity(0.92))
        .child(label)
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
    let prefix = id_prefix.into();
    let total = samples.len().max(1);
    let clamped = progress.clamp(0.0, 1.0);
    let upper_max = (height_px * 0.66 - 1.0).max(4.0);
    let lower_max = (height_px * 0.30 - 1.0).max(2.0);
    let reflect_played = Theme::with_alpha(Theme::sc_orange(), 0.34);

    div()
        .flex()
        .items_stretch()
        .h(px(height_px))
        .w_full()
        .gap(px(gap_px))
        .children(samples.iter().enumerate().map(|(i, amp)| {
            let bar_ratio = (i as f32 + 0.5) / total as f32;
            let is_played = clamped > 0.0 && (i as f32 / total as f32) <= clamped;
            let up_h = (amp * upper_max).clamp(2.0, upper_max);
            let low_h = (amp * lower_max * 0.86).clamp(1.5, lower_max);

            let upper_bar = if is_played {
                div().w_full().h(px(up_h)).rounded_t(px(1.0)).bg(linear_gradient(
                    180.0,
                    linear_color_stop(Theme::sc_orange_bright(), 0.0),
                    linear_color_stop(Theme::sc_orange(), 1.0),
                ))
            } else {
                div()
                    .w_full()
                    .h(px(up_h))
                    .rounded_t(px(1.0))
                    .bg(Theme::wave_unplayed())
            };

            let lower_bar = div().w_full().h(px(low_h)).rounded_b(px(1.0)).bg(if is_played {
                reflect_played
            } else {
                Theme::wave_unplayed_reflect()
            });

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
