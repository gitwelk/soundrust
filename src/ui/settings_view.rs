use crate::config::save_config;
use crate::models::{AuthMode, NavTab, SettingsSection};
use crate::oauth::{self, SOUNDCLOUD_APPS_URL, SOUNDCLOUD_SIGNIN_URL};
use crate::theme::Theme;
use crate::ui::app_view::{ActiveInput, SETTINGS_TRANSITION_DURATION, SoundrustApp};
use crate::ui::components::{
    ICON_APP, ICON_ARROW_LEFT, ICON_ARROW_RIGHT, ICON_AUTH, ICON_EQUALIZER, ICON_EXTERNAL,
    artist_avatar, hairline_h, obsidian_btn, obsidian_switch, obsidian_well, primary_cta_btn,
    spotlight_card,
};
use gpui::{
    Animation, AnimationExt, AnyElement, Context, FontWeight, IntoElement, MouseMoveEvent,
    ParentElement, SharedString, Styled, div, ease_out_quint, prelude::*, px, svg,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum AuthMethodTab {
    #[default]
    Browser,
    Token,
    OAuthApp,
}

struct SettingsCardDef {
    section: SettingsSection,
    id: &'static str,
    title: &'static str,
    description: &'static str,
    icon: &'static [u8],
}

const SETTINGS_CARDS: &[SettingsCardDef] = &[
    SettingsCardDef {
        section: SettingsSection::Auth,
        id: "settings-card-auth",
        title: "Auth",
        description: "Connect your SoundCloud account, import browser sessions, or manage API credentials.",
        icon: ICON_AUTH,
    },
    SettingsCardDef {
        section: SettingsSection::Equalizer,
        id: "settings-card-equalizer",
        title: "Equalizer",
        description: "Shape your sound with a 10-band graphic equalizer, preamp gain, and tuned presets.",
        icon: ICON_EQUALIZER,
    },
    SettingsCardDef {
        section: SettingsSection::App,
        id: "settings-card-app",
        title: "App Settings",
        description: "Configure desktop integration, window behavior, and startup layout.",
        icon: ICON_APP,
    },
];

impl SoundrustApp {
    pub(crate) fn render_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        if self
            .settings_transition
            .as_ref()
            .is_some_and(|tr| tr.started_at.elapsed() >= SETTINGS_TRANSITION_DURATION)
        {
            self.settings_transition = None;
        }

        let current = self.settings_section;
        let Some(tr) = self.settings_transition.clone() else {
            return self.render_settings_panel(current, cx).into_any_element();
        };

        let dir = tr.dir;
        let tr_gen = tr.generation;
        let outgoing_el = self.render_settings_panel(tr.from, cx);
        let incoming_el = self.render_settings_panel(current, cx);

        div()
            .relative()
            .w_full()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .child(outgoing_el)
                    .with_animation(
                        ("settings-panel-out", tr_gen),
                        Animation::new(SETTINGS_TRANSITION_DURATION).with_easing(ease_out_quint()),
                        move |el, delta| {
                            let alpha = (1.0 - delta * 1.45).clamp(0.0, 1.0);
                            let offset_x = if dir > 0.0 {
                                -20.0 * delta
                            } else {
                                28.0 * delta
                            };
                            el.opacity(alpha).left(px(offset_x))
                        },
                    ),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .child(incoming_el)
                    .with_animation(
                        ("settings-panel-in", tr_gen),
                        Animation::new(SETTINGS_TRANSITION_DURATION).with_easing(ease_out_quint()),
                        move |el, delta| {
                            let alpha = (delta * 1.25).clamp(0.0, 1.0);
                            let offset_x = if dir > 0.0 {
                                28.0 * (1.0 - delta)
                            } else {
                                -20.0 * (1.0 - delta)
                            };
                            el.opacity(alpha).left(px(offset_x))
                        },
                    ),
            )
            .into_any_element()
    }

    fn render_settings_panel(
        &mut self,
        section: Option<SettingsSection>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match section {
            None => self.render_settings_overview(cx).into_any_element(),
            Some(section) => self.render_settings_section(section, cx),
        }
    }

    fn render_settings_section(
        &mut self,
        section: SettingsSection,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match section {
            SettingsSection::Auth => self.render_auth_settings(cx).into_any_element(),
            SettingsSection::Equalizer => {
                self.render_equalizer_settings(cx).into_any_element()
            }
            SettingsSection::App => self.render_app_settings(cx).into_any_element(),
        }
    }

    fn settings_card_status(&self, section: SettingsSection) -> (gpui::Hsla, String) {
        match section {
            SettingsSection::Auth => {
                if self.auth.authenticated {
                    let name = self.auth.username.as_deref().unwrap_or("Account");
                    (Theme::success(), format!("Signed in as {name}"))
                } else {
                    (Theme::text_muted(), "Not signed in".to_string())
                }
            }
            SettingsSection::Equalizer => {
                let eq = &self.config.equalizer;
                if eq.enabled {
                    (Theme::sc_orange(), eq.status_summary())
                } else {
                    (Theme::text_muted(), "Off".to_string())
                }
            }
            SettingsSection::App => {
                let tray_label = if self.config.close_to_tray {
                    "Minimize to tray"
                } else {
                    "Quit on close"
                };
                let dot_color = if self.config.close_to_tray || self.config.collapse_queue_on_start
                {
                    Theme::sc_orange()
                } else {
                    Theme::text_muted()
                };
                let label = if self.config.collapse_queue_on_start {
                    format!("{tray_label} · Queue collapsed")
                } else {
                    tray_label.to_string()
                };
                (dot_color, label)
            }
        }
    }

    fn render_settings_overview(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let pointer_pos = self.settings_pointer_pos;

        div()
            .flex()
            .flex_col()
            .gap(px(24.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(30.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(Theme::text_primary())
                            .child("Settings"),
                    )
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(Theme::text_secondary())
                            .child("Manage your SoundCloud connection and client preferences."),
                    ),
            )
            .child(
                div()
                    .id("settings-card-grid")
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(px(16.0))
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        this.settings_pointer_pos = Some(event.position);
                        cx.notify();
                    }))
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if !*hovered {
                            this.settings_pointer_pos = None;
                            cx.notify();
                        }
                    }))
                    .on_mouse_exit(cx.listener(|this, _, _, cx| {
                        this.settings_pointer_pos = None;
                        cx.notify();
                    }))
                    .children(SETTINGS_CARDS.iter().map(|def| {
                        let group_name = SharedString::from(def.id);
                        let (dot_color, status_text) = self.settings_card_status(def.section);
                        let section = def.section;

                        spotlight_card(
                            def.id,
                            pointer_pos,
                            16.0,
                            div()
                                .p(px(20.0))
                                .flex()
                                .flex_col()
                                .gap(px(16.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .w(px(40.0))
                                                .h(px(40.0))
                                                .rounded(px(10.0))
                                                .bg(Theme::bg_well())
                                                .border_1()
                                                .border_color(Theme::hairline_strong())
                                                .group_hover(group_name.clone(), |s| {
                                                    s.bg(Theme::active_tint_bg())
                                                        .border_color(Theme::active_tint_border())
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    svg()
                                                        .data(def.icon)
                                                        .w(px(18.0))
                                                        .h(px(18.0))
                                                        .text_color(Theme::text_secondary())
                                                        .group_hover(group_name.clone(), |s| {
                                                            s.text_color(Theme::sc_orange_bright())
                                                        }),
                                                ),
                                        )
                                        .child(
                                            svg()
                                                .data(ICON_ARROW_RIGHT)
                                                .w(px(16.0))
                                                .h(px(16.0))
                                                .text_color(Theme::text_muted())
                                                .group_hover(group_name, |s| {
                                                    s.text_color(Theme::text_primary())
                                                }),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_size(px(16.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(Theme::text_primary())
                                                .child(def.title),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .line_height(px(19.0))
                                                .text_color(Theme::text_secondary())
                                                .child(def.description),
                                        ),
                                )
                                .child(
                                    div()
                                        .pt(px(2.0))
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .w(px(6.0))
                                                .h(px(6.0))
                                                .rounded_full()
                                                .flex_shrink_0()
                                                .bg(dot_color),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(Theme::text_muted())
                                                .truncate()
                                                .child(status_text),
                                        ),
                                ),
                        )
                        .w(px(336.0))
                        .min_h(px(172.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.settings_section.is_none() {
                                this.open_settings_section(section);
                                cx.notify();
                            }
                        }))
                    })),
            )
    }

    fn render_auth_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let authed = self.auth.authenticated;
        let tab = self.auth_method_tab;
        let account_name = self
            .auth
            .username
            .clone()
            .unwrap_or_else(|| "Account".to_string());
        let account_av = self
            .artwork_by_url(
                self.auth
                    .avatar_url
                    .as_deref()
                    .map(|u| u.replace("-large.", "-t500x500.")),
            )
            .map(|a| a.image);
        let account_method = match self.auth.auth_mode {
            AuthMode::OfficialOAuth21 => "Connected via OAuth 2.1",
            AuthMode::ApiV2Token => "Connected via session token",
            AuthMode::None => "Not connected",
        };

        let method_panel = match tab {
            AuthMethodTab::Browser => self.render_auth_browser_panel(cx).into_any_element(),
            AuthMethodTab::Token => self.render_auth_token_panel(cx).into_any_element(),
            AuthMethodTab::OAuthApp => self.render_auth_oauth_panel(cx).into_any_element(),
        };

        div()
            .w_full()
            .max_w(px(620.0))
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
                            .id("auth-back-settings")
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
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(28.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(Theme::text_primary())
                                    .child("Auth"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .text_color(Theme::text_secondary())
                                    .child("Sign in to sync your likes, playlists, following, and stream."),
                            ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .px(px(16.0))
                    .py(px(14.0))
                    .rounded(px(12.0))
                    .bg(Theme::bg_slab_bot())
                    .border_1()
                    .border_color(Theme::hairline_strong())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(14.0))
                    .child(if authed {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .min_w_0()
                            .child(artist_avatar(
                                account_av,
                                self.auth.user_id.unwrap_or(1),
                                &account_name,
                                38.0,
                            ))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_primary())
                                            .truncate()
                                            .child(account_name),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .w(px(6.0))
                                                    .h(px(6.0))
                                                    .rounded_full()
                                                    .bg(Theme::success()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .text_color(Theme::text_secondary())
                                                    .child(account_method),
                                            ),
                                    ),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .w(px(8.0))
                                    .h(px(8.0))
                                    .rounded_full()
                                    .flex_shrink_0()
                                    .bg(Theme::text_muted()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(1.0))
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(Theme::text_primary())
                                            .child("Not signed in"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(Theme::text_muted())
                                            .child("Browsing public charts and search"),
                                    ),
                            )
                            .into_any_element()
                    })
                    .when(authed, |el| {
                        el.child(obsidian_btn("sign-out-btn", "Sign out").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.sign_out();
                                cx.notify();
                            }),
                        ))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        obsidian_well()
                            .self_start()
                            .p(px(3.0))
                            .rounded(px(10.0))
                            .flex()
                            .items_center()
                            .gap(px(2.0))
                            .child(
                                Self::render_segmented_tab(
                                    "auth-tab-browser",
                                    "Browser",
                                    tab == AuthMethodTab::Browser,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.auth_method_tab = AuthMethodTab::Browser;
                                    this.active_input = ActiveInput::None;
                                    cx.notify();
                                })),
                            )
                            .child(
                                Self::render_segmented_tab(
                                    "auth-tab-token",
                                    "Token",
                                    tab == AuthMethodTab::Token,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.auth_method_tab = AuthMethodTab::Token;
                                    cx.notify();
                                })),
                            )
                            .child(
                                Self::render_segmented_tab(
                                    "auth-tab-oauth",
                                    "OAuth app",
                                    tab == AuthMethodTab::OAuthApp,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.auth_method_tab = AuthMethodTab::OAuthApp;
                                    cx.notify();
                                })),
                            ),
                    )
                    .child(method_panel),
            )
    }

    fn render_auth_browser_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let importing = self.importing_browser;

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .w_full()
                    .rounded(px(12.0))
                    .bg(Theme::bg_slab_bot())
                    .border_1()
                    .border_color(Theme::hairline_strong())
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(18.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .flex()
                                    .items_start()
                                    .gap(px(12.0))
                                    .flex_1()
                                    .min_w_0()
                                    .child(Self::auth_step_index("1"))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(3.0))
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .text_size(px(14.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(Theme::text_primary())
                                                    .child("Open SoundCloud in your browser"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .text_color(Theme::text_secondary())
                                                    .child("Sign in with SoundCloud, Google, or Apple."),
                                            ),
                                    ),
                            )
                            .child(
                                obsidian_btn("open-sc-signin", "Open sign-in")
                                    .gap(px(6.0))
                                    .child(
                                        svg()
                                            .data(ICON_EXTERNAL)
                                            .w(px(13.0))
                                            .h(px(13.0))
                                            .text_color(Theme::text_secondary()),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        match oauth::open_in_browser(SOUNDCLOUD_SIGNIN_URL) {
                                            Ok(()) => this.show_toast(
                                                "Finish signing in in your browser, then click Import session",
                                                false,
                                            ),
                                            Err(err) => this.show_toast(err.to_string(), true),
                                        }
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(hairline_h())
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(18.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .flex()
                                    .items_start()
                                    .gap(px(12.0))
                                    .flex_1()
                                    .min_w_0()
                                    .child(Self::auth_step_index("2"))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(3.0))
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .text_size(px(14.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(Theme::text_primary())
                                                    .child("Import your session"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .text_color(Theme::text_secondary())
                                                    .child("Reads your local browser cookies to connect your account."),
                                            ),
                                    ),
                            )
                            .child(
                                primary_cta_btn(
                                    "import-browser-btn",
                                    if importing {
                                        "Importing..."
                                    } else {
                                        "Import session"
                                    },
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.import_browser_session();
                                    cx.notify();
                                })),
                            ),
                    ),
            )
            .child(
                div()
                    .px(px(2.0))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .text_size(px(12.5))
                    .text_color(Theme::text_muted())
                    .child("Works with standard SoundCloud accounts. Having trouble?")
                    .child(
                        div()
                            .id("auth-switch-to-token")
                            .text_color(Theme::text_secondary())
                            .cursor_pointer()
                            .hover(|s| s.text_color(Theme::sc_orange_bright()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.auth_method_tab = AuthMethodTab::Token;
                                cx.notify();
                            }))
                            .child("Paste a token instead"),
                    ),
            )
    }

    fn render_auth_token_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let tok_focused = self.active_input == ActiveInput::OAuthToken;
        let cid_focused = self.active_input == ActiveInput::ClientId;
        let show_token = self.show_token;
        let tok_empty = self.oauth_token_input.is_empty();
        let cid_empty = self.client_id_input.is_empty();

        let tok_display = if tok_empty {
            "Paste oauth_token cookie value".to_string()
        } else {
            let value = if show_token {
                self.oauth_token_input.clone()
            } else {
                "•".repeat(self.oauth_token_input.chars().count().min(40))
            };
            if tok_focused {
                format!("{value}|")
            } else {
                value
            }
        };

        let cid_display = if cid_empty {
            "Auto-discovered when left blank".to_string()
        } else if cid_focused {
            format!("{}|", self.client_id_input)
        } else {
            self.client_id_input.clone()
        };

        div()
            .w_full()
            .rounded(px(12.0))
            .bg(Theme::bg_slab_bot())
            .border_1()
            .border_color(Theme::hairline_strong())
            .flex()
            .flex_col()
            .child(
                div()
                    .p(px(20.0))
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(Theme::text_secondary())
                            .child("Paste your oauth_token cookie from soundcloud.com. Client ID is optional."),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(Theme::text_primary())
                                            .child("OAuth token"),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(12.0))
                                            .child(
                                                div()
                                                    .id("paste-connect-btn")
                                                    .text_size(px(12.0))
                                                    .text_color(Theme::sc_orange_bright())
                                                    .cursor_pointer()
                                                    .hover(|s| s.text_color(Theme::text_primary()))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.paste_and_connect(cx);
                                                        cx.notify();
                                                    }))
                                                    .child("Paste & connect"),
                                            )
                                            .child(
                                                div()
                                                    .id("toggle-token-vis")
                                                    .text_size(px(12.0))
                                                    .text_color(Theme::text_secondary())
                                                    .cursor_pointer()
                                                    .hover(|s| s.text_color(Theme::text_primary()))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.show_token = !this.show_token;
                                                        cx.notify();
                                                    }))
                                                    .child(if show_token { "Hide" } else { "Show" }),
                                            ),
                                    ),
                            )
                            .child(
                                obsidian_well()
                                    .id("input-oauth-token")
                                    .h(px(38.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .border_color(if tok_focused {
                                        Theme::sc_orange()
                                    } else {
                                        Theme::hairline_strong()
                                    })
                                    .flex()
                                    .items_center()
                                    .cursor_text()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.active_input = ActiveInput::OAuthToken;
                                        this.input_select_all = false;
                                        this.focus_handle.focus(window, cx);
                                        cx.notify();
                                    }))
                                    .text_size(px(13.0))
                                    .text_color(if tok_empty {
                                        Theme::text_muted()
                                    } else {
                                        Theme::text_primary()
                                    })
                                    .truncate()
                                    .child(tok_display),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(Theme::text_primary())
                                            .child("Client ID"),
                                    )
                                    .child(
                                        div()
                                            .id("discover-cid-link")
                                            .text_size(px(12.0))
                                            .text_color(Theme::text_secondary())
                                            .cursor_pointer()
                                            .hover(|s| s.text_color(Theme::text_primary()))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.discover_client_id();
                                                cx.notify();
                                            }))
                                            .child(if self.discovering_cid {
                                                "Discovering..."
                                            } else {
                                                "Auto-discover"
                                            }),
                                    ),
                            )
                            .child(
                                obsidian_well()
                                    .id("input-client-id")
                                    .h(px(38.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .border_color(if cid_focused {
                                        Theme::sc_orange()
                                    } else {
                                        Theme::hairline_strong()
                                    })
                                    .flex()
                                    .items_center()
                                    .cursor_text()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.active_input = ActiveInput::ClientId;
                                        this.input_select_all = false;
                                        this.focus_handle.focus(window, cx);
                                        cx.notify();
                                    }))
                                    .text_size(px(13.0))
                                    .text_color(if cid_empty {
                                        Theme::text_muted()
                                    } else {
                                        Theme::text_primary()
                                    })
                                    .truncate()
                                    .child(cid_display),
                            ),
                    ),
            )
            .child(hairline_h())
            .child(
                div()
                    .px(px(20.0))
                    .py(px(14.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(obsidian_btn("clear-creds", "Clear").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.client_id_input.clear();
                            this.oauth_token_input.clear();
                            this.save_credentials();
                            cx.notify();
                        },
                    )))
                    .child(primary_cta_btn("save-creds", "Save and connect").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.save_credentials();
                            cx.notify();
                        }),
                    )),
            )
    }

    fn render_auth_oauth_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let ocid_focused = self.active_input == ActiveInput::OAuthClientId;
        let osec_focused = self.active_input == ActiveInput::OAuthClientSecret;
        let ored_focused = self.active_input == ActiveInput::OAuthRedirectUri;
        let show_secret = self.show_token;
        let oauth_busy = self.oauth_in_progress;

        let ocid_empty = self.oauth_client_id_input.is_empty();
        let osec_empty = self.oauth_client_secret_input.is_empty();
        let ored_empty = self.oauth_redirect_uri_input.is_empty();

        let ocid_display = if ocid_empty {
            "From your registered SoundCloud app".to_string()
        } else if ocid_focused {
            format!("{}|", self.oauth_client_id_input)
        } else {
            self.oauth_client_id_input.clone()
        };

        let osec_display = if osec_empty {
            "Optional if your app uses PKCE only".to_string()
        } else {
            let value = if show_secret {
                self.oauth_client_secret_input.clone()
            } else {
                "•".repeat(self.oauth_client_secret_input.chars().count().min(40))
            };
            if osec_focused {
                format!("{value}|")
            } else {
                value
            }
        };

        let ored_display = if ored_empty {
            "http://127.0.0.1:42069/callback".to_string()
        } else if ored_focused {
            format!("{}|", self.oauth_redirect_uri_input)
        } else {
            self.oauth_redirect_uri_input.clone()
        };

        div()
            .w_full()
            .rounded(px(12.0))
            .bg(Theme::bg_slab_bot())
            .border_1()
            .border_color(Theme::hairline_strong())
            .flex()
            .flex_col()
            .child(
                div()
                    .p(px(20.0))
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(Theme::text_secondary())
                                    .child("Sign in using credentials from a registered SoundCloud app."),
                            )
                            .child(
                                div()
                                    .id("open-sc-apps")
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .text_size(px(12.5))
                                    .text_color(Theme::sc_orange_bright())
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(Theme::text_primary()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Err(err) = oauth::open_in_browser(SOUNDCLOUD_APPS_URL) {
                                            this.show_toast(err.to_string(), true);
                                        }
                                        cx.notify();
                                    }))
                                    .child("Apps page")
                                    .child(
                                        svg()
                                            .data(ICON_EXTERNAL)
                                            .w(px(12.0))
                                            .h(px(12.0))
                                            .text_color(Theme::sc_orange_bright()),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(Theme::text_primary())
                                    .child("Client ID"),
                            )
                            .child(
                                obsidian_well()
                                    .id("input-oauth-client-id")
                                    .h(px(38.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .border_color(if ocid_focused {
                                        Theme::sc_orange()
                                    } else {
                                        Theme::hairline_strong()
                                    })
                                    .flex()
                                    .items_center()
                                    .cursor_text()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.active_input = ActiveInput::OAuthClientId;
                                        this.input_select_all = false;
                                        this.focus_handle.focus(window, cx);
                                        cx.notify();
                                    }))
                                    .text_size(px(13.0))
                                    .text_color(if ocid_empty {
                                        Theme::text_muted()
                                    } else {
                                        Theme::text_primary()
                                    })
                                    .truncate()
                                    .child(ocid_display),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(Theme::text_primary())
                                            .child("Client secret"),
                                    )
                                    .child(
                                        div()
                                            .id("toggle-secret-vis")
                                            .text_size(px(12.0))
                                            .text_color(Theme::text_secondary())
                                            .cursor_pointer()
                                            .hover(|s| s.text_color(Theme::text_primary()))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.show_token = !this.show_token;
                                                cx.notify();
                                            }))
                                            .child(if show_secret { "Hide" } else { "Show" }),
                                    ),
                            )
                            .child(
                                obsidian_well()
                                    .id("input-oauth-client-secret")
                                    .h(px(38.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .border_color(if osec_focused {
                                        Theme::sc_orange()
                                    } else {
                                        Theme::hairline_strong()
                                    })
                                    .flex()
                                    .items_center()
                                    .cursor_text()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.active_input = ActiveInput::OAuthClientSecret;
                                        this.input_select_all = false;
                                        this.focus_handle.focus(window, cx);
                                        cx.notify();
                                    }))
                                    .text_size(px(13.0))
                                    .text_color(if osec_empty {
                                        Theme::text_muted()
                                    } else {
                                        Theme::text_primary()
                                    })
                                    .truncate()
                                    .child(osec_display),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(Theme::text_primary())
                                    .child("Redirect URI"),
                            )
                            .child(
                                obsidian_well()
                                    .id("input-oauth-redirect")
                                    .h(px(38.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .border_color(if ored_focused {
                                        Theme::sc_orange()
                                    } else {
                                        Theme::hairline_strong()
                                    })
                                    .flex()
                                    .items_center()
                                    .cursor_text()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.active_input = ActiveInput::OAuthRedirectUri;
                                        this.input_select_all = false;
                                        this.focus_handle.focus(window, cx);
                                        cx.notify();
                                    }))
                                    .text_size(px(13.0))
                                    .text_color(if ored_empty {
                                        Theme::text_muted()
                                    } else {
                                        Theme::text_primary()
                                    })
                                    .truncate()
                                    .child(ored_display),
                            ),
                    ),
            )
            .child(hairline_h())
            .child(
                div()
                    .px(px(20.0))
                    .py(px(14.0))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .when(oauth_busy, |el| {
                        el.child(obsidian_btn("cancel-oauth-btn", "Cancel").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.cancel_oauth_login();
                                cx.notify();
                            },
                        )))
                    })
                    .child(
                        primary_cta_btn(
                            "oauth-signin-btn",
                            if oauth_busy {
                                "Waiting for browser..."
                            } else {
                                "Sign in with OAuth"
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.start_oauth_login();
                            cx.notify();
                        })),
                    ),
            )
    }

    fn auth_step_index(num: &'static str) -> impl IntoElement {
        div()
            .w(px(22.0))
            .h(px(22.0))
            .mt(px(1.0))
            .flex_shrink_0()
            .rounded_full()
            .bg(Theme::bg_well())
            .border_1()
            .border_color(Theme::hairline_strong())
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(Theme::text_secondary())
            .child(num)
    }

    pub(crate) fn set_close_to_tray(&mut self, enabled: bool) {
        self.config.close_to_tray = enabled;
        let _ = save_config(&self.config);
    }

    pub(crate) fn set_collapse_queue_on_start(&mut self, enabled: bool) {
        self.config.collapse_queue_on_start = enabled;
        let _ = save_config(&self.config);
    }

    pub(crate) fn set_find_non_drm_alternative(&mut self, enabled: bool) {
        self.config.find_non_drm_alternative = enabled;
        let _ = save_config(&self.config);
    }

    fn render_app_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let close_to_tray = self.config.close_to_tray;
        let collapse_queue_on_start = self.config.collapse_queue_on_start;
        let find_non_drm_alternative = self.config.find_non_drm_alternative;

        div()
            .w_full()
            .max_w(px(620.0))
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
                            .id("app-back-settings")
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
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(28.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(Theme::text_primary())
                                    .child("App Settings"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .text_color(Theme::text_secondary())
                                    .child("Manage desktop integration, window behavior, and startup layout."),
                            ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .rounded(px(12.0))
                    .bg(Theme::bg_slab_bot())
                    .border_1()
                    .border_color(Theme::hairline_strong())
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(18.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_primary())
                                            .child("Minimize to tray on close"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(Theme::text_secondary())
                                            .child(
                                                "Keep Soundrust running in the system tray when closing the window.",
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .flex_shrink_0()
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if close_to_tray {
                                                Theme::text_primary()
                                            } else {
                                                Theme::text_muted()
                                            })
                                            .child(if close_to_tray { "On" } else { "Off" }),
                                    )
                                    .child(
                                        obsidian_switch("app-close-to-tray-switch", close_to_tray)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let next = !this.config.close_to_tray;
                                                this.set_close_to_tray(next);
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .child(hairline_h())
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(18.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_primary())
                                            .child("Collapse queue on startup"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(Theme::text_secondary())
                                            .child(
                                                "Keep the queue sidebar collapsed by default when Soundrust starts.",
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .flex_shrink_0()
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if collapse_queue_on_start {
                                                Theme::text_primary()
                                            } else {
                                                Theme::text_muted()
                                            })
                                            .child(if collapse_queue_on_start {
                                                "On"
                                            } else {
                                                "Off"
                                            }),
                                    )
                                    .child(
                                        obsidian_switch(
                                            "app-collapse-queue-switch",
                                            collapse_queue_on_start,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next = !this.config.collapse_queue_on_start;
                                            this.set_collapse_queue_on_start(next);
                                            cx.notify();
                                        })),
                                    ),
                            ),
                    )
                    .child(hairline_h())
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(18.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_primary())
                                            .child("Find non-DRM alternative"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(Theme::text_secondary())
                                            .child(
                                                "When a track requires DRM, search SoundCloud for a matching playable version and notify when substituted.",
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .flex_shrink_0()
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if find_non_drm_alternative {
                                                Theme::text_primary()
                                            } else {
                                                Theme::text_muted()
                                            })
                                            .child(if find_non_drm_alternative {
                                                "On"
                                            } else {
                                                "Off"
                                            }),
                                    )
                                    .child(
                                        obsidian_switch(
                                            "app-non-drm-fallback-switch",
                                            find_non_drm_alternative,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next = !this.config.find_non_drm_alternative;
                                            this.set_find_non_drm_alternative(next);
                                            cx.notify();
                                        })),
                                    ),
                            ),
                    ),
            )
    }
}
