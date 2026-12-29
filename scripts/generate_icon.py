#!/usr/bin/env python3
from __future__ import annotations

import math
from pathlib import Path

import cairo
import numpy as np
from PIL import Image, ImageFilter

SIZE = 1024
CENTER = SIZE / 2.0


def smoothstep(edge0: float, edge1: float, x: np.ndarray) -> np.ndarray:
    t = np.clip((x - edge0) / (edge1 - edge0), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def value_noise_2d(h: int, w: int, grid_size: int, seed: int) -> np.ndarray:
    rng = np.random.default_rng(seed)
    grid = rng.random((grid_size + 2, grid_size + 2), dtype=np.float32)

    ys = np.linspace(0.0, grid_size, h, endpoint=False, dtype=np.float32)
    xs = np.linspace(0.0, grid_size, w, endpoint=False, dtype=np.float32)
    y0 = np.floor(ys).astype(np.int32)
    x0 = np.floor(xs).astype(np.int32)
    fy = ys - y0
    fx = xs - x0

    u = fy * fy * (3.0 - 2.0 * fy)
    v = fx * fx * (3.0 - 2.0 * fx)

    g00 = grid[np.ix_(y0, x0)]
    g01 = grid[np.ix_(y0, x0 + 1)]
    g10 = grid[np.ix_(y0 + 1, x0)]
    g11 = grid[np.ix_(y0 + 1, x0 + 1)]

    top = g00 * (1.0 - v[None, :]) + g01 * v[None, :]
    bot = g10 * (1.0 - v[None, :]) + g11 * v[None, :]
    return top * (1.0 - u[:, None]) + bot * u[:, None]


def fbm_noise(h: int, w: int, octaves: list[tuple[int, float]], seed: int = 42) -> np.ndarray:
    acc = np.zeros((h, w), dtype=np.float32)
    total_w = 0.0
    for idx, (freq, amp) in enumerate(octaves):
        acc += amp * value_noise_2d(h, w, freq, seed + idx * 131)
        total_w += amp
    return acc / total_w


def cairo_to_pil(surface: cairo.ImageSurface) -> Image.Image:
    w, h = surface.get_width(), surface.get_height()
    buf = np.frombuffer(surface.get_data(), dtype=np.uint8).reshape((h, w, 4)).copy()
    rgba = np.empty_like(buf)
    rgba[..., 0] = buf[..., 2]
    rgba[..., 1] = buf[..., 1]
    rgba[..., 2] = buf[..., 0]
    rgba[..., 3] = buf[..., 3]

    alpha = rgba[..., 3].astype(np.float32) / 255.0
    mask = alpha > 0
    for c in range(3):
        ch = rgba[..., c].astype(np.float32)
        ch[mask] = np.clip(ch[mask] / alpha[mask], 0.0, 255.0)
        rgba[..., c] = ch.astype(np.uint8)
    return Image.fromarray(rgba, mode="RGBA")


def squircle_points(cx: float, cy: float, half_size: float, power: float = 4.6, steps: int = 360) -> list[tuple[float, float]]:
    pts = []
    inv_p = 2.0 / power
    for i in range(steps):
        theta = 2.0 * math.pi * i / steps
        ct, st = math.cos(theta), math.sin(theta)
        x = cx + half_size * math.copysign(abs(ct) ** inv_p, ct)
        y = cy + half_size * math.copysign(abs(st) ** inv_p, st)
        pts.append((x, y))
    return pts


def trace_polygon(ctx: cairo.Context, pts: list[tuple[float, float]]) -> None:
    ctx.new_path()
    ctx.move_to(pts[0][0], pts[0][1])
    for x, y in pts[1:]:
        ctx.line_to(x, y)
    ctx.close_path()


def trace_rounded_polygon(ctx: cairo.Context, pts: list[tuple[float, float]], radius: float) -> None:
    n = len(pts)
    ctx.new_path()
    for i in range(n):
        p_prev = pts[(i - 1) % n]
        p_curr = pts[i]
        p_next = pts[(i + 1) % n]

        v1x, v1y = p_prev[0] - p_curr[0], p_prev[1] - p_curr[1]
        v2x, v2y = p_next[0] - p_curr[0], p_next[1] - p_curr[1]
        d1 = math.hypot(v1x, v1y)
        d2 = math.hypot(v2x, v2y)
        r = min(radius, d1 * 0.42, d2 * 0.42)

        a = (p_curr[0] + v1x / d1 * r, p_curr[1] + v1y / d1 * r)
        b = (p_curr[0] + v2x / d2 * r, p_curr[1] + v2y / d2 * r)

        if i == 0:
            ctx.move_to(*a)
        else:
            ctx.line_to(*a)
        ctx.curve_to(p_curr[0], p_curr[1], p_curr[0], p_curr[1], b[0], b[1])
    ctx.close_path()


def polar(r: float, angle: float) -> tuple[float, float]:
    return (CENTER + r * math.cos(angle), CENTER + r * math.sin(angle))


def make_squircle_mask(half_size: float = 448.0, power: float = 4.6) -> Image.Image:
    surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, SIZE, SIZE)
    ctx = cairo.Context(surf)
    ctx.set_antialias(cairo.ANTIALIAS_BEST)
    trace_polygon(ctx, squircle_points(CENTER, CENTER, half_size, power))
    ctx.set_source_rgba(1.0, 1.0, 1.0, 1.0)
    ctx.fill()
    return cairo_to_pil(surf).split()[3]


