use crate::theme::Theme;
use gpui::{
    App, Bounds, BoxShadow, Corners, CursorStyle, Decorations, Div, MouseButton, ParentElement,
    PathBuilder, Pixels, ResizeEdge, Styled, Tiling, Window, WindowButton, WindowButtonLayout,
    canvas, div, point, prelude::*, px, rgba,
};

#[cfg(target_os = "linux")]
pub const CLIENT_SHADOW_INSET: f32 = 10.0;
#[cfg(target_os = "linux")]
pub const WINDOW_CORNER_RADIUS: f32 = 12.0;

pub fn configure_window_chrome(window: &mut Window) {
    #[cfg(target_os = "linux")]
    if matches!(window.window_decorations(), Decorations::Client { .. }) {
        window.set_client_inset(px(CLIENT_SHADOW_INSET));
        window.set_client_corner_radii(Corners::all(px(WINDOW_CORNER_RADIUS)));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = window;
}

pub fn client_tiling(window: &Window) -> Option<Tiling> {
    #[cfg(target_os = "linux")]
    {
        match window.window_decorations() {
            Decorations::Client { tiling } => Some(tiling),
            Decorations::Server => None,
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = window;
        None
    }
}

pub fn block_window_drag(el: Div) -> Div {
    el.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
}

pub fn apply_window_drag(el: Div, enabled: bool) -> Div {
    if !enabled {
        return el;
    }
    el.on_mouse_down(MouseButton::Left, |event, window, _| {
        if event.click_count == 2 {
            window.zoom_window();
        } else {
            window.start_window_move();
        }
    })
    .on_mouse_down(MouseButton::Right, |event, window, _| {
        window.show_window_menu(event.position);
    })
}

pub fn render_window_controls(window: &Window, cx: &App) -> (Option<Div>, Option<Div>) {
    let layout = resolve_button_layout(cx);
    let supported = window.window_controls();
    let is_maximized = window.is_maximized() || window.is_fullscreen();

    let left = render_button_group(&layout.left, supported, is_maximized, true);
    let right = render_button_group(&layout.right, supported, is_maximized, false);
    (left, right)
}

fn resolve_button_layout(cx: &App) -> WindowButtonLayout {
    if let Some(layout) = cx.button_layout() {
        let has_any = layout.left.iter().any(Option::is_some)
            || layout.right.iter().any(Option::is_some);
        if has_any {
            return layout;
        }
    }
    WindowButtonLayout {
        left: [None; 3],
        right: [
            Some(WindowButton::Minimize),
            Some(WindowButton::Maximize),
            Some(WindowButton::Close),
        ],
    }
}

fn render_button_group(
    buttons: &[Option<WindowButton>; 3],
    supported: gpui::WindowControls,
    is_maximized: bool,
    is_left_side: bool,
) -> Option<Div> {
    let mut items = Vec::new();
    for button in buttons.iter().flatten() {
        match button {
            WindowButton::Minimize if supported.minimize => items.push(*button),
            WindowButton::Maximize if supported.maximize => items.push(*button),
            WindowButton::Close => items.push(*button),
            _ => {}
        }
    }
    if items.is_empty() {
        return None;
    }

    let mut group = block_window_drag(div().flex().items_center().gap(px(2.0)).flex_shrink_0());
    if !is_left_side {
        group = group.pl(px(4.0));
    }
    for button in items {
        group = group.child(render_control_button(button, is_maximized));
    }
    Some(group)
}

fn render_control_button(button: WindowButton, is_maximized: bool) -> impl IntoElement {
    let is_close = matches!(button, WindowButton::Close);
    let id = match button {
        WindowButton::Minimize => "win-btn-minimize",
        WindowButton::Maximize => "win-btn-maximize",
        WindowButton::Close => "win-btn-close",
    };

    div()
        .id(id)
        .w(px(34.0))
        .h(px(28.0))
        .flex_shrink_0()
        .rounded(px(7.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .opacity(0.76)
        .hover(move |s| {
            let hover_bg = if is_close {
                Theme::danger()
            } else {
                Theme::bg_hover()
            };
            s.opacity(1.0).bg(hover_bg)
        })
        .active(move |s| {
            let active_bg = if is_close {
                rgba(0xe11d48ff).into()
            } else {
                Theme::hairline_strong()
            };
            s.opacity(1.0).bg(active_bg)
        })
        .on_click(move |_, window, cx| match button {
            WindowButton::Minimize => window.minimize_window(),
            WindowButton::Maximize => window.zoom_window(),
            WindowButton::Close => crate::handle_window_close_button(window, cx),
        })
        .child(render_control_icon(button, is_maximized))
}

fn render_control_icon(button: WindowButton, is_maximized: bool) -> impl IntoElement {
    let color = Theme::text_primary();
    let stroke_w = px(1.25);

    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            let cx = bounds.center().x;
            let cy = bounds.center().y;
            let half = px(5.0);

            match button {
                WindowButton::Minimize => {
                    let mut p = PathBuilder::stroke(stroke_w);
                    p.move_to(point(cx - half, cy));
                    p.line_to(point(cx + half, cy));
                    if let Ok(path) = p.build() {
                        window.paint_path(path, color);
                    }
                }
                WindowButton::Maximize if !is_maximized => {
                    let x0 = cx - half;
                    let y0 = cy - half;
                    let x1 = cx + half;
                    let y1 = cy + half;
                    let mut p = PathBuilder::stroke(stroke_w);
                    p.move_to(point(x0, y0));
                    p.line_to(point(x1, y0));
                    p.line_to(point(x1, y1));
                    p.line_to(point(x0, y1));
                    p.line_to(point(x0, y0));
                    p.line_to(point(x1, y0));
                    if let Ok(path) = p.build() {
                        window.paint_path(path, color);
                    }
                }
                WindowButton::Maximize => {
                    let s = px(4.0);
                    let off = px(2.0);
                    let mut front = PathBuilder::stroke(stroke_w);
                    let fx0 = cx - s - px(1.0);
                    let fy0 = cy - s + px(1.0);
                    let fx1 = fx0 + s * 2.0;
                    let fy1 = fy0 + s * 2.0;
                    front.move_to(point(fx0, fy0));
                    front.line_to(point(fx1, fy0));
                    front.line_to(point(fx1, fy1));
                    front.line_to(point(fx0, fy1));
                    front.line_to(point(fx0, fy0));
                    front.line_to(point(fx1, fy0));
                    if let Ok(path) = front.build() {
                        window.paint_path(path, color);
                    }

                    let mut back = PathBuilder::stroke(stroke_w);
                    let bx0 = fx0 + off;
                    let by0 = fy0 - off;
                    let bx1 = fx1 + off;
                    let by1 = fy1 - off;
                    back.move_to(point(bx0, fy0));
                    back.line_to(point(bx0, by0));
                    back.line_to(point(bx1, by0));
                    back.line_to(point(bx1, by1));
                    back.line_to(point(fx1, by1));
                    if let Ok(path) = back.build() {
                        window.paint_path(path, color);
                    }
                }
                WindowButton::Close => {
                    let mut p1 = PathBuilder::stroke(stroke_w);
                    p1.move_to(point(cx - half, cy - half));
                    p1.line_to(point(cx + half, cy + half));
                    if let Ok(path) = p1.build() {
                        window.paint_path(path, color);
                    }
                    let mut p2 = PathBuilder::stroke(stroke_w);
                    p2.move_to(point(cx + half, cy - half));
                    p2.line_to(point(cx - half, cy + half));
                    if let Ok(path) = p2.build() {
                        window.paint_path(path, color);
                    }
                }
            }
        },
    )
    .w(px(14.0))
    .h(px(14.0))
}

#[cfg(target_os = "linux")]
pub fn wrap_with_window_frame(content: impl IntoElement, window: &mut Window, tiling: Tiling) -> Div {
    let inset = px(CLIENT_SHADOW_INSET);
    let r = px(WINDOW_CORNER_RADIUS);
    let radii = Corners {
        top_left: if tiling.top || tiling.left { px(0.0) } else { r },
        top_right: if tiling.top || tiling.right { px(0.0) } else { r },
        bottom_right: if tiling.bottom || tiling.right { px(0.0) } else { r },
        bottom_left: if tiling.bottom || tiling.left { px(0.0) } else { r },
    };
    window.set_client_corner_radii(radii);

    let pt = if tiling.top { px(0.0) } else { inset };
    let pr = if tiling.right { px(0.0) } else { inset };
    let pb = if tiling.bottom { px(0.0) } else { inset };
    let pl = if tiling.left { px(0.0) } else { inset };
    let any_floating = !tiling.top || !tiling.right || !tiling.bottom || !tiling.left;

    let mut frame = div()
        .size_full()
        .rounded_tl(radii.top_left)
        .rounded_tr(radii.top_right)
        .rounded_br(radii.bottom_right)
        .rounded_bl(radii.bottom_left)
        .border_color(rgba(0xffffff1f))
        .overflow_hidden()
        .child(content);

    if !tiling.top {
        frame = frame.border_t_1();
    }
    if !tiling.right {
        frame = frame.border_r_1();
    }
    if !tiling.bottom {
        frame = frame.border_b_1();
    }
    if !tiling.left {
        frame = frame.border_l_1();
    }
    if any_floating {
        frame = frame.shadow(vec![BoxShadow {
            color: rgba(0x000000b8).into(),
            offset: point(px(0.0), px(1.0)),
            blur_radius: px(8.0),
            spread_radius: px(0.0),
            inset: false,
        }]);
    }

    let mut wrapper = div()
        .relative()
        .size_full()
        .pt(pt)
        .pr(pr)
        .pb(pb)
        .pl(pl)
        .child(frame);

    if window.is_resizable() && !window.is_maximized() && !window.is_fullscreen() {
        let edge_thick = px(CLIENT_SHADOW_INSET + 2.0);
        let corner_sz = px(CLIENT_SHADOW_INSET + 8.0);

        if !tiling.top {
            wrapper = wrapper.child(resize_edge_handle(
                div()
                    .absolute()
                    .top_0()
                    .left(corner_sz)
                    .right(corner_sz)
                    .h(edge_thick),
                ResizeEdge::Top,
                CursorStyle::ResizeUpDown,
            ));
        }
        if !tiling.bottom {
            wrapper = wrapper.child(resize_edge_handle(
                div()
                    .absolute()
                    .bottom_0()
                    .left(corner_sz)
                    .right(corner_sz)
                    .h(edge_thick),
                ResizeEdge::Bottom,
                CursorStyle::ResizeUpDown,
            ));
        }
        if !tiling.left {
            wrapper = wrapper.child(resize_edge_handle(
                div()
                    .absolute()
                    .left_0()
                    .top(corner_sz)
                    .bottom(corner_sz)
                    .w(edge_thick),
                ResizeEdge::Left,
                CursorStyle::ResizeLeftRight,
            ));
        }
        if !tiling.right {
            wrapper = wrapper.child(resize_edge_handle(
                div()
                    .absolute()
                    .right_0()
                    .top(corner_sz)
                    .bottom(corner_sz)
                    .w(edge_thick),
                ResizeEdge::Right,
                CursorStyle::ResizeLeftRight,
            ));
        }
        if !tiling.top && !tiling.left {
            wrapper = wrapper.child(resize_edge_handle(
                div().absolute().top_0().left_0().w(corner_sz).h(corner_sz),
                ResizeEdge::TopLeft,
                CursorStyle::ResizeUpLeftDownRight,
            ));
        }
        if !tiling.top && !tiling.right {
            wrapper = wrapper.child(resize_edge_handle(
                div().absolute().top_0().right_0().w(corner_sz).h(corner_sz),
                ResizeEdge::TopRight,
                CursorStyle::ResizeUpRightDownLeft,
            ));
        }
        if !tiling.bottom && !tiling.left {
            wrapper = wrapper.child(resize_edge_handle(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w(corner_sz)
                    .h(corner_sz),
                ResizeEdge::BottomLeft,
                CursorStyle::ResizeUpRightDownLeft,
            ));
        }
        if !tiling.bottom && !tiling.right {
            wrapper = wrapper.child(resize_edge_handle(
                div()
                    .absolute()
                    .bottom_0()
                    .right_0()
                    .w(corner_sz)
                    .h(corner_sz),
                ResizeEdge::BottomRight,
                CursorStyle::ResizeUpLeftDownRight,
            ));
        }
    }

    wrapper
}

#[cfg(target_os = "linux")]
fn resize_edge_handle(el: Div, edge: ResizeEdge, cursor: CursorStyle) -> Div {
    el.cursor(cursor)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.start_window_resize(edge);
            cx.stop_propagation();
        })
}
