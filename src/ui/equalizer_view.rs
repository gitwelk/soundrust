use crate::config::save_config;
use crate::models::{
    EQ_BAND_COUNT, EQ_FREQ_LABELS, EQ_MAX_DB, EQ_MIN_DB, EQ_PREAMP_MAX_DB, EQ_PREAMP_MIN_DB,
    EQ_PRESETS, EqualizerPreset, NavTab, format_db,
};
use crate::theme::Theme;
use crate::ui::app_view::SoundrustApp;
use crate::ui::components::{
    ICON_ARROW_LEFT, filter_pill, hairline_h, obsidian_btn, obsidian_switch, obsidian_well,
};
use gpui::{
    Bounds, Context, Corners, FontWeight, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    PathBuilder, Pixels, Point, SharedString, Styled, canvas, div, fill, linear_color_stop,
    linear_gradient, point, prelude::*, px, size, svg,
};
use std::time::{Duration, Instant};

const EQ_PLOT_HEIGHT: f32 = 248.0;
const EQ_PAD_Y: f32 = 22.0;
const EQ_AXIS_WIDTH: f32 = 34.0;
const EQ_DRAG_IPC_INTERVAL: Duration = Duration::from_millis(45);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EqDragTarget {
    Band(usize),
    Preamp,
}

fn gain_to_y(gain: f32, origin_y: f32, height: f32) -> f32 {
    let inner_h = (height - 2.0 * EQ_PAD_Y).max(1.0);
    let t = ((EQ_MAX_DB - gain) / (EQ_MAX_DB - EQ_MIN_DB)).clamp(0.0, 1.0);
    origin_y + EQ_PAD_Y + t * inner_h
}

fn y_to_gain(y: f32, bounds: Bounds<Pixels>) -> f32 {
    let origin_y = f32::from(bounds.origin.y);
    let height = f32::from(bounds.size.height);
    let inner_h = (height - 2.0 * EQ_PAD_Y).max(1.0);
    let t = ((y - (origin_y + EQ_PAD_Y)) / inner_h).clamp(0.0, 1.0);
    let raw = EQ_MAX_DB - t * (EQ_MAX_DB - EQ_MIN_DB);
    ((raw * 2.0).round() * 0.5).clamp(EQ_MIN_DB, EQ_MAX_DB)
}

fn x_to_preamp(x: f32, bounds: Bounds<Pixels>) -> f32 {
    let origin_x = f32::from(bounds.origin.x);
    let width = f32::from(bounds.size.width).max(1.0);
    let t = ((x - origin_x) / width).clamp(0.0, 1.0);
    let raw = EQ_PREAMP_MIN_DB + t * (EQ_PREAMP_MAX_DB - EQ_PREAMP_MIN_DB);
    ((raw * 2.0).round() * 0.5).clamp(EQ_PREAMP_MIN_DB, EQ_PREAMP_MAX_DB)
}

fn x_to_band(x: f32, bounds: Bounds<Pixels>) -> usize {
    let origin_x = f32::from(bounds.origin.x);
    let width = f32::from(bounds.size.width).max(1.0);
    let ratio = ((x - origin_x) / width).clamp(0.0, 0.9999);
    ((ratio * EQ_BAND_COUNT as f32) as usize).min(EQ_BAND_COUNT - 1)
}

fn compute_monotone_slopes(pts: &[Point<Pixels>]) -> Vec<f32> {
    let n = pts.len();
    if n < 2 {
        return vec![0.0; n];
    }
    let mut secants = Vec::with_capacity(n - 1);
    for i in 0..(n - 1) {
        let dx = (f32::from(pts[i + 1].x) - f32::from(pts[i].x)).max(1.0);
        let dy = f32::from(pts[i + 1].y) - f32::from(pts[i].y);
        secants.push(dy / dx);
    }
    let mut slopes = vec![0.0; n];
    slopes[0] = secants[0] * 0.35;
    slopes[n - 1] = secants[n - 2] * 0.35;
    for i in 1..(n - 1) {
        let m0 = secants[i - 1];
        let m1 = secants[i];
        if m0 * m1 <= 0.0 {
            slopes[i] = 0.0;
        } else {
            slopes[i] = 0.5 * (m0 + m1);
        }
    }
    for i in 0..(n - 1) {
        let m = secants[i];
        if m.abs() < 1e-5 {
            slopes[i] = 0.0;
            slopes[i + 1] = 0.0;
        } else {
            let a = slopes[i] / m;
            let b = slopes[i + 1] / m;
            let s = a * a + b * b;
            if s > 9.0 {
                let t = 3.0 / s.sqrt();
                slopes[i] = t * a * m;
                slopes[i + 1] = t * b * m;
            }
        }
    }
    slopes
}