def render_background(squircle_pts: list[tuple[float, float]]) -> Image.Image:
    surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, SIZE, SIZE)
    ctx = cairo.Context(surf)
    ctx.set_antialias(cairo.ANTIALIAS_BEST)

    trace_polygon(ctx, squircle_pts)
    ctx.clip()

    grad = cairo.LinearGradient(95, 85, 930, 940)
    grad.add_color_stop_rgb(0.00, 0.14, 0.06, 0.03)
    grad.add_color_stop_rgb(0.35, 0.06, 0.04, 0.04)
    grad.add_color_stop_rgb(0.70, 0.03, 0.03, 0.04)
    grad.add_color_stop_rgb(1.00, 0.02, 0.02, 0.03)
    ctx.set_source(grad)
    ctx.paint()

    warm_tl = cairo.RadialGradient(170, 150, 20, 240, 220, 620)
    warm_tl.add_color_stop_rgba(0.0, 0.92, 0.34, 0.08, 0.34)
    warm_tl.add_color_stop_rgba(0.45, 0.65, 0.20, 0.05, 0.12)
    warm_tl.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.0)
    ctx.set_source(warm_tl)
    ctx.paint()

    core_glow = cairo.RadialGradient(CENTER - 60, CENTER - 40, 10, CENTER, CENTER, 310)
    core_glow.add_color_stop_rgba(0.0, 0.96, 0.38, 0.10, 0.20)
    core_glow.add_color_stop_rgba(0.6, 0.55, 0.18, 0.05, 0.06)
    core_glow.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.0)
    ctx.set_source(core_glow)
    ctx.paint()

    return cairo_to_pil(surf)


def build_gear_silhouette() -> list[tuple[float, float]]:
    n_teeth = 10
    step = 2.0 * math.pi / n_teeth
    offset = -math.pi * 0.5

    r_tip = 344.0
    r_outer = 278.0
    half_base = step * 0.255
    half_tip = step * 0.155

    pts: list[tuple[float, float]] = []
    for i in range(n_teeth):
        a = offset + i * step
        pts.append(polar(r_outer, a - half_base))
        pts.append(polar(r_tip, a - half_tip))
        pts.append(polar(r_tip, a + half_tip))
        pts.append(polar(r_outer, a + half_base))
    return pts


