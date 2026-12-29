#!/usr/bin/env python3
from __future__ import annotations

import math
from pathlib import Path

import cairo
import numpy as np
from PIL import Image, ImageFilter

SIZE = 1024
CENTER = SIZE / 2.0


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

    grad = cairo.LinearGradient(90, 80, 935, 945)
    grad.add_color_stop_rgb(0.00, 0.96, 0.39, 0.11)
    grad.add_color_stop_rgb(0.36, 0.80, 0.35, 0.16)
    grad.add_color_stop_rgb(0.66, 0.42, 0.41, 0.45)
    grad.add_color_stop_rgb(1.00, 0.25, 0.27, 0.32)
    ctx.set_source(grad)
    ctx.paint()

    return cairo_to_pil(surf)


def build_gear_silhouette() -> list[tuple[float, float]]:
    n_teeth = 10
    step = 2.0 * math.pi / n_teeth
    offset = step * 0.5

    r_tip = 342.0
    r_outer = 276.0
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


def compute_wave_points() -> list[tuple[float, float]]:
    pts: list[tuple[float, float]] = []
    x_min, x_max = 176.0, 848.0
    n_samples = 280
    for i in range(n_samples):
        u = i / (n_samples - 1)
        x = x_min + u * (x_max - x_min)
        s = (u - 0.5) * 2.0
        env = math.exp(-3.4 * s * s)
        y = CENTER - (
            122.0 * math.sin(s * 2.15 * math.pi + 0.18)
            + 34.0 * math.sin(s * 4.30 * math.pi - 0.25)
        ) * env
        pts.append((x, y))
    return pts


def render_gear_layer(wave_pts: list[tuple[float, float]]) -> tuple[Image.Image, Image.Image]:
    silhouette = build_gear_silhouette()
    r_inner = 190.0

    # Cut a clean negative-space channel along the wave path so the wave integrates into the gear.
    mask_surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, SIZE, SIZE)
    mctx = cairo.Context(mask_surf)
    mctx.set_antialias(cairo.ANTIALIAS_BEST)

    trace_rounded_polygon(mctx, silhouette, radius=13.0)
    mctx.set_source_rgba(1, 1, 1, 1)
    mctx.fill()

    mctx.set_operator(cairo.OPERATOR_CLEAR)
    mctx.arc(CENTER, CENTER, r_inner, 0, 2.0 * math.pi)
    mctx.fill()

    mctx.new_path()
    mctx.move_to(*wave_pts[0])
    for pt in wave_pts[1:]:
        mctx.line_to(*pt)
    mctx.set_line_width(72.0)
    mctx.set_line_cap(cairo.LINE_CAP_ROUND)
    mctx.set_line_join(cairo.LINE_JOIN_ROUND)
    mctx.stroke()

    gear_mask = cairo_to_pil(mask_surf).split()[3]

    surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, SIZE, SIZE)
    ctx = cairo.Context(surf)
    ctx.set_antialias(cairo.ANTIALIAS_BEST)

    base_grad = cairo.LinearGradient(190, 180, 840, 850)
    base_grad.add_color_stop_rgb(0.0, 0.14, 0.15, 0.19)
    base_grad.add_color_stop_rgb(0.55, 0.11, 0.12, 0.15)
    base_grad.add_color_stop_rgb(1.0, 0.08, 0.09, 0.12)
    ctx.set_source(base_grad)
    ctx.paint()

    # Subtle obsidian-like sleek diagonal highlight across the matte dark gear.
    sheen = cairo.LinearGradient(220, 140, 680, 660)
    sheen.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.08)
    sheen.add_color_stop_rgba(0.48, 1.0, 1.0, 1.0, 0.02)
    sheen.add_color_stop_rgba(0.50, 0.0, 0.0, 0.0, 0.0)
    sheen.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.0)
    ctx.set_source(sheen)
    ctx.paint()

    # Minimalist two-tone vector rust patina along the upper-left and lower-left oxidized zones.
    rust_blobs_dark = [
        (292, 275, 118, 86, -0.52),
        (225, 370, 74, 52, -0.95),
        (422, 222, 86, 54, -0.18),
        (272, 688, 72, 46, 0.62),
    ]
    for cx, cy, rx, ry, rot in rust_blobs_dark:
        ctx.save()
        ctx.translate(cx, cy)
        ctx.rotate(rot)
        ctx.scale(rx, ry)
        ctx.arc(0, 0, 1.0, 0, 2.0 * math.pi)
        ctx.restore()
        ctx.set_source_rgba(0.56, 0.19, 0.06, 0.92)
        ctx.fill()

    rust_blobs_mid = [
        (276, 260, 82, 54, -0.55),
        (214, 355, 48, 32, -0.90),
        (408, 212, 54, 34, -0.20),
        (258, 678, 44, 28, 0.65),
        (355, 296, 36, 24, -0.35),
    ]
    for cx, cy, rx, ry, rot in rust_blobs_mid:
        ctx.save()
        ctx.translate(cx, cy)
        ctx.rotate(rot)
        ctx.scale(rx, ry)
        ctx.arc(0, 0, 1.0, 0, 2.0 * math.pi)
        ctx.restore()
        ctx.set_source_rgba(0.76, 0.29, 0.09, 0.90)
        ctx.fill()

    rust_accents = [
        (264, 246, 36, 22, -0.50),
        (398, 204, 26, 15, -0.15),
        (206, 348, 20, 13, -0.85),
        (248, 672, 18, 11, 0.65),
        (322, 318, 14, 10, -0.30),
        (465, 242, 12, 9, 0.10),
    ]
    for cx, cy, rx, ry, rot in rust_accents:
        ctx.save()
        ctx.translate(cx, cy)
        ctx.rotate(rot)
        ctx.scale(rx, ry)
        ctx.arc(0, 0, 1.0, 0, 2.0 * math.pi)
        ctx.restore()
        ctx.set_source_rgba(0.89, 0.42, 0.14, 0.85)
        ctx.fill()

    rust_pits = [
        (294, 284, 9.0),
        (316, 262, 6.5),
        (244, 326, 7.5),
        (382, 232, 6.0),
        (430, 228, 5.5),
        (274, 694, 6.0),
        (228, 378, 5.0),
    ]
    for px, py, pr in rust_pits:
        ctx.arc(px, py, pr, 0, 2.0 * math.pi)
        ctx.set_source_rgba(0.28, 0.08, 0.03, 0.72)
        ctx.fill()

    gear_img = cairo_to_pil(surf)
    gear_img.putalpha(gear_mask)

    # Clean 2px inner specular rim around the gear silhouette for crisp definition.
    rim_surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, SIZE, SIZE)
    rctx = cairo.Context(rim_surf)
    rctx.set_antialias(cairo.ANTIALIAS_BEST)

    rim_grad = cairo.LinearGradient(200, 180, 820, 840)
    rim_grad.add_color_stop_rgba(0.0, 1.0, 0.78, 0.62, 0.34)
    rim_grad.add_color_stop_rgba(0.5, 0.90, 0.88, 0.92, 0.14)
    rim_grad.add_color_stop_rgba(1.0, 0.80, 0.84, 0.92, 0.24)
    trace_rounded_polygon(rctx, silhouette, radius=13.0)
    rctx.set_line_width(2.2)
    rctx.set_source(rim_grad)
    rctx.stroke()

    rctx.arc(CENTER, CENTER, r_inner, 0, 2.0 * math.pi)
    rctx.set_line_width(2.0)
    rctx.set_source_rgba(1.0, 1.0, 1.0, 0.14)
    rctx.stroke()

    rim_img = cairo_to_pil(rim_surf)
    rim_a = Image.fromarray(
        ((np.array(rim_img.split()[3], dtype=np.float32) * np.array(gear_mask, dtype=np.float32)) / 255.0).astype(np.uint8)
    )
    rim_img.putalpha(rim_a)
    gear_img = Image.alpha_composite(gear_img, rim_img)

    shadow = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    shadow.paste((10, 10, 14, 255), (0, 12), gear_mask.point(lambda p: int(p * 0.34)))
    shadow = shadow.filter(ImageFilter.GaussianBlur(18))

    return gear_img, shadow