fn append_smooth_curve(builder: &mut PathBuilder, pts: &[Point<Pixels>], slopes: &[f32]) {
    for i in 0..(pts.len().saturating_sub(1)) {
        let p0 = pts[i];
        let p1 = pts[i + 1];
        let dx = f32::from(p1.x) - f32::from(p0.x);
        let ctrl_dx = dx / 3.0;
        let ctrl_a = point(
            p0.x + px(ctrl_dx),
            p0.y + px(slopes[i] * ctrl_dx),
        );
        let ctrl_b = point(
            p1.x - px(ctrl_dx),
            p1.y - px(slopes[i + 1] * ctrl_dx),
        );
        builder.cubic_bezier_to(p1, ctrl_a, ctrl_b);
    }
}

impl SoundrustApp {
    pub(crate) fn apply_eq_live(&mut self, force: bool) {
        if force || self.eq_last_ipc_send.elapsed() >= EQ_DRAG_IPC_INTERVAL {
            self.audio.set_equalizer(self.config.equalizer.clone());
            self.eq_last_ipc_send = Instant::now();
        }
    }

    pub(crate) fn set_eq_enabled(&mut self, enabled: bool) {
        self.config.equalizer.enabled = enabled;
        self.apply_eq_live(true);
        let _ = save_config(&self.config);
    }

    pub(crate) fn apply_eq_preset(&mut self, preset: &EqualizerPreset) {
        self.config.equalizer.enabled = true;
        self.config.equalizer.apply_preset(preset);
        self.apply_eq_live(true);
        let _ = save_config(&self.config);
    }

    pub(crate) fn reset_eq(&mut self) {
        self.config.equalizer.reset();
        self.apply_eq_live(true);
        let _ = save_config(&self.config);
    }

    pub(crate) fn set_eq_band_gain(&mut self, index: usize, gain: f32, persist: bool) {
        if index >= EQ_BAND_COUNT {
            return;
        }
        let clamped = ((gain * 2.0).round() * 0.5).clamp(EQ_MIN_DB, EQ_MAX_DB);
        if !self.config.equalizer.enabled {
            self.config.equalizer.enabled = true;
        }
        self.config.equalizer.gains[index] = clamped;
        self.config.equalizer.sync_preset_id();
        self.apply_eq_live(persist);
        if persist {
            let _ = save_config(&self.config);
        }
    }

    pub(crate) fn set_eq_preamp(&mut self, preamp_db: f32, persist: bool) {
        let clamped = ((preamp_db * 2.0).round() * 0.5).clamp(EQ_PREAMP_MIN_DB, EQ_PREAMP_MAX_DB);
        self.config.equalizer.preamp_db = clamped;
        self.config.equalizer.sync_preset_id();
        self.apply_eq_live(persist);
        if persist {
            let _ = save_config(&self.config);
        }
    }

    pub(crate) fn handle_eq_drag_move(&mut self, pos: Point<Pixels>) -> bool {
        let Some(target) = self.eq_drag else {
            return false;
        };
        match target {
            EqDragTarget::Band(idx) => {
                let bounds = self.eq_canvas_bounds.get();
                if f32::from(bounds.size.height) > 0.0 {
                    let gain = y_to_gain(f32::from(pos.y), bounds);
                    if (gain - self.config.equalizer.gains[idx]).abs() >= 0.05 {
                        self.set_eq_band_gain(idx, gain, false);
                        return true;
                    }
                }
            }
            EqDragTarget::Preamp => {
                let bounds = self.eq_preamp_bounds.get();
                if f32::from(bounds.size.width) > 0.0 {
                    let preamp = x_to_preamp(f32::from(pos.x), bounds);
                    if (preamp - self.config.equalizer.preamp_db).abs() >= 0.05 {
                        self.set_eq_preamp(preamp, false);
                        return true;
                    }
                }
            }
        }
        false
    }