def render_gear_layer() -> tuple[Image.Image, Image.Image]:
    silhouette = build_gear_silhouette()
    r_inner = 198.0

    mask_surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, SIZE, SIZE)
    mctx = cairo.Context(mask_surf)
    mctx.set_antialias(cairo.ANTIALIAS_BEST)

    trace_rounded_polygon(mctx, silhouette, radius=13.0)
    mctx.set_source_rgba(1, 1, 1, 1)
    mctx.fill()

    mctx.set_operator(cairo.OPERATOR_CLEAR)
    mctx.arc(CENTER, CENTER, r_inner, 0, 2.0 * math.pi)
    mctx.fill()

    gear_mask = cairo_to_pil(mask_surf).split()[3]

    surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, SIZE, SIZE)
    ctx = cairo.Context(surf)
    ctx.set_antialias(cairo.ANTIALIAS_BEST)

    base_grad = cairo.LinearGradient(180, 170, 845, 855)
    base_grad.add_color_stop_rgb(0.0, 0.20, 0.19, 0.22)
    base_grad.add_color_stop_rgb(0.55, 0.14, 0.14, 0.17)
    base_grad.add_color_stop_rgb(1.0, 0.09, 0.10, 0.13)
    ctx.set_source(base_grad)
    ctx.paint()

    sheen = cairo.LinearGradient(210, 150, 680, 640)
    sheen.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.07)
    sheen.add_color_stop_rgba(0.48, 1.0, 1.0, 1.0, 0.015)
    sheen.add_color_stop_rgba(0.50, 0.0, 0.0, 0.0, 0.0)
    sheen.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.0)
    ctx.set_source(sheen)
    ctx.paint()

    gear_base = cairo_to_pil(surf)

    # Apply a restrained, flat-matte oxidized rust patina along the upper-left metal edge.
    arr = np.array(gear_base, dtype=np.float32) / 255.0
    mask_np = np.array(gear_mask, dtype=np.float32) / 255.0

    yy, xx = np.mgrid[0:SIZE, 0:SIZE].astype(np.float32)
    dx = (xx - CENTER) / 345.0
    dy = (yy - CENTER) / 345.0
    rad = np.sqrt(dx * dx + dy * dy)

    n_shape = fbm_noise(SIZE, SIZE, [(5, 0.55), (12, 0.30), (26, 0.15)], seed=73)
    n_grain = fbm_noise(SIZE, SIZE, [(42, 0.50), (96, 0.35), (190, 0.15)], seed=197)

    tl_bias = smoothstep(0.32, -0.68, dx * 0.78 + dy * 0.62)
    edge_bias = smoothstep(0.68, 0.98, rad) * 0.28 + smoothstep(0.66, 0.58, rad) * 0.16
    rust_field = 0.50 * n_shape + 0.18 * n_grain + 0.44 * tl_bias + edge_bias

    # Crisp matte rust patch + delicate stippled transition boundary (no 3D bumpiness).
    rust_core = smoothstep(0.76, 0.86, rust_field) * mask_np
    rust_speckle = smoothstep(0.64, 0.75, n_grain) * smoothstep(0.66, 0.79, rust_field) * mask_np
    rust_alpha = np.clip(rust_core * 0.88 + rust_speckle * 0.42, 0.0, 0.90)

    c_dark_oxide = np.array([0.36, 0.11, 0.04], dtype=np.float32)
    c_rust = np.array([0.58, 0.20, 0.06], dtype=np.float32)
    c_warm = np.array([0.74, 0.30, 0.09], dtype=np.float32)

    tone = smoothstep(0.30, 0.75, n_grain * 0.55 + n_shape * 0.45)
    warm_hi = smoothstep(0.58, 0.88, tl_bias * 0.6 + n_grain * 0.4)
    rust_rgb = c_dark_oxide[None, None, :] * (1.0 - tone[..., None]) + c_rust[None, None, :] * tone[..., None]
    rust_rgb = rust_rgb * (1.0 - 0.38 * warm_hi[..., None]) + c_warm[None, None, :] * (0.38 * warm_hi[..., None])

    out_rgb = arr[..., :3] * (1.0 - rust_alpha[..., None]) + rust_rgb * rust_alpha[..., None]
    out_rgba = np.zeros((SIZE, SIZE, 4), dtype=np.uint8)
    out_rgba[..., :3] = (np.clip(out_rgb, 0.0, 1.0) * 255.0).astype(np.uint8)
    out_rgba[..., 3] = (mask_np * 255.0).astype(np.uint8)
    gear_img = Image.fromarray(out_rgba, mode="RGBA")

    rim_surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, SIZE, SIZE)
    rctx = cairo.Context(rim_surf)
    rctx.set_antialias(cairo.ANTIALIAS_BEST)

    rim_grad = cairo.LinearGradient(200, 180, 825, 845)
    rim_grad.add_color_stop_rgba(0.0, 1.0, 0.66, 0.40, 0.56)
    rim_grad.add_color_stop_rgba(0.5, 0.85, 0.85, 0.90, 0.18)
    rim_grad.add_color_stop_rgba(1.0, 0.72, 0.76, 0.86, 0.30)
    trace_rounded_polygon(rctx, silhouette, radius=13.0)
    rctx.set_line_width(2.4)
    rctx.set_source(rim_grad)
    rctx.stroke()

    rctx.arc(CENTER, CENTER, r_inner, 0, 2.0 * math.pi)
    rctx.set_line_width(2.2)
    rctx.set_source_rgba(1.0, 0.78, 0.62, 0.22)
    rctx.stroke()

    rim_img = cairo_to_pil(rim_surf)
    rim_a = Image.fromarray(
        ((np.array(rim_img.split()[3], dtype=np.float32) * np.array(gear_mask, dtype=np.float32)) / 255.0).astype(np.uint8)
    )
    rim_img.putalpha(rim_a)
    gear_img = Image.alpha_composite(gear_img, rim_img)

    shadow = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    shadow.paste((8, 9, 13, 255), (0, 12), gear_mask.point(lambda p: int(p * 0.30)))
    shadow = shadow.filter(ImageFilter.GaussianBlur(18))

    return gear_img, shadow