def render_wave_layer(wave_pts: list[tuple[float, float]]) -> Image.Image:
    surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, SIZE, SIZE)
    ctx = cairo.Context(surf)
    ctx.set_antialias(cairo.ANTIALIAS_BEST)

    ctx.new_path()
    ctx.move_to(*wave_pts[0])
    for pt in wave_pts[1:]:
        ctx.line_to(*pt)

    wave_grad = cairo.LinearGradient(176, CENTER, 848, CENTER)
    wave_grad.add_color_stop_rgb(0.0, 1.00, 0.96, 0.93)
    wave_grad.add_color_stop_rgb(0.5, 0.98, 0.98, 0.99)
    wave_grad.add_color_stop_rgb(1.0, 0.90, 0.92, 0.96)

    ctx.set_line_width(34.0)
    ctx.set_line_cap(cairo.LINE_CAP_ROUND)
    ctx.set_line_join(cairo.LINE_JOIN_ROUND)
    ctx.set_source(wave_grad)
    ctx.stroke()

    wave_img = cairo_to_pil(surf)

    wave_alpha = wave_img.split()[3]
    sh = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    sh.paste((12, 10, 14, 255), (0, 10), wave_alpha.point(lambda p: int(p * 0.28)))
    sh = sh.filter(ImageFilter.GaussianBlur(14))

    return Image.alpha_composite(sh, wave_img)


def render_frame(squircle_pts: list[tuple[float, float]]) -> Image.Image:
    surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, SIZE, SIZE)
    ctx = cairo.Context(surf)
    ctx.set_antialias(cairo.ANTIALIAS_BEST)

    border_grad = cairo.LinearGradient(90, 80, 935, 945)
    border_grad.add_color_stop_rgba(0.0, 1.0, 0.86, 0.74, 0.42)
    border_grad.add_color_stop_rgba(0.5, 1.0, 1.0, 1.0, 0.14)
    border_grad.add_color_stop_rgba(1.0, 0.82, 0.86, 0.94, 0.26)
    trace_polygon(ctx, squircle_pts)
    ctx.set_line_width(3.0)
    ctx.set_source(border_grad)
    ctx.stroke()

    return cairo_to_pil(surf)


def build_icon() -> Image.Image:
    squircle_pts = squircle_points(CENTER, CENTER, half_size=448.0, power=4.6)
    sq_mask = make_squircle_mask(half_size=448.0, power=4.6)
    wave_pts = compute_wave_points()

    canvas = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))

    outer_sh = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    outer_sh.paste((0, 0, 0, 255), (0, 10), sq_mask.point(lambda p: int(p * 0.30)))
    outer_sh = outer_sh.filter(ImageFilter.GaussianBlur(18))
    canvas = Image.alpha_composite(canvas, outer_sh)

    bg = render_background(squircle_pts)
    gear_img, gear_shadow = render_gear_layer(wave_pts)
    wave_img = render_wave_layer(wave_pts)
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