    pub(crate) fn finish_eq_drag(&mut self) -> bool {
        if self.eq_drag.take().is_some() {
            self.apply_eq_live(true);
            let _ = save_config(&self.config);
            return true;
        }
        false
    }

    pub(crate) fn render_equalizer_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let eq = self.config.equalizer.clone();
        let active_preset = eq.matching_preset().map(|p| p.id);
        let is_custom = active_preset.is_none();
        let has_boost = eq.enabled && eq.has_boost();
        let is_flat = eq.is_flat();
        let active_drag_band = match self.eq_drag {
            Some(EqDragTarget::Band(i)) => Some(i),
            _ => None,
        };
        let preamp_dragging = self.eq_drag == Some(EqDragTarget::Preamp);

        div()
            .w_full()
            .max_w(px(860.0))
            .flex()
            .flex_col()
            .gap(px(22.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
                            .id("eq-back-settings")
                            .self_start()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(px(13.0))
                            .text_color(Theme::text_secondary())
                            .cursor_pointer()
                            .hover(|s| s.text_color(Theme::text_primary()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.navigate_to(NavTab::Settings, None, true);
                                cx.notify();
                            }))
                            .child(
                                svg()
                                    .data(ICON_ARROW_LEFT)
                                    .w(px(14.0))
                                    .h(px(14.0))
                                    .text_color(Theme::text_secondary()),
                            )
                            .child("Settings"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .justify_between()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_size(px(28.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(Theme::text_primary())
                                            .child("Equalizer"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .text_color(Theme::text_secondary())
                                            .child(
                                                "Fine-tune frequency response in real time. Double-click any band to reset it to 0 dB.",
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(12.0))
                                    .flex_shrink_0()
                                    .child(
                                        obsidian_btn("eq-reset-btn", "Reset")
                                            .opacity(if is_flat { 0.48 } else { 1.0 })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.reset_eq();
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(if eq.enabled {
                                                        Theme::text_primary()
                                                    } else {
                                                        Theme::text_muted()
                                                    })
                                                    .child(if eq.enabled { "On" } else { "Off" }),
                                            )
                                            .child(obsidian_switch("eq-enable-switch", eq.enabled).on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    let next = !this.config.equalizer.enabled;
                                                    this.set_eq_enabled(next);
                                                    cx.notify();
                                                }),
                                            )),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .rounded(px(16.0))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(Theme::bg_slab_top(), 0.0),
                        linear_color_stop(Theme::bg_slab_bot(), 1.0),
                    ))
                    .border_1()
                    .border_color(Theme::hairline_strong())
                    .shadow(Theme::shadow_slab())
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(16.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(6.0))
                                    .children(EQ_PRESETS.iter().map(|preset| {
                                        let is_selected = active_preset == Some(preset.id);
                                        let p = *preset;
                                        filter_pill(
                                            SharedString::from(format!("eq-preset-{}", preset.id)),
                                            preset.label,
                                            is_selected,
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.apply_eq_preset(&p);
                                            cx.notify();
                                        }))
                                    })),
                            )
                            .when(is_custom, |el| {
                                el.child(
                                    div()
                                        .flex_shrink_0()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(Theme::sc_orange_bright())
                                        .child("Custom"),
                                )
                            }),
                    )
                    .child(hairline_h())
                    .child(self.render_eq_stage(&eq, active_drag_band, cx))
                    .child(hairline_h())
                    .child(self.render_eq_preamp_bar(&eq, has_boost, preamp_dragging, cx)),
            )
    }

    fn render_eq_stage(
        &mut self,
        eq: &crate::models::EqualizerConfig,
        active_drag_band: Option<usize>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let gains = eq.gains;
        let enabled = eq.enabled;
        let bounds_cell = self.eq_canvas_bounds.clone();
        let bounds_for_down = self.eq_canvas_bounds.clone();
        let bounds_for_right = self.eq_canvas_bounds.clone();

        let eq_canvas = canvas(
            |bounds, _, _| bounds,
            move |bounds: Bounds<Pixels>, _, window, _| {
                bounds_cell.set(bounds);
                let origin_x = f32::from(bounds.origin.x);
                let origin_y = f32::from(bounds.origin.y);
                let width = f32::from(bounds.size.width);
                let height = f32::from(bounds.size.height);
                if width <= 1.0 || height <= 1.0 {
                    return;
                }

                let zero_y = gain_to_y(0.0, origin_y, height);
                for level in [12.0f32, 6.0, 0.0, -6.0, -12.0] {
                    let y = gain_to_y(level, origin_y, height);
                    let is_zero = level.abs() < 0.01;
                    let mut grid = PathBuilder::stroke(px(if is_zero { 1.2 } else { 1.0 }));
                    if !is_zero {
                        grid = grid.dash_array(&[px(4.0), px(5.0)]);
                    }
                    grid.move_to(point(px(origin_x), px(y)));
                    grid.line_to(point(px(origin_x + width), px(y)));
                    if let Ok(path) = grid.build() {
                        let color = if is_zero {
                            Theme::with_alpha(Theme::text_primary(), 0.20)
                        } else {
                            Theme::with_alpha(Theme::text_primary(), 0.07)
                        };
                        window.paint_path(path, color);
                    }
                }

                let col_w = width / EQ_BAND_COUNT as f32;
                let mut band_pts: Vec<Point<Pixels>> = Vec::with_capacity(EQ_BAND_COUNT);
                for (i, &gain) in gains.iter().enumerate() {
                    let x = origin_x + (i as f32 + 0.5) * col_w;
                    let y = gain_to_y(gain, origin_y, height);
                    band_pts.push(point(px(x), px(y)));
                }

                let mut curve_pts = Vec::with_capacity(EQ_BAND_COUNT + 2);
                curve_pts.push(point(px(origin_x), band_pts[0].y));
                curve_pts.extend_from_slice(&band_pts);
                curve_pts.push(point(
                    px(origin_x + width),
                    band_pts[EQ_BAND_COUNT - 1].y,
                ));
                let slopes = compute_monotone_slopes(&curve_pts);

                let accent = if enabled {
                    Theme::sc_orange()
                } else {
                    Theme::text_muted()
                };
                let accent_bright = if enabled {
                    Theme::sc_orange_bright()
                } else {
                    Theme::text_secondary()
                };

                let mut fill_path = PathBuilder::fill();
                fill_path.move_to(point(px(origin_x), px(origin_y + height)));
                fill_path.line_to(curve_pts[0]);
                append_smooth_curve(&mut fill_path, &curve_pts, &slopes);
                fill_path.line_to(point(px(origin_x + width), px(origin_y + height)));
                fill_path.close();
                if let Ok(path) = fill_path.build() {
                    let fill_top = Theme::with_alpha(accent, if enabled { 0.24 } else { 0.08 });
                    let fill_bot = Theme::with_alpha(accent, 0.0);
                    window.paint_path(
                        path,
                        linear_gradient(
                            180.0,
                            linear_color_stop(fill_top, 0.0),
                            linear_color_stop(fill_bot, 1.0),
                        ),
                    );
                }

                let rail_top = gain_to_y(EQ_MAX_DB, origin_y, height);
                let rail_bot = gain_to_y(EQ_MIN_DB, origin_y, height);
                let rail_h = (rail_bot - rail_top).max(1.0);
                for (i, pt) in band_pts.iter().enumerate() {
                    let bx = f32::from(pt.x);
                    let by = f32::from(pt.y);
                    let is_drag = active_drag_band == Some(i);

                    window.paint_quad(
                        fill(
                            Bounds::new(point(px(bx - 1.5), px(rail_top)), size(px(3.0), px(rail_h))),
                            Theme::with_alpha(
                                Theme::text_primary(),
                                if is_drag { 0.14 } else { 0.065 },
                            ),
                        )
                        .corner_radii(Corners::all(px(1.5))),
                    );

                    let seg_top = by.min(zero_y);
                    let seg_h = (by - zero_y).abs();
                    if seg_h > 0.5 {
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    point(px(bx - 1.5), px(seg_top)),
                                    size(px(3.0), px(seg_h)),
                                ),
                                if enabled {
                                    Theme::with_alpha(accent_bright, if is_drag { 0.95 } else { 0.72 })
                                } else {
                                    Theme::with_alpha(Theme::text_muted(), 0.45)
                                },
                            )
                            .corner_radii(Corners::all(px(1.5))),
                        );
                    }
                }

                if enabled {
                    let mut glow = PathBuilder::stroke(px(7.5));
                    glow.move_to(curve_pts[0]);
                    append_smooth_curve(&mut glow, &curve_pts, &slopes);
                    if let Ok(path) = glow.build() {
                        window.paint_path(path, Theme::with_alpha(Theme::sc_orange(), 0.16));
                    }
                }

                let mut stroke = PathBuilder::stroke(px(2.4));
                stroke.move_to(curve_pts[0]);
                append_smooth_curve(&mut stroke, &curve_pts, &slopes);
                if let Ok(path) = stroke.build() {
                    window.paint_path(
                        path,
                        if enabled {
                            Theme::sc_orange_bright()
                        } else {
                            Theme::with_alpha(Theme::text_muted(), 0.7)
                        },
                    );
                }

                for (i, pt) in band_pts.iter().enumerate() {
                    let bx = f32::from(pt.x);
                    let by = f32::from(pt.y);
                    let is_drag = active_drag_band == Some(i);
                    let is_moved = gains[i].abs() >= 0.05;

                    if enabled && (is_drag || is_moved) {
                        let halo_r = if is_drag { 16.0 } else { 12.0 };
                        let halo_alpha = if is_drag { 0.34 } else { 0.16 };
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    point(px(bx - halo_r), px(by - halo_r)),
                                    size(px(halo_r * 2.0), px(halo_r * 2.0)),
                                ),
                                Theme::with_alpha(Theme::sc_orange(), halo_alpha),
                            )
                            .corner_radii(Corners::all(px(halo_r))),
                        );
                    }

                    let outer_r = if is_drag { 9.5 } else { 8.0 };
                    window.paint_quad(
                        fill(
                            Bounds::new(
                                point(px(bx - outer_r), px(by - outer_r)),
                                size(px(outer_r * 2.0), px(outer_r * 2.0)),
                            ),
                            if is_drag && enabled {
                                Theme::text_primary()
                            } else if enabled {
                                accent_bright
                            } else {
                                Theme::hairline_prism()
                            },
                        )
                        .corner_radii(Corners::all(px(outer_r))),
                    );

                    let mid_r = outer_r - 2.0;
                    window.paint_quad(
                        fill(
                            Bounds::new(
                                point(px(bx - mid_r), px(by - mid_r)),
                                size(px(mid_r * 2.0), px(mid_r * 2.0)),
                            ),
                            Theme::bg_well(),
                        )
                        .corner_radii(Corners::all(px(mid_r))),
                    );

                    let core_r = if is_drag { 3.5 } else { 2.8 };
                    window.paint_quad(
                        fill(
                            Bounds::new(
                                point(px(bx - core_r), px(by - core_r)),
                                size(px(core_r * 2.0), px(core_r * 2.0)),
                            ),
                            if enabled {
                                if is_drag {
                                    Theme::sc_orange_bright()
                                } else if is_moved {
                                    Theme::sc_orange()
                                } else {
                                    Theme::text_secondary()
                                }
                            } else {
                                Theme::text_muted()
                            },
                        )
                        .corner_radii(Corners::all(px(core_r))),
                    );
                }
            },
        )
        .size_full();

        let axis_labels = [
            ("+12", 12.0f32),
            ("+6", 6.0),
            ("0", 0.0),
            ("-6", -6.0),
            ("-12", -12.0),
        ];

        div()
            .px(px(20.0))
            .pt(px(20.0))
            .pb(px(18.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                obsidian_well()
                    .w_full()
                    .rounded(px(12.0))
                    .py(px(4.0))
                    .pr(px(12.0))
                    .pl(px(10.0))
                    .flex()
                    .items_stretch()
                    .child(
                        div()
                            .relative()
                            .w(px(EQ_AXIS_WIDTH))
                            .h(px(EQ_PLOT_HEIGHT))
                            .flex_shrink_0()
                            .children(axis_labels.into_iter().map(|(label, val)| {
                                let y = gain_to_y(val, 0.0, EQ_PLOT_HEIGHT) - 7.0;
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .top(px(y))
                                    .pr(px(8.0))
                                    .flex()
                                    .justify_end()
                                    .text_size(px(11.0))
                                    .font_weight(if val == 0.0 {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if val == 0.0 {
                                        Theme::text_secondary()
                                    } else {
                                        Theme::text_muted()
                                    })
                                    .child(label)
                            })),
                    )
                    .child(
                        div()
                            .id("eq-stage-canvas")
                            .flex_1()
                            .min_w_0()
                            .h(px(EQ_PLOT_HEIGHT))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    let bounds = bounds_for_down.get();
                                    if f32::from(bounds.size.width) <= 0.0 {
                                        return;
                                    }
                                    let band = x_to_band(f32::from(event.position.x), bounds);
                                    if event.click_count >= 2 {
                                        this.eq_drag = None;
                                        this.set_eq_band_gain(band, 0.0, true);
                                    } else {
                                        let gain = y_to_gain(f32::from(event.position.y), bounds);
                                        this.eq_drag = Some(EqDragTarget::Band(band));
                                        this.set_eq_band_gain(band, gain, false);
                                    }
                                    cx.notify();
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    let bounds = bounds_for_right.get();
                                    if f32::from(bounds.size.width) <= 0.0 {
                                        return;
                                    }
                                    let band = x_to_band(f32::from(event.position.x), bounds);
                                    this.set_eq_band_gain(band, 0.0, true);
                                    cx.notify();
                                }),
                            )
                            .child(eq_canvas),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .pl(px(10.0 + EQ_AXIS_WIDTH))
                    .pr(px(12.0))
                    .flex()
                    .items_center()
                    .children((0..EQ_BAND_COUNT).map(|i| {
                        let g = gains[i];
                        let is_drag = active_drag_band == Some(i);
                        let is_active = enabled && g.abs() >= 0.05;
                        div()
                            .id(SharedString::from(format!("eq-band-label-{i}")))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(2.0))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    if event.click_count >= 2 {
                                        this.set_eq_band_gain(i, 0.0, true);
                                        cx.notify();
                                    }
                                }),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(if is_drag || is_active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if is_drag {
                                        Theme::text_primary()
                                    } else if is_active {
                                        Theme::sc_orange_bright()
                                    } else {
                                        Theme::text_muted()
                                    })
                                    .child(format_db(g)),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(if is_drag {
                                        Theme::text_primary()
                                    } else {
                                        Theme::text_secondary()
                                    })
                                    .child(EQ_FREQ_LABELS[i]),
                            )
                    })),
            )
    }

    fn render_eq_preamp_bar(
        &mut self,
        eq: &crate::models::EqualizerConfig,
        has_boost: bool,
        dragging: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let preamp = eq.preamp_db;
        let enabled = eq.enabled;
        let bounds_cell = self.eq_preamp_bounds.clone();
        let bounds_for_down = self.eq_preamp_bounds.clone();
        let recommended = eq.recommended_preamp();
        let auto_active = enabled && !eq.is_flat() && (preamp - recommended).abs() < 0.05;

        let preamp_canvas = canvas(
            |bounds, _, _| bounds,
            move |bounds: Bounds<Pixels>, _, window, _| {
                bounds_cell.set(bounds);
                let origin_x = f32::from(bounds.origin.x);
                let width = f32::from(bounds.size.width);
                let cy = f32::from(bounds.center().y);
                if width <= 1.0 {
                    return;
                }

                let track_h = 6.0;
                window.paint_quad(
                    fill(
                        Bounds::new(
                            point(px(origin_x), px(cy - track_h * 0.5)),
                            size(px(width), px(track_h)),
                        ),
                        Theme::bg_well(),
                    )
                    .corner_radii(Corners::all(px(3.0))),
                );

                let span = EQ_PREAMP_MAX_DB - EQ_PREAMP_MIN_DB;
                let zero_t = (0.0 - EQ_PREAMP_MIN_DB) / span;
                let val_t = ((preamp - EQ_PREAMP_MIN_DB) / span).clamp(0.0, 1.0);
                let zero_x = origin_x + zero_t * width;
                let knob_x = origin_x + val_t * width;

                let fill_left = knob_x.min(zero_x);
                let fill_w = (knob_x - zero_x).abs();
                if fill_w > 0.5 {
                    window.paint_quad(
                        fill(
                            Bounds::new(
                                point(px(fill_left), px(cy - track_h * 0.5)),
                                size(px(fill_w), px(track_h)),
                            ),
                            if enabled {
                                Theme::sc_orange()
                            } else {
                                Theme::text_muted()
                            },
                        )
                        .corner_radii(Corners::all(px(3.0))),
                    );
                }

                window.paint_quad(
                    fill(
                        Bounds::new(point(px(zero_x - 1.0), px(cy - 6.0)), size(px(2.0), px(12.0))),
                        Theme::with_alpha(Theme::text_primary(), 0.28),
                    )
                    .corner_radii(Corners::all(px(1.0))),
                );

                let r = if dragging { 8.5 } else { 7.5 };
                window.paint_quad(
                    fill(
                        Bounds::new(point(px(knob_x - r), px(cy - r)), size(px(r * 2.0), px(r * 2.0))),
                        if dragging && enabled {
                            Theme::text_primary()
                        } else if enabled {
                            Theme::sc_orange_bright()
                        } else {
                            Theme::hairline_prism()
                        },
                    )
                    .corner_radii(Corners::all(px(r))),
                );
                let inner_r = r - 2.0;
                window.paint_quad(
                    fill(
                        Bounds::new(
                            point(px(knob_x - inner_r), px(cy - inner_r)),
                            size(px(inner_r * 2.0), px(inner_r * 2.0)),
                        ),
                        Theme::bg_well(),
                    )
                    .corner_radii(Corners::all(px(inner_r))),
                );
                window.paint_quad(
                    fill(
                        Bounds::new(
                            point(px(knob_x - 2.5), px(cy - 2.5)),
                            size(px(5.0), px(5.0)),
                        ),
                        if enabled {
                            Theme::sc_orange()
                        } else {
                            Theme::text_muted()
                        },
                    )
                    .corner_radii(Corners::all(px(2.5))),
                );
            },
        )
        .size_full();

        div()
            .px(px(20.0))
            .py(px(16.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(20.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_shrink_0()
                            .w(px(62.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(Theme::text_primary())
                                    .child("Preamp"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(if enabled && preamp.abs() >= 0.05 {
                                        Theme::sc_orange_bright()
                                    } else {
                                        Theme::text_muted()
                                    })
                                    .child(format!("{} dB", format_db(preamp))),
                            ),
                    )
                    .child(
                        div()
                            .id("eq-preamp-slider")
                            .flex_1()
                            .max_w(px(260.0))
                            .h(px(28.0))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    let bounds = bounds_for_down.get();
                                    if f32::from(bounds.size.width) <= 0.0 {
                                        return;
                                    }
                                    if event.click_count >= 2 {
                                        this.eq_drag = None;
                                        this.set_eq_preamp(0.0, true);
                                    } else {
                                        let next = x_to_preamp(f32::from(event.position.x), bounds);
                                        this.eq_drag = Some(EqDragTarget::Preamp);
                                        this.set_eq_preamp(next, false);
                                    }
                                    cx.notify();
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|this, _, _, cx| {
                                    this.set_eq_preamp(0.0, true);
                                    cx.notify();
                                }),
                            )
                            .child(preamp_canvas),
                    )
                    .child(
                        filter_pill("eq-preamp-auto", "Auto headroom", auto_active).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let target = this.config.equalizer.recommended_preamp();
                                this.set_eq_preamp(target, true);
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .child(
                        div()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded_full()
                            .bg(if has_boost {
                                Theme::success()
                            } else {
                                Theme::text_muted()
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(Theme::text_muted())
                            .child(if has_boost {
                                "Soft limiter active"
                            } else if enabled {
                                "Direct path"
                            } else {
                                "Bypassed"
                            }),
                    ),
            )
    }
}