def draw_pill(ctx: cairo.Context, cx: float, cy: float, width: float, height: float) -> None:
    r = width * 0.5
    half_h = max(0.0, height * 0.5 - r)
    ctx.new_path()
    ctx.arc(cx, cy - half_h, r, math.pi, 0.0)
    ctx.arc(cx, cy + half_h, r, 0.0, math.pi)
    ctx.close_path()


def render_soundwave_bars() -> Image.Image:
    surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, SIZE, SIZE)
    ctx = cairo.Context(surf)
    ctx.set_antialias(cairo.ANTIALIAS_BEST)

    bar_heights = [0.28, 0.56, 0.88, 1.00, 0.72, 0.48, 0.26]
    n = len(bar_heights)
    bar_w = 24.0
    spacing = 42.0
    total_w = (n - 1) * spacing
    start_x = CENTER - total_w * 0.5
    max_h = 236.0

    for i, h_frac in enumerate(bar_heights):
        cx = start_x + i * spacing
        h = max(bar_w, h_frac * max_h)
        draw_pill(ctx, cx, CENTER, bar_w, h)

        t = i / (n - 1)
        g = cairo.LinearGradient(cx, CENTER - h * 0.5, cx, CENTER + h * 0.5)
        if t <= 0.55:
            g.add_color_stop_rgb(0.0, 1.00, 0.99, 0.97)
            g.add_color_stop_rgb(1.0, 0.97, 0.94, 0.91)
        else:
            g.add_color_stop_rgb(0.0, 0.93, 0.95, 0.98)
            g.add_color_stop_rgb(1.0, 0.83, 0.86, 0.91)
        ctx.set_source(g)
        ctx.fill()

    bars_img = cairo_to_pil(surf)
    bars_alpha = bars_img.split()[3]

    sh = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    sh.paste((10, 10, 14, 255), (0, 8), bars_alpha.point(lambda p: int(p * 0.24)))
    sh = sh.filter(ImageFilter.GaussianBlur(12))

    return Image.alpha_composite(sh, bars_img)


def render_frame(squircle_pts: list[tuple[float, float]]) -> Image.Image:
    surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, SIZE, SIZE)
    ctx = cairo.Context(surf)
    ctx.set_antialias(cairo.ANTIALIAS_BEST)

    border_grad = cairo.LinearGradient(95, 85, 930, 940)
    border_grad.add_color_stop_rgba(0.0, 1.0, 0.52, 0.22, 0.42)
    border_grad.add_color_stop_rgba(0.45, 0.85, 0.44, 0.24, 0.14)
    border_grad.add_color_stop_rgba(1.0, 0.62, 0.66, 0.74, 0.20)
    trace_polygon(ctx, squircle_pts)
    ctx.set_line_width(3.0)
    ctx.set_source(border_grad)
    ctx.stroke()

    return cairo_to_pil(surf)


def build_icon() -> Image.Image:
    squircle_pts = squircle_points(CENTER, CENTER, half_size=448.0, power=4.6)
    sq_mask = make_squircle_mask(half_size=448.0, power=4.6)

    canvas = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))

    outer_sh = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    outer_sh.paste((0, 0, 0, 255), (0, 10), sq_mask.point(lambda p: int(p * 0.28)))
    outer_sh = outer_sh.filter(ImageFilter.GaussianBlur(18))
    canvas = Image.alpha_composite(canvas, outer_sh)

    bg = render_background(squircle_pts)
    gear_img, gear_shadow = render_gear_layer()
    wave_img = render_soundwave_bars()
    frame = render_frame(squircle_pts)

    inner = bg
    inner = Image.alpha_composite(inner, gear_shadow)
    inner = Image.alpha_composite(inner, gear_img)
    inner = Image.alpha_composite(inner, wave_img)

    inner_a = inner.split()[3]
    clipped_a = Image.fromarray(
        ((np.array(inner_a, dtype=np.float32) * np.array(sq_mask, dtype=np.float32)) / 255.0).astype(np.uint8)
    )
    inner.putalpha(clipped_a)

    canvas = Image.alpha_composite(canvas, inner)
    canvas = Image.alpha_composite(canvas, frame)
    return canvas


def main() -> None:
    out_dir = Path(__file__).resolve().parent.parent / "assets" / "icons"
    out_dir.mkdir(parents=True, exist_ok=True)

    icon = build_icon()
    icon.save(out_dir / "soundrust-icon.png", "PNG")

    for px in (512, 256, 128):
        icon.resize((px, px), Image.Resampling.LANCZOS).save(out_dir / f"soundrust-icon-{px}.png", "PNG")

    icon.save(
        out_dir / "soundrust.ico",
        format="ICO",
        sizes=[(16, 16), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    )
    print(f"Generated icons in {out_dir}")


if __name__ == "__main__":
    main()
