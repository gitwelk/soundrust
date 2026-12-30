use gpui::{BoxShadow, Hsla, point, px, rgba};

pub struct Theme;

impl Theme {
    pub fn bg_void() -> Hsla {
        rgba(0x070709ff).into()
    }

    pub fn bg_rail() -> Hsla {
        rgba(0x0b0b0fff).into()
    }

    pub fn bg_canvas() -> Hsla {
        rgba(0x0f0f14ff).into()
    }

    pub fn bg_well() -> Hsla {
        rgba(0x09090dff).into()
    }

    pub fn bg_slab_top() -> Hsla {
        rgba(0x171720ff).into()
    }

    pub fn bg_slab_bot() -> Hsla {
        rgba(0x111117ff).into()
    }

    pub fn bg_prism_top() -> Hsla {
        rgba(0x1f1f2bff).into()
    }

    pub fn bg_prism_bot() -> Hsla {
        rgba(0x15151dff).into()
    }

    pub fn bg_hover() -> Hsla {
        rgba(0x15151eff).into()
    }

    pub fn bg_row_active_top() -> Hsla {
        rgba(0x1c1c26ff).into()
    }

    pub fn bg_row_active_bot() -> Hsla {
        rgba(0x14141cff).into()
    }

    pub fn hairline() -> Hsla {
        rgba(0x1d1d26ff).into()
    }

    pub fn hairline_strong() -> Hsla {
        rgba(0x2c2c38ff).into()
    }

    pub fn hairline_prism() -> Hsla {
        rgba(0x343444ff).into()
    }

    pub fn specular_edge() -> Hsla {
        rgba(0xffffff24).into()
    }

    pub fn specular_strong() -> Hsla {
        rgba(0xffffff3d).into()
    }

    pub fn text_primary() -> Hsla {
        rgba(0xf3f4f8ff).into()
    }

    pub fn text_secondary() -> Hsla {
        rgba(0xa1a6b8ff).into()
    }

    pub fn text_muted() -> Hsla {
        rgba(0x7b8094ff).into()
    }

    pub fn sc_orange() -> Hsla {
        rgba(0xff5500ff).into()
    }

    pub fn sc_orange_bright() -> Hsla {
        rgba(0xff7726ff).into()
    }

    pub fn sc_orange_deep() -> Hsla {
        rgba(0xd94100ff).into()
    }

    pub fn active_tint_bg() -> Hsla {
        rgba(0x1b1615ff).into()
    }

    pub fn active_tint_border() -> Hsla {
        rgba(0x3f2318ff).into()
    }

    pub fn wave_unplayed() -> Hsla {
        rgba(0x3e3e4dff).into()
    }

    pub fn wave_unplayed_reflect() -> Hsla {
        rgba(0x23232dff).into()
    }

    pub fn skeleton_surface() -> Hsla {
        rgba(0x22222eff).into()
    }

    pub fn skeleton_bar() -> Hsla {
        rgba(0x2a2a39ff).into()
    }

    pub fn skeleton_reflect() -> Hsla {
        rgba(0x1b1b24ff).into()
    }

    pub fn success() -> Hsla {
        rgba(0x10b981ff).into()
    }

    pub fn danger() -> Hsla {
        rgba(0xf43f5eff).into()
    }

    pub fn shadow_slab() -> Vec<BoxShadow> {
        vec![
            BoxShadow {
                color: rgba(0x000000e6).into(),
                offset: point(px(0.0), px(18.0)),
                blur_radius: px(40.0),
                spread_radius: px(-16.0),
                inset: false,
            },
            BoxShadow {
                color: Self::specular_edge(),
                offset: point(px(0.0), px(1.0)),
                blur_radius: px(0.0),
                spread_radius: px(0.0),
                inset: true,
            },
            BoxShadow {
                color: rgba(0xffffff14).into(),
                offset: point(px(0.0), px(14.0)),
                blur_radius: px(26.0),
                spread_radius: px(-20.0),
                inset: true,
            },
            BoxShadow {
                color: rgba(0x000000e0).into(),
                offset: point(px(0.0), px(-1.0)),
                blur_radius: px(0.0),
                spread_radius: px(0.0),
                inset: true,
            },
        ]
    }

    pub fn shadow_prism() -> Vec<BoxShadow> {
        vec![
            BoxShadow {
                color: rgba(0x000000f2).into(),
                offset: point(px(0.0), px(24.0)),
                blur_radius: px(56.0),
                spread_radius: px(-14.0),
                inset: false,
            },
            BoxShadow {
                color: Self::specular_strong(),
                offset: point(px(0.0), px(1.0)),
                blur_radius: px(0.0),
                spread_radius: px(0.0),
                inset: true,
            },
            BoxShadow {
                color: rgba(0xffffff1c).into(),
                offset: point(px(0.0), px(18.0)),
                blur_radius: px(30.0),
                spread_radius: px(-22.0),
                inset: true,
            },
            BoxShadow {
                color: rgba(0x000000eb).into(),
                offset: point(px(0.0), px(-1.0)),
                blur_radius: px(0.0),
                spread_radius: px(0.0),
                inset: true,
            },
        ]
    }

    pub fn shadow_well() -> Vec<BoxShadow> {
        vec![BoxShadow {
            color: rgba(0x000000c8).into(),
            offset: point(px(0.0), px(2.0)),
            blur_radius: px(6.0),
            spread_radius: px(0.0),
            inset: true,
        }]
    }

    pub fn shadow_orange_orb() -> Vec<BoxShadow> {
        vec![
            BoxShadow {
                color: rgba(0xff550094).into(),
                offset: point(px(0.0), px(8.0)),
                blur_radius: px(22.0),
                spread_radius: px(-4.0),
                inset: false,
            },
            BoxShadow {
                color: rgba(0xffffff66).into(),
                offset: point(px(0.0), px(1.0)),
                blur_radius: px(0.0),
                spread_radius: px(0.0),
                inset: true,
            },
        ]
    }

    pub fn shadow_artwork() -> Vec<BoxShadow> {
        vec![BoxShadow {
            color: rgba(0x000000eb).into(),
            offset: point(px(0.0), px(16.0)),
            blur_radius: px(34.0),
            spread_radius: px(-12.0),
            inset: false,
        }]
    }

    pub fn with_alpha(mut color: Hsla, alpha: f32) -> Hsla {
        color.a = alpha.clamp(0.0, 1.0);
        color
    }
}
