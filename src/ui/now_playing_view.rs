use crate::artwork::{build_ambient_glow, palette_key};
use crate::lyrics::{LyricsState, TrackLyrics};
use crate::models::{PlaybackStatus, RepeatMode, Track, format_seconds};
use crate::theme::Theme;
use crate::ui::app_view::{ActiveInput, SoundrustApp, WAVEFORM_BARS};
use crate::ui::components::{
    ICON_CHEVRON_DOWN, ICON_NEXT, ICON_PREV, ICON_REPEAT, ICON_REPEAT_ONE, ICON_SEARCH,
    ICON_SHUFFLE, cover_art, mirrored_waveform, obsidian_btn, obsidian_icon_btn, obsidian_svg_btn,
    play_orb, verified_mark,
};
use crate::ui::window_chrome::{apply_window_drag, block_window_drag};
use gpui::{
    Animation, AnimationExt, Bounds, BoxShadow, Context, Corners, Div, FontWeight, Hsla,
    IntoElement, MouseButton, ObjectFit, ParentElement, RenderImage, SharedString, Styled, Window,
    canvas, div, ease_out_quint, img, linear_color_stop, linear_gradient, point, prelude::*, px,
    rgba, size, svg,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

const AUTO_SCROLL_PAUSE: Duration = Duration::from_secs(4);
const INTRO_SPACER_ID: &str = "lyrics-top-spacer";

impl SoundrustApp {
    pub(crate) fn ensure_ambient_glow_textures(&mut self) -> [Arc<RenderImage>; 3] {
        let key = palette_key(self.ambient_palette);
        if self.ambient_glow_key != Some(key) || self.ambient_glow_textures.is_none() {
            let [c0, c1, c2] = self.ambient_palette;
            let t0 = build_ambient_glow(c0, 224, 0.56, 1.85);
            let t1 = build_ambient_glow(c1, 224, 0.44, 2.0);
            let t2 = build_ambient_glow(c2, 224, 0.38, 2.1);
            self.ambient_glow_key = Some(key);
            self.ambient_glow_textures = Some([t0, t1, t2]);
        }
        self.ambient_glow_textures.clone().unwrap()
    }

    pub(crate) fn render_now_playing_overlay(
        &mut self,
        window: &mut Window,
        is_csd: bool,
        left_controls: Option<Div>,
        right_controls: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !self.now_playing_open {
            return None;
        }
        let track = self.current_track.clone()?;

        let vp = window.viewport_size();
        let vp_w = vp.width.as_f32().max(800.0);
        let vp_h = vp.height.as_f32().max(560.0);
        let cover_size = ((vp_h - 320.0).min(vp_w * 0.33)).clamp(250.0, 420.0);
        let is_compact = vp_h < 720.0 || vp_w < 1120.0;

        let is_playing = self.player.status == PlaybackStatus::Playing;
        let is_loading = self.player.status == PlaybackStatus::Loading;
        let dur = self
            .player
            .duration_sec
            .max((track.duration_ms / 1000) as f64)
            .max(0.0);
        let pos = self.smooth_position_sec().clamp(0.0, dur.max(1.0));
        let progress = if dur > 0.0 {
            (pos / dur).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };

        let now = Instant::now();
        let dt = self
            .now_playing_last_frame_at
            .map(|prev| now.duration_since(prev).as_secs_f32().clamp(0.001, 0.05))
            .unwrap_or(1.0 / 60.0);
        self.now_playing_last_frame_at = Some(now);

        if !cx.reduce_motion() {
            window.request_animation_frame();
        }

        let [t0, t1, t2] = self.ensure_ambient_glow_textures();
        let primary_color = self.display_palette[0];
        let phase = self.now_playing_opened_at.elapsed().as_secs_f32();
        let pulse = if is_playing {
            0.94 + 0.10 * (phase * 0.55).sin()
        } else {
            0.78
        };

        let lyrics_state = self
            .lyrics_cache
            .get(&track.id)
            .cloned()
            .unwrap_or(LyricsState::Loading);

        let lyrics_offset_ms = self.lyrics_offset_for(track.id);
        let lyrics_offset_sec = lyrics_offset_ms as f64 / 1000.0;
        let synced_pos = (pos + lyrics_offset_sec).max(0.0);

        let active_lyric_idx = match &lyrics_state {
            LyricsState::Loaded(data) => data.active_line_index(synced_pos),
            _ => None,
        };

        if let LyricsState::Loaded(data) = &lyrics_state
            && data.is_synced()
        {
            self.update_lyrics_alphas(track.id, data.synced.len(), active_lyric_idx, dt);
            self.update_lyrics_scroll(active_lyric_idx, data.synced.len(), vp_h, dt);
        }

        let ambient_bg = div().absolute().inset_0().bg(rgba(0x050507ff)).child(
            canvas(
                |bounds, _, _| bounds,
                move |bounds: Bounds<gpui::Pixels>, _, window, _| {
                    let w = bounds.size.width.as_f32().max(1.0);
                    let h = bounds.size.height.as_f32().max(1.0);
                    let ox = bounds.origin.x.as_f32();
                    let oy = bounds.origin.y.as_f32();
                    let base = w.max(h);

                    let mut draw_orb =
                        |tex: Arc<RenderImage>, cx_frac: f32, cy_frac: f32, r_frac: f32| {
                            let diam = base * r_frac * pulse;
                            let center = point(px(ox + w * cx_frac), px(oy + h * cy_frac));
                            let orb_bounds = Bounds::centered_at(center, size(px(diam), px(diam)));
                            let safe_bounds = Bounds::new(
                                point(orb_bounds.origin.x + px(3.0), orb_bounds.origin.y + px(3.0)),
                                size(orb_bounds.size.width - px(6.0), orb_bounds.size.height - px(6.0)),
                            );
                            let _ = window.paint_image(
                                bounds.intersect(&safe_bounds),
                                orb_bounds,
                                Corners::all(px(0.0)),
                                tex,
                                0,
                                false,
                            );
                        };

                    let s1 = phase * 0.18;
                    let s2 = phase * 0.13 + 2.1;
                    let s3 = phase * 0.11 + 4.3;
                    let s4 = phase * 0.15 + 1.1;

                    draw_orb(
                        t0.clone(),
                        0.23 + 0.08 * s1.sin(),
                        0.46 + 0.09 * (s1 * 0.8).cos(),
                        0.96,
                    );
                    draw_orb(
                        t1.clone(),
                        0.74 + 0.11 * s2.cos(),
                        0.32 + 0.12 * s2.sin(),
                        0.92,
                    );
                    draw_orb(
                        t2.clone(),
                        0.66 + 0.12 * s3.sin(),
                        0.76 + 0.09 * (s3 * 1.1).cos(),
                        0.88,
                    );
                    draw_orb(
                        t0,
                        0.86 + 0.07 * s4.cos(),
                        0.56 + 0.11 * s4.sin(),
                        0.70,
                    );
                },
            )
            .size_full(),
        );

        let dark_scrim = div()
            .absolute()
            .inset_0()
            .bg(linear_gradient(
                90.0,
                linear_color_stop(rgba(0x0404064d), 0.0),
                linear_color_stop(rgba(0x040406b8), 1.0),
            ))
            .child(
                div().absolute().inset_0().bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgba(0x0404068c), 0.0),
                    linear_color_stop(rgba(0x04040600), 0.28),
                )),
            )
            .child(
                div().absolute().inset_0().bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgba(0x04040600), 0.72),
                    linear_color_stop(rgba(0x040406b8), 1.0),
                )),
            );

        let header = self.render_now_playing_header(is_csd, left_controls, right_controls, cx);
        let left_col = self.render_now_playing_left(
            &track,
            cover_size,
            is_compact,
            is_playing,
            is_loading,
            pos,
            dur,
            progress,
            primary_color,
            cx,
        );
        let right_col = self.render_now_playing_lyrics(
            &track,
            &lyrics_state,
            active_lyric_idx,
            lyrics_offset_ms,
            is_compact,
            primary_color,
            phase,
            cx,
        );

        let content_pad_x = if is_compact { 28.0 } else { 48.0 };
        let col_gap = if is_compact { 32.0 } else { 56.0 };

        let overlay = div()
            .id("now-playing-overlay")
            .absolute()
            .inset_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(ambient_bg)
            .child(dark_scrim)
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(header)
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .max_w(px(1380.0))
                            .mx_auto()
                            .px(px(content_pad_x))
                            .pb(px(if is_compact { 20.0 } else { 32.0 }))
                            .flex()
                            .items_center()
                            .gap(px(col_gap))
                            .child(left_col)
                            .child(right_col),
                    ),
            )
            .with_animation(
                ("now-playing-enter", self.now_playing_open_gen),
                Animation::new(Duration::from_millis(280)).with_easing(ease_out_quint()),
                |el, delta| {
                    let alpha = (delta * 1.15).clamp(0.0, 1.0);
                    let offset = (1.0 - delta) * 18.0;
                    el.opacity(alpha).top(px(offset))
                },
            );

        Some(overlay)
    }

    fn target_line_alpha(active_idx: Option<usize>, line_idx: usize) -> f32 {
        let dist = active_idx.map(|a| a.abs_diff(line_idx)).unwrap_or(line_idx + 1);
        match dist {
            0 => 1.0,
            1 => 0.34,
            2 => 0.19,
            _ => 0.11,
        }
    }

    fn update_lyrics_alphas(
        &mut self,
        track_id: u64,
        total_lines: usize,
        active_idx: Option<usize>,
        dt: f32,
    ) {
        if self.lyrics_visual_track_id != Some(track_id)
            || self.lyrics_visual_alphas.len() != total_lines
        {
            self.lyrics_visual_track_id = Some(track_id);
            self.lyrics_visual_alphas = (0..total_lines)
                .map(|i| Self::target_line_alpha(active_idx, i))
                .collect();
            return;
        }
        let rise_k = 1.0 - (-12.5 * dt).exp();
        let fall_k = 1.0 - (-6.2 * dt).exp();
        for (i, alpha) in self.lyrics_visual_alphas.iter_mut().enumerate() {
            let target = Self::target_line_alpha(active_idx, i);
            let k = if target > *alpha { rise_k } else { fall_k };
            let next = *alpha + (target - *alpha) * k;
            *alpha = if (target - next).abs() < 0.002 {
                target
            } else {
                next
            };
        }
    }

    fn update_lyrics_scroll(
        &mut self,
        active_idx: Option<usize>,
        total_lines: usize,
        vp_h: f32,
        dt: f32,
    ) {
        let paused = self
            .lyrics_auto_scroll_paused_until
            .is_some_and(|until| Instant::now() < until);
        if paused || total_lines == 0 {
            return;
        }
        let container_bounds = self.lyrics_scroll_handle.bounds();
        let container_h = container_bounds.size.height.as_f32();
        if container_h <= 10.0 {
            return;
        }
        let max_scroll = self.lyrics_scroll_handle.max_offset().y.as_f32().max(0.0);

        let clamped_target = match active_idx {
            None => {
                self.lyrics_last_active_idx = None;
                0.0
            }
            Some(idx) => {
                let item_ix = idx + 1;
                let target_y =
                    if let Some(item_bounds) = self.lyrics_scroll_handle.bounds_for_item(item_ix) {
                        let item_center_in_content =
                            (item_bounds.origin.y.as_f32() - container_bounds.origin.y.as_f32())
                                + item_bounds.size.height.as_f32() * 0.5;
                        (item_center_in_content - container_h * 0.38).max(0.0)
                    } else {
                        let approx_line_h = if vp_h < 720.0 { 54.0 } else { 64.0 };
                        (idx as f32 * approx_line_h).max(0.0)
                    };
                target_y.min(max_scroll)
            }
        };

        let jumped = match (self.lyrics_last_active_idx, active_idx) {
            (Some(prev), Some(idx)) => prev.abs_diff(idx) > 4,
            (None, Some(idx)) => idx > 2,
            _ => false,
        };
        self.lyrics_last_active_idx = active_idx;

        if jumped {
            self.lyrics_current_scroll_y = clamped_target;
            self.lyrics_scroll_velocity = 0.0;
        } else {
            let omega = if active_idx.is_some() { 7.8_f32 } else { 7.0_f32 };
            let f = 1.0 + 2.0 * dt * omega;
            let oo = omega * omega;
            let hoo = dt * oo;
            let hhoo = dt * hoo;
            let det_inv = 1.0 / (f + hhoo);
            let det_x = f * self.lyrics_current_scroll_y
                + dt * self.lyrics_scroll_velocity
                + hhoo * clamped_target;
            let det_v =
                self.lyrics_scroll_velocity + hoo * (clamped_target - self.lyrics_current_scroll_y);
            self.lyrics_current_scroll_y = det_x * det_inv;
            self.lyrics_scroll_velocity = det_v * det_inv;
            if (clamped_target - self.lyrics_current_scroll_y).abs() < 0.25
                && self.lyrics_scroll_velocity.abs() < 1.0
            {
                self.lyrics_current_scroll_y = clamped_target;
                self.lyrics_scroll_velocity = 0.0;
            }
        }
        self.lyrics_scroll_handle
            .set_offset(point(px(0.0), px(-self.lyrics_current_scroll_y)));
    }

    fn render_now_playing_header(
        &self,
        is_csd: bool,
        left_controls: Option<Div>,
        right_controls: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let header = div()
            .w_full()
            .h(px(58.0))
            .flex_shrink_0()
            .px(px(20.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.0))
                    .when_some(left_controls, |el, ctrls| el.child(ctrls))
                    .child(block_window_drag(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("np-close-btn")
                                    .h(px(32.0))
                                    .pl(px(10.0))
                                    .pr(px(12.0))
                                    .rounded_full()
                                    .bg(rgba(0xffffff12))
                                    .border_1()
                                    .border_color(rgba(0xffffff20))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .cursor_pointer()
                                    .hover(|s| {
                                        s.bg(rgba(0xffffff22)).border_color(rgba(0xffffff38))
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_now_playing();
                                        cx.notify();
                                    }))
                                    .child(
                                        svg()
                                            .data(ICON_CHEVRON_DOWN)
                                            .w(px(15.0))
                                            .h(px(15.0))
                                            .text_color(Theme::text_primary()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(Theme::text_primary())
                                            .child("Minimize"),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgba(0xffffff66))
                                    .child("Esc / F"),
                            ),
                    )),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xffffff6e))
                    .child("NOW PLAYING"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(block_window_drag(
                        div().child(
                            div()
                                .id("np-toggle-search")
                                .h(px(32.0))
                                .px(px(12.0))
                                .rounded_full()
                                .bg(if self.lyrics_search_open {
                                    rgba(0xffffff26)
                                } else {
                                    rgba(0xffffff12)
                                })
                                .border_1()
                                .border_color(if self.lyrics_search_open {
                                    rgba(0xffffff42)
                                } else {
                                    rgba(0xffffff20)
                                })
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .cursor_pointer()
                                .hover(|s| {
                                    s.bg(rgba(0xffffff22)).border_color(rgba(0xffffff38))
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_lyrics_search(window, cx);
                                    cx.notify();
                                }))
                                .child(
                                    svg()
                                        .data(ICON_SEARCH)
                                        .w(px(13.5))
                                        .h(px(13.5))
                                        .text_color(Theme::text_primary()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(Theme::text_primary())
                                        .child("Lyrics search"),
                                ),
                        ),
                    ))
                    .when_some(right_controls, |el, ctrls| el.child(ctrls)),
            );

        apply_window_drag(header, is_csd)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_now_playing_left(
        &mut self,
        track: &Track,
        cover_size: f32,
        is_compact: bool,
        is_playing: bool,
        is_loading: bool,
        pos: f64,
        dur: f64,
        progress: f32,
        primary_color: Hsla,
        cx: &mut Context<Self>,
    ) -> Div {
        let hero_img = self
            .hero_artwork_image
            .clone()
            .or_else(|| self.artwork_for(track).map(|a| a.image));
        let is_liked = self.liked_ids.contains(&track.id);
        let is_reposted = self.reposted_track_ids.contains(&track.id);
        let samples = self.waveform_samples(track.id, WAVEFORM_BARS);
        let idx = self.current_index.unwrap_or(0);
        let seek_cb = self.seek_callback(cx, track.clone(), self.queue.clone().into(), idx);
        let repeat_icon = match self.repeat_mode {
            RepeatMode::One => ICON_REPEAT_ONE,
            _ => ICON_REPEAT,
        };
        let repeat_active = self.repeat_mode != RepeatMode::Off;
        let effective_vol = if self.player.muted {
            0.0
        } else {
            self.player.volume
        };

        let display_cover = if is_playing {
            cover_size
        } else {
            (cover_size * 0.94).round()
        };
        let cover_shadow = vec![
            BoxShadow {
                color: rgba(0x000000d9).into(),
                offset: point(px(0.0), px(28.0)),
                blur_radius: px(64.0),
                spread_radius: px(-12.0),
                inset: false,
            },
            BoxShadow {
                color: Theme::with_alpha(primary_color, if is_playing { 0.34 } else { 0.16 }),
                offset: point(px(0.0), px(12.0)),
                blur_radius: px(46.0),
                spread_radius: px(-14.0),
                inset: false,
            },
        ];

        let artwork_el = if let Some(rendered) = hero_img {
            div()
                .w(px(display_cover))
                .h(px(display_cover))
                .flex_shrink_0()
                .rounded(px(20.0))
                .overflow_hidden()
                .border_1()
                .border_color(rgba(0xffffff26))
                .shadow(cover_shadow)
                .child(
                    img(rendered)
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .rounded(px(19.0)),
                )
                .into_any_element()
        } else {
            cover_art(None, track.id, display_cover, 20.0)
        };

        let t_title_open = track.clone();
        let t_like = track.clone();
        let t_repost = track.clone();
        let artist_id = track.user.id;
        let column_w = (cover_size + 28.0).clamp(300.0, 448.0);

        div()
            .w(px(column_w))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(if is_compact { 16.0 } else { 22.0 }))
            .child(
                div()
                    .w(px(cover_size))
                    .h(px(cover_size))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(artwork_el),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(if is_compact { 12.0 } else { 16.0 }))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .id("np-track-title")
                                            .text_size(px(if is_compact { 19.0 } else { 22.0 }))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgba(0xf7f8fcff))
                                            .truncate()
                                            .cursor_pointer()
                                            .hover(|s| s.text_color(Theme::sc_orange_bright()))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.close_now_playing();
                                                this.open_track_page(t_title_open.clone());
                                                cx.notify();
                                            }))
                                            .child(track.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .id("np-artist-name")
                                            .flex()
                                            .items_center()
                                            .gap(px(5.0))
                                            .min_w_0()
                                            .cursor_pointer()
                                            .text_size(px(if is_compact { 13.5 } else { 15.0 }))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgba(0xffffffa8))
                                            .hover(|s| s.text_color(rgba(0xffffffff)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if artist_id != 0 {
                                                    this.close_now_playing();
                                                    this.open_artist(artist_id);
                                                    cx.notify();
                                                }
                                            }))
                                            .child(
                                                div()
                                                    .truncate()
                                                    .child(if is_loading {
                                                        "Buffering stream...".to_string()
                                                    } else {
                                                        track.user.username.clone()
                                                    }),
                                            )
                                            .when(!is_loading && track.user.verified, |el| {
                                                el.child(verified_mark())
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(
                                        obsidian_icon_btn(
                                            "np-like-btn",
                                            if is_liked { "♥" } else { "♡" },
                                            is_liked,
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_like(&t_like);
                                            cx.notify();
                                        })),
                                    )
                                    .child(
                                        obsidian_icon_btn("np-repost-btn", "↻", is_reposted)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.toggle_repost_track(&t_repost);
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(mirrored_waveform(
                                "np-wf",
                                samples,
                                progress,
                                if is_compact { 30.0 } else { 36.0 },
                                2.0,
                                Some(seek_cb),
                            ))
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgba(0xffffff7a))
                                    .child(format_seconds(pos))
                                    .child(format_seconds(dur)),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(if is_compact { 12.0 } else { 18.0 }))
                            .child(
                                obsidian_svg_btn(
                                    "np-shuffle",
                                    ICON_SHUFFLE,
                                    17.0,
                                    self.shuffle,
                                )
                                .w(px(36.0))
                                .h(px(36.0))
                                .rounded_full()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.shuffle = !this.shuffle;
                                    this.show_toast(
                                        if this.shuffle {
                                            "Shuffle enabled"
                                        } else {
                                            "Shuffle disabled"
                                        },
                                        false,
                                    );
                                    cx.notify();
                                })),
                            )
                            .child(
                                obsidian_svg_btn("np-prev", ICON_PREV, 20.0, false)
                                    .w(px(42.0))
                                    .h(px(42.0))
                                    .rounded_full()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.play_prev();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                play_orb("np-play", is_playing, if is_compact { 52.0 } else { 58.0 })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_play_pause();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                obsidian_svg_btn("np-next", ICON_NEXT, 20.0, false)
                                    .w(px(42.0))
                                    .h(px(42.0))
                                    .rounded_full()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.play_next();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                obsidian_svg_btn(
                                    "np-repeat",
                                    repeat_icon,
                                    17.0,
                                    repeat_active,
                                )
                                .w(px(36.0))
                                .h(px(36.0))
                                .rounded_full()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.repeat_mode = this.repeat_mode.next();
                                    let msg = match this.repeat_mode {
                                        RepeatMode::Off => "Repeat off",
                                        RepeatMode::All => "Repeat queue",
                                        RepeatMode::One => "Repeat track",
                                    };
                                    this.show_toast(msg, false);
                                    cx.notify();
                                })),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .pt(px(2.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(10.0))
                            .child(
                                obsidian_icon_btn(
                                    "np-mute",
                                    if self.player.muted || effective_vol <= 0.01 {
                                        "×"
                                    } else {
                                        "♪"
                                    },
                                    self.player.muted,
                                )
                                .w(px(28.0))
                                .h(px(28.0))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.player.muted = !this.player.muted;
                                    this.audio.set_muted(this.player.muted);
                                    cx.notify();
                                })),
                            )
                            .child(
                                div()
                                    .w(px(156.0))
                                    .h(px(20.0))
                                    .flex()
                                    .items_center()
                                    .children((0..20).map(|i| {
                                        let ratio = (i as f32 + 1.0) / 20.0;
                                        let filled = ratio <= effective_vol + 0.025;
                                        div()
                                            .id(SharedString::from(format!("np-vol-{i}")))
                                            .flex_1()
                                            .h_full()
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _, _, cx| {
                                                    this.set_volume(ratio);
                                                    cx.notify();
                                                }),
                                            )
                                            .child(
                                                div()
                                                    .w_full()
                                                    .h(px(4.5))
                                                    .when(i == 0, |el| el.rounded_l_full())
                                                    .when(i == 19, |el| el.rounded_r_full())
                                                    .bg(if filled {
                                                        rgba(0xffffffe6)
                                                    } else {
                                                        rgba(0xffffff26)
                                                    }),
                                            )
                                    })),
                            ),
                    ),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_now_playing_lyrics(
        &self,
        track: &Track,
        state: &LyricsState,
        active_idx: Option<usize>,
        lyrics_offset_ms: i64,
        is_compact: bool,
        primary_color: Hsla,
        phase: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let search_bar = if self.lyrics_search_open {
            let focused = self.active_input == ActiveInput::LyricsSearch;
            let empty = self.lyrics_search_input.is_empty();
            let display = if empty {
                "Search artist & title on LRCLIB...".to_string()
            } else if focused {
                format!("{}|", self.lyrics_search_input)
            } else {
                self.lyrics_search_input.clone()
            };
            Some(
                div()
                    .w_full()
                    .pb(px(14.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .id("np-lyrics-search-input")
                            .flex_1()
                            .min_w_0()
                            .h(px(38.0))
                            .px(px(14.0))
                            .rounded_full()
                            .bg(rgba(0x0000005c))
                            .border_1()
                            .border_color(if focused {
                                Theme::with_alpha(primary_color, 0.85)
                            } else {
                                rgba(0xffffff24).into()
                            })
                            .flex()
                            .items_center()
                            .cursor_text()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.active_input = ActiveInput::LyricsSearch;
                                this.input_select_all = false;
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }))
                            .text_size(px(13.0))
                            .text_color(if empty {
                                rgba(0xffffff66).into()
                            } else {
                                Theme::text_primary()
                            })
                            .truncate()
                            .child(display),
                    )
                    .child(
                        obsidian_btn("np-lyrics-search-go", "Find").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.submit_lyrics_search();
                                cx.notify();
                            },
                        )),
                    ),
            )
        } else {
            None
        };

        let auto_scroll_paused = self
            .lyrics_auto_scroll_paused_until
            .is_some_and(|until| Instant::now() < until);

        let body = match state {
            LyricsState::Loading => self.render_lyrics_loading().into_any_element(),
            LyricsState::Loaded(data) if data.instrumental => self
                .render_lyrics_message(
                    "Instrumental",
                    "This track has no vocals.",
                    false,
                    track,
                    cx,
                )
                .into_any_element(),
            LyricsState::Loaded(data) if data.is_synced() => self
                .render_synced_lyrics(
                    track.id,
                    data,
                    active_idx,
                    lyrics_offset_ms,
                    is_compact,
                    primary_color,
                    auto_scroll_paused,
                    phase,
                    cx,
                )
                .into_any_element(),
            LyricsState::Loaded(data) => {
                self.render_plain_lyrics(data, is_compact).into_any_element()
            }
            LyricsState::NotFound => self
                .render_lyrics_message(
                    "No lyrics found",
                    "Try searching manually with the exact artist and song title.",
                    true,
                    track,
                    cx,
                )
                .into_any_element(),
            LyricsState::Error(err) => self
                .render_lyrics_message("Lyrics unavailable", err, true, track, cx)
                .into_any_element(),
        };

        let footer = match state {
            LyricsState::Loaded(data) if !data.instrumental => {
                let matched = match (
                    data.artist_name.trim(),
                    data.track_name.trim(),
                ) {
                    (a, t) if !a.is_empty() && !t.is_empty() => format!("{a} — {t} · "),
                    (_, t) if !t.is_empty() => format!("{t} · "),
                    _ => String::new(),
                };
                let tid = track.id;
                let offset_label = if lyrics_offset_ms == 0 {
                    "0.0s".to_string()
                } else {
                    format!("{:+.1}s", lyrics_offset_ms as f64 / 1000.0)
                };
                let nudge_btn = |id: &'static str, label: &'static str, delta: i64| {
                    div()
                        .id(id)
                        .h(px(22.0))
                        .min_w(px(22.0))
                        .px(px(6.0))
                        .rounded_full()
                        .bg(rgba(0xffffff12))
                        .border_1()
                        .border_color(rgba(0xffffff1e))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(0xffffffb8))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0xffffff24)).text_color(rgba(0xffffffff)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.adjust_lyrics_offset(tid, delta);
                            cx.notify();
                        }))
                        .child(label)
                };

                Some(
                    div()
                        .w_full()
                        .pt(px(8.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .text_size(px(11.5))
                        .text_color(rgba(0xffffff52))
                        .child(if data.is_synced() {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child("Sync")
                                .child(nudge_btn("np-sync-minus", "−", -250))
                                .child(
                                    div()
                                        .id("np-sync-reset")
                                        .h(px(22.0))
                                        .px(px(7.0))
                                        .rounded_full()
                                        .bg(if lyrics_offset_ms == 0 {
                                            rgba(0xffffff0a)
                                        } else {
                                            rgba(0xffffff22)
                                        })
                                        .flex()
                                        .items_center()
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(if lyrics_offset_ms == 0 {
                                            rgba(0xffffff7a)
                                        } else {
                                            rgba(0xffffffff)
                                        })
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgba(0xffffff2c)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.reset_lyrics_offset(tid);
                                            cx.notify();
                                        }))
                                        .child(offset_label),
                                )
                                .child(nudge_btn("np-sync-plus", "+", 250))
                                .into_any_element()
                        } else {
                            div().child("Plain lyrics (unsynced)").into_any_element()
                        })
                        .child(
                            div()
                                .truncate()
                                .child(format!("{matched}{}", data.source)),
                        ),
                )
            }
            _ => None,
        };

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .when_some(search_bar, |el, bar| el.child(bar))
            .child(div().relative().flex_1().min_h_0().w_full().child(body))
            .when_some(footer, |el, f| el.child(f))
    }

    #[allow(clippy::too_many_arguments)]
    fn render_synced_lyrics(
        &self,
        _track_id: u64,
        data: &TrackLyrics,
        active_idx: Option<usize>,
        lyrics_offset_ms: i64,
        is_compact: bool,
        primary_color: Hsla,
        auto_scroll_paused: bool,
        phase: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let line_font_size = if is_compact { 25.0 } else { 29.0 };
        let track_dur_sec = self.player.duration_sec.max(1.0);
        let is_intro = active_idx.is_none();

        let scroll_view = div()
            .id("np-lyrics-scroll")
            .track_scroll(&self.lyrics_scroll_handle)
            .size_full()
            .overflow_y_scroll()
            .pr(px(14.0))
            .on_scroll(cx.listener(|this, _, _, cx| {
                this.lyrics_auto_scroll_paused_until = Some(Instant::now() + AUTO_SCROLL_PAUSE);
                this.lyrics_current_scroll_y =
                    (-this.lyrics_scroll_handle.offset().y.as_f32()).max(0.0);
                this.lyrics_scroll_velocity = 0.0;
                cx.notify();
            }))
            .child(
                div()
                    .id(INTRO_SPACER_ID)
                    .w_full()
                    .h(px(if is_compact { 88.0 } else { 130.0 }))
                    .flex()
                    .items_end()
                    .pb(px(14.0))
                    .when(is_intro, |el| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(9.0))
                                .pl(px(12.0))
                                .children((0..3).map(|i| {
                                    let wave = (phase * 2.8 - i as f32 * 0.65).sin() * 0.5 + 0.5;
                                    let dot_alpha = 0.24 + 0.70 * wave;
                                    let lift = -2.5 * wave;
                                    div()
                                        .relative()
                                        .top(px(lift))
                                        .w(px(8.0))
                                        .h(px(8.0))
                                        .rounded_full()
                                        .bg(Hsla {
                                            h: 0.0,
                                            s: 0.0,
                                            l: 1.0,
                                            a: dot_alpha,
                                        })
                                })),
                        )
                    }),
            )
            .children(data.synced.iter().enumerate().map(|(i, line)| {
                let alpha = self
                    .lyrics_visual_alphas
                    .get(i)
                    .copied()
                    .unwrap_or_else(|| Self::target_line_alpha(active_idx, i))
                    .clamp(0.08, 1.0);
                let focus = ((alpha - 0.11) / 0.89).clamp(0.0, 1.0);
                let color = Hsla {
                    h: 0.0,
                    s: 0.0,
                    l: 1.0,
                    a: alpha,
                };
                let offset_y = (1.0 - focus) * 2.5;
                let target_sec = (line.time_ms as f64 - lyrics_offset_ms as f64) / 1000.0;
                let seek_target = target_sec.clamp(0.0, track_dur_sec);
                let line_id = SharedString::from(format!("lyric-line-{i}"));

                div()
                    .id(line_id.clone())
                    .group(line_id.clone())
                    .w_full()
                    .px(px(12.0))
                    .py(px(if is_compact { 9.0 } else { 11.0 }))
                    .rounded(px(12.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xffffff0f)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.lyrics_auto_scroll_paused_until = None;
                        this.lyrics_scroll_velocity = 0.0;
                        this.set_player_position_anchor(seek_target);
                        this.audio.seek_to(seek_target);
                        this.sync_media_controls(true);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .relative()
                            .top(px(offset_y))
                            .w_full()
                            .min_w_0()
                            .text_size(px(line_font_size))
                            .line_height(px(line_font_size * 1.24))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color)
                            .group_hover(line_id, |s| s.text_color(rgba(0xffffffff)))
                            .child(line.text.clone()),
                    )
            }))
            .child(div().w_full().h(px(if is_compact { 180.0 } else { 240.0 })));

        div()
            .relative()
            .size_full()
            .child(scroll_view)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(56.0))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgba(0x050507c4), 0.0),
                        linear_color_stop(rgba(0x05050700), 1.0),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(64.0))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgba(0x05050700), 0.0),
                        linear_color_stop(rgba(0x050507cc), 1.0),
                    )),
            )
            .when(auto_scroll_paused, |el| {
                el.child(
                    div()
                        .absolute()
                        .right(px(16.0))
                        .bottom(px(14.0))
                        .child(
                            div()
                                .id("np-follow-sync")
                                .h(px(30.0))
                                .px(px(12.0))
                                .rounded_full()
                                .bg(rgba(0x14141ce6))
                                .border_1()
                                .border_color(Theme::with_alpha(primary_color, 0.72))
                                .flex()
                                .items_center()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgba(0xffffffff))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgba(0x1f1f2cf2)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.lyrics_auto_scroll_paused_until = None;
                                    this.lyrics_last_active_idx = None;
                                    this.lyrics_scroll_velocity = 0.0;
                                    cx.notify();
                                }))
                                .child("Follow sync"),
                        ),
                )
            })
    }

    fn render_plain_lyrics(&self, data: &TrackLyrics, is_compact: bool) -> Div {
        let font_sz = if is_compact { 19.0 } else { 22.0 };
        div()
            .relative()
            .size_full()
            .child(
                div()
                    .id("np-plain-lyrics-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .pr(px(16.0))
                    .py(px(36.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .children(data.plain.iter().map(|line| {
                        if line.is_empty() {
                            div().h(px(12.0))
                        } else {
                            div()
                                .text_size(px(font_sz))
                                .line_height(px(font_sz * 1.4))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgba(0xffffffd4))
                                .child(line.clone())
                        }
                    }))
                    .child(div().h(px(64.0))),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(38.0))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgba(0x050507b8), 0.0),
                        linear_color_stop(rgba(0x05050700), 1.0),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(52.0))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgba(0x05050700), 0.0),
                        linear_color_stop(rgba(0x050507c4), 1.0),
                    )),
            )
    }

    fn render_lyrics_loading(&self) -> Div {
        let widths: [f32; 9] = [0.68, 0.54, 0.78, 0.44, 0.72, 0.62, 0.82, 0.50, 0.64];
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(22.0))
            .pl(px(14.0))
            .children(widths.into_iter().enumerate().map(|(i, w)| {
                let alpha = match i {
                    2 => 0.24,
                    1 | 3 => 0.14,
                    _ => 0.08,
                };
                div()
                    .w(gpui::relative(w))
                    .h(px(if i == 2 { 24.0 } else { 18.0 }))
                    .rounded_full()
                    .bg(Theme::with_alpha(rgba(0xffffffff).into(), alpha))
            }))
    }

    fn render_lyrics_message(
        &self,
        title: &'static str,
        body: &str,
        allow_retry: bool,
        track: &Track,
        cx: &mut Context<Self>,
    ) -> Div {
        let retry_track = track.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.0))
            .px(px(24.0))
            .child(
                div()
                    .text_size(px(26.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(0xffffffe0))
                    .child(title),
            )
            .child(
                div()
                    .max_w(px(380.0))
                    .text_center()
                    .text_size(px(14.0))
                    .text_color(rgba(0xffffff80))
                    .child(body.to_string()),
            )
            .when(allow_retry, |el| {
                el.child(
                    div()
                        .pt(px(6.0))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            obsidian_btn("np-lyrics-retry", "Retry").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.fetch_lyrics_for_track(&retry_track, true);
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            obsidian_btn("np-lyrics-manual", "Search manually").on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.lyrics_search_open = true;
                                    this.active_input = ActiveInput::LyricsSearch;
                                    this.input_select_all = false;
                                    this.focus_handle.focus(window, cx);
                                    cx.notify();
                                }),
                            ),
                        ),
                )
            })
    }
}
