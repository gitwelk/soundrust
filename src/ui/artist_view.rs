use crate::models::{ArtistTab, NavTab, UserSummary, format_compact_number};
use crate::oauth;
use crate::theme::Theme;
use crate::ui::app_view::SoundrustApp;
use crate::ui::components::{
    artist_avatar, obsidian_btn, obsidian_slab, obsidian_well, primary_cta_btn,
    skeleton_card_grid, skeleton_stream_rows, specular_meniscus, toggle_action_btn, verified_mark,
};
use gpui::{
    Context, Div, FontWeight, IntoElement, ObjectFit, ParentElement, SharedString, Styled, div,
    img, linear_color_stop, linear_gradient, prelude::*, px,
};

impl SoundrustApp {
    pub(crate) fn render_artist_grid(
        &mut self,
        prefix: &'static str,
        users: &[UserSummary],
        cx: &mut Context<Self>,
    ) -> Div {
        let my_id = self.auth.user_id;
        div()
            .flex()
            .flex_wrap()
            .gap(px(16.0))
            .children(users.iter().map(|user| {
                let uid = user.id;
                let art = self.artwork_by_url(user.display_avatar()).map(|a| a.image);
                let is_following = self.following_ids.contains(&uid);
                let is_me = my_id == Some(uid);
                let stats = match (user.followers_count, user.track_count) {
                    (0, 0) => user.location().unwrap_or_else(|| "Artist".to_string()),
                    (_, 0) => format!("{} followers", user.format_followers()),
                    (0, t) => format!("{t} tracks"),
                    (_, t) => format!("{} followers · {t} tracks", user.format_followers()),
                };
                let user_for_follow = user.clone();
                let user_for_open = user.clone();

                obsidian_slab()
                    .id(SharedString::from(format!("{prefix}-artist-card-{uid}")))
                    .w(px(210.0))
                    .p(px(16.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .cursor_pointer()
                    .hover(|s| s.border_color(Theme::hairline_prism()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.active_tab == NavTab::Search {
                            this.record_recent_artist(&user_for_open);
                        }
                        this.open_artist(uid);
                        cx.notify();
                    }))
                    .child(artist_avatar(art, uid, &user.username, 96.0))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .max_w_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(5.0))
                                    .child(
                                        div()
                                            .text_size(px(14.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_primary())
                                            .truncate()
                                            .child(user.username.clone()),
                                    )
                                    .when(user.verified, |el| el.child(verified_mark())),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(Theme::text_secondary())
                                    .truncate()
                                    .child(stats),
                            ),
                    )
                    .when(!is_me && uid != 0, |el| {
                        el.child(
                            toggle_action_btn(
                                SharedString::from(format!("{prefix}-follow-{uid}")),
                                if is_following { "Following" } else { "Follow" },
                                is_following,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_follow(&user_for_follow);
                                cx.stop_propagation();
                                cx.notify();
                            })),
                        )
                    })
            }))
    }

    pub(crate) fn render_artist_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let rim = self.effective_rim_accent();
        let Some(profile) = self.artist_profile.clone() else {
            return div()
                .flex()
                .flex_col()
                .gap(px(22.0))
                .child(if self.loading_artist {
                    skeleton_stream_rows(5).into_any_element()
                } else {
                    self.render_empty_card(
                        "Artist unavailable",
                        self.artist_error
                            .as_deref()
                            .unwrap_or("Could not load this SoundCloud profile."),
                    )
                    .into_any_element()
                })
                .into_any_element();
        };

        let uid = profile.id;
        let is_me = self.auth.user_id == Some(uid);
        let is_following = self.following_ids.contains(&uid);
        let avatar = self
            .artwork_by_url(profile.display_avatar())
            .map(|a| a.image);
        let banner = self.artwork_by_url(profile.banner_url.clone()).map(|a| a.image);
        let active_tab = self.artist_tab;
        let profile_for_follow = profile.to_summary();
        let permalink = profile.permalink_url.clone();
        let location = profile.location();
        let desc = profile.description.clone();
        let tracks_for_play = if active_tab == ArtistTab::Popular {
            self.artist_top_tracks.clone()
        } else if active_tab == ArtistTab::Likes {
            self.artist_likes.clone()
        } else if active_tab == ArtistTab::Reposts {
            self.artist_reposts.clone()
        } else {
            self.artist_tracks.clone()
        };

        let tabs = [
            (ArtistTab::Tracks, "Tracks"),
            (ArtistTab::Popular, "Popular"),
            (ArtistTab::Albums, "Albums"),
            (ArtistTab::Playlists, "Playlists"),
            (ArtistTab::Likes, "Likes"),
            (ArtistTab::Reposts, "Reposts"),
            (ArtistTab::Following, "Following"),
            (ArtistTab::Followers, "Followers"),
        ];

        let stats_row = [
            ("Followers", format_compact_number(profile.followers_count)),
            ("Following", format_compact_number(profile.followings_count)),
            ("Tracks", format_compact_number(profile.track_count)),
            ("Likes", format_compact_number(profile.likes_count)),
            ("Playlists", format_compact_number(profile.playlist_count)),
        ];

        let header = obsidian_slab()
            .flex()
            .flex_col()
            .child(specular_meniscus(rim, 18.0))
            .child(
                div()
                    .relative()
                    .overflow_hidden()
                    .when_some(banner, |el, banner_img| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .opacity(0.26)
                                .child(
                                    img(banner_img)
                                        .size_full()
                                        .object_fit(ObjectFit::Cover)
                                        .rounded(px(17.0)),
                                ),
                        )
                    })
                    .child(
                        div()
                            .relative()
                            .rounded_b(px(17.0))
                            .p(px(26.0))
                            .bg(linear_gradient(
                                135.0,
                                linear_color_stop(Theme::with_alpha(rim, 0.14), 0.0),
                                linear_color_stop(Theme::with_alpha(Theme::bg_slab_bot(), 0.72), 0.78),
                            ))
                            .flex()
                            .items_end()
                            .gap(px(24.0))
                    .child(artist_avatar(avatar, uid, &profile.username, 128.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .text_size(px(28.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(Theme::text_primary())
                                            .truncate()
                                            .child(profile.username.clone()),
                                    )
                                    .when(profile.verified, |el| el.child(verified_mark())),
                            )
                            .when(profile.full_name.is_some() || location.is_some(), |el| {
                                let mut parts = Vec::new();
                                if let Some(fn_str) = &profile.full_name {
                                    parts.push(fn_str.clone());
                                }
                                if let Some(loc) = &location {
                                    parts.push(loc.clone());
                                }
                                el.child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(Theme::text_secondary())
                                        .child(parts.join(" · ")),
                                )
                            })
                            .when_some(desc, |el, d| {
                                let short: String = d.lines().take(3).collect::<Vec<_>>().join(" ");
                                el.child(
                                    div()
                                        .max_w(px(680.0))
                                        .text_size(px(13.0))
                                        .text_color(Theme::text_muted())
                                        .child(short),
                                )
                            })
                            .child(
                                div()
                                    .pt(px(4.0))
                                    .flex()
                                    .items_center()
                                    .flex_wrap()
                                    .gap(px(18.0))
                                    .children(stats_row.into_iter().map(|(label, val)| {
                                        div()
                                            .flex()
                                            .items_baseline()
                                            .gap(px(5.0))
                                            .child(
                                                div()
                                                    .text_size(px(14.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(Theme::text_primary())
                                                    .child(val),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(Theme::text_muted())
                                                    .child(label),
                                            )
                                    })),
                            )
                            .child(
                                div()
                                    .pt(px(6.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .when(!tracks_for_play.is_empty(), |el| {
                                        el.child(
                                            primary_cta_btn("artist-play-all", "▶  Play")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.play_track_from_list(
                                                        tracks_for_play.clone(),
                                                        0,
                                                    );
                                                    cx.notify();
                                                })),
                                        )
                                    })
                                    .when(!is_me, |el| {
                                        el.child(
                                            toggle_action_btn(
                                                "artist-follow-btn",
                                                if is_following {
                                                    "Following"
                                                } else {
                                                    "Follow"
                                                },
                                                is_following,
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.toggle_follow(&profile_for_follow);
                                                cx.notify();
                                            })),
                                        )
                                    })
                                    .when_some(permalink, |el, url| {
                                        el.child(
                                            obsidian_btn("artist-open-sc", "SoundCloud ↗")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if let Err(err) = oauth::open_in_browser(&url) {
                                                        this.show_toast(err.to_string(), true);
                                                    }
                                                    cx.notify();
                                                })),
                                        )
                                    }),
                            ),
                    ),
                    ),
            );

        let tab_bar = obsidian_well()
            .p(px(3.0))
            .rounded(px(10.0))
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(2.0))
            .children(tabs.into_iter().map(|(tab, label)| {
                Self::render_segmented_tab(
                    format!("atab-{label}"),
                    label,
                    active_tab == tab,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_artist_tab(tab);
                    cx.notify();
                }))
            }));

        let loading = self.loading_artist_tab;
        let tab_body = match active_tab {
            ArtistTab::Tracks => {
                let items = self.artist_tracks.clone();
                let next = self.artist_tracks_next.is_some();
                self.render_artist_tracks_section("artist-tr", items, loading, next, "No tracks uploaded yet.", cx)
            }
            ArtistTab::Popular => {
                let items = self.artist_top_tracks.clone();
                let next = self.artist_top_tracks_next.is_some();
                self.render_artist_tracks_section("artist-pop", items, loading, next, "No popular tracks available.", cx)
            }
            ArtistTab::Albums => {
                let items = self.artist_albums.clone();
                let next = self.artist_albums_next.is_some();
                self.render_artist_sets_section(items, loading, next, "No albums found.", cx)
            }
            ArtistTab::Playlists => {
                let items = self.artist_playlists.clone();
                let next = self.artist_playlists_next.is_some();
                self.render_artist_sets_section(items, loading, next, "No public playlists found.", cx)
            }
            ArtistTab::Likes => {
                let items = self.artist_likes.clone();
                let next = self.artist_likes_next.is_some();
                self.render_artist_tracks_section("artist-lk", items, loading, next, "No liked tracks visible.", cx)
            }
            ArtistTab::Reposts => {
                let items = self.artist_reposts.clone();
                let next = self.artist_reposts_next.is_some();
                self.render_artist_tracks_section("artist-rp", items, loading, next, "No reposts found.", cx)
            }
            ArtistTab::Following => {
                let items = self.artist_followings.clone();
                let next = self.artist_followings_next.is_some();
                self.render_artist_users_section("artist-fg", items, loading, next, "Not following anyone yet.", cx)
            }
            ArtistTab::Followers => {
                let items = self.artist_followers.clone();
                let next = self.artist_followers_next.is_some();
                self.render_artist_users_section("artist-fw", items, loading, next, "No followers yet.", cx)
            }
        };

        div()
            .flex()
            .flex_col()
            .gap(px(22.0))
            .child(header)
            .child(tab_bar)
            .child(tab_body)
            .into_any_element()
    }

    fn render_artist_tracks_section(
        &mut self,
        prefix: &'static str,
        items: Vec<crate::models::Track>,
        loading: bool,
        has_more: bool,
        empty_msg: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if loading && items.is_empty() {
            return skeleton_stream_rows(5).into_any_element();
        }
        if items.is_empty() {
            return self
                .render_empty_card("Nothing here yet", empty_msg)
                .into_any_element();
        }
        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(self.render_stream_rows(prefix, &items, cx))
            .when(has_more, |el| {
                el.child(
                    div().flex().justify_center().child(
                        obsidian_btn(
                            "artist-load-more",
                            if self.loading_artist_more {
                                "Loading..."
                            } else {
                                "Load more"
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.load_more_artist_tab();
                            cx.notify();
                        })),
                    ),
                )
            })
            .into_any_element()
    }

    fn render_artist_sets_section(
        &mut self,
        items: Vec<crate::models::Playlist>,
        loading: bool,
        has_more: bool,
        empty_msg: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if loading && items.is_empty() {
            return skeleton_card_grid(4, 196.0).into_any_element();
        }
        if items.is_empty() {
            return self
                .render_empty_card("Nothing here yet", empty_msg)
                .into_any_element();
        }
        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(self.render_playlist_grid(&items, cx))
            .when(has_more, |el| {
                el.child(
                    div().flex().justify_center().child(
                        obsidian_btn(
                            "artist-load-more-sets",
                            if self.loading_artist_more {
                                "Loading..."
                            } else {
                                "Load more"
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.load_more_artist_tab();
                            cx.notify();
                        })),
                    ),
                )
            })
            .into_any_element()
    }

    fn render_artist_users_section(
        &mut self,
        prefix: &'static str,
        items: Vec<UserSummary>,
        loading: bool,
        has_more: bool,
        empty_msg: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if loading && items.is_empty() {
            return skeleton_card_grid(4, 210.0).into_any_element();
        }
        if items.is_empty() {
            return self
                .render_empty_card("Nothing here yet", empty_msg)
                .into_any_element();
        }
        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(self.render_artist_grid(prefix, &items, cx))
            .when(has_more, |el| {
                el.child(
                    div().flex().justify_center().child(
                        obsidian_btn(
                            "artist-load-more-users",
                            if self.loading_artist_more {
                                "Loading..."
                            } else {
                                "Load more"
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.load_more_artist_tab();
                            cx.notify();
                        })),
                    ),
                )
            })
            .into_any_element()
    }
}
