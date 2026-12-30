use crate::models::{CommentSort, PlaybackStatus, format_seconds};
use crate::oauth;
use crate::theme::Theme;
use crate::ui::app_view::{ActiveInput, SoundrustApp, TRACK_WAVE_BARS};
use crate::ui::components::{
    artist_avatar, cover_art, danger_btn, filter_pill, hairline_h, mirrored_waveform_enhanced,
    obsidian_btn, obsidian_icon_btn, obsidian_slab, obsidian_well, play_orb, primary_cta_btn,
    skeleton_stream_rows, specular_meniscus, toggle_action_btn, verified_mark,
};
use gpui::{
    Context, FontWeight, IntoElement, ObjectFit, ParentElement, SharedString, Styled, div, img,
    linear_color_stop, linear_gradient, prelude::*, px, rgba,
};
use std::rc::Rc;

impl SoundrustApp {
    pub(crate) fn render_track_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let rim = self.effective_rim_accent();
        let Some(track) = self.track_detail.clone() else {
            return div()
                .flex()
                .flex_col()
                .gap(px(22.0))
                .child(if self.loading_track_detail {
                    skeleton_stream_rows(4).into_any_element()
                } else {
                    self.render_empty_card(
                        "Track unavailable",
                        "Could not load track details from SoundCloud.",
                    )
                    .into_any_element()
                })
                .into_any_element();
        };

        let is_active = self.current_track.as_ref().map(|t| t.id) == Some(track.id);
        let is_playing = is_active && self.player.status == PlaybackStatus::Playing;
        let is_liked = self.liked_ids.contains(&track.id);
        let is_reposted = self.reposted_track_ids.contains(&track.id);
        let art = self.artwork_for(&track).map(|a| a.image);
        let artist_id = track.user.id;
        let samples = self.waveform_samples(track.id, TRACK_WAVE_BARS);
        let dur_ms = track.duration_ms.max(1);
        let dur = if is_active {
            self.player.duration_sec.max((track.duration_ms / 1000) as f64)
        } else {
            (track.duration_ms / 1000) as f64
        };
        let pos = if is_active {
            self.smooth_position_sec().clamp(0.0, dur.max(1.0))
        } else {
            0.0
        };
        let progress = if dur > 0.0 {
            (pos / dur).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };

        let marker_ratios: Vec<f32> = self
            .track_comments
            .iter()
            .filter_map(|c| {
                let r = c.timestamp_ms as f32 / dur_ms as f32;
                (0.0..=1.0).contains(&r).then_some(r)
            })
            .collect();

        let seek_cb = self.seek_callback(cx, track.clone(), Rc::from([track.clone()]), 0);
        let track_play = track.clone();
        let track_like = track.clone();
        let track_repost = track.clone();
        let track_queue = track.clone();
        let track_next = track.clone();
        let track_add_pl = track.clone();
        let permalink = track.permalink_url.clone();
        let genre = track.genre.clone().unwrap_or_else(|| "Music".to_string());
        let date_str = track.format_date();
        let tags = track.parsed_tags();

        let comment_focused = self.active_input == ActiveInput::Comment;
        let comment_empty = self.comment_input.is_empty();
        let comment_display = if comment_empty {
            if self.auth.authenticated {
                format!("Write a comment at {}...", format_seconds(pos))
            } else {
                "Sign in to post a comment".to_string()
            }
        } else if comment_focused {
            format!("{}|", self.comment_input)
        } else {
            self.comment_input.clone()
        };

        let mut comments = self.track_comments.clone();
        if self.comment_sort == CommentSort::Timestamp {
            comments.sort_by_key(|c| c.timestamp_ms);
        }
        let my_id = self.auth.user_id;
        let related = self.track_related.clone();
        let has_more_comments = self.track_comments_next.is_some();

        let tp_drag_target = crate::ui::app_view::WaveformSeekTarget {
            track: track.clone(),
            list: Rc::from([track.clone()]),
            index: 0,
        };
        let tp_wf_opts = self.waveform_opts(
            "track-page-wf",
            dur,
            is_active && self.player.status == PlaybackStatus::Loading,
            true,
            Some(tp_drag_target),
            cx,
        );
        let hovered_comment = self
            .waveform_hover
            .as_ref()
            .filter(|(id, _)| id.as_ref() == "track-page-wf")
            .and_then(|(_, ratio)| {
                let target_ms = (*ratio as f64 * dur_ms as f64) as i64;
                let threshold_ms = ((dur_ms as f64 * 0.045) as i64).max(4000);
                self.track_comments
                    .iter()
                    .filter_map(|c| {
                        let dist = (c.timestamp_ms as i64 - target_ms).abs();
                        (dist <= threshold_ms).then_some((dist, c))
                    })
                    .min_by_key(|(dist, _)| *dist)
                    .map(|(_, c)| (*ratio, c.clone()))
            });
        let hovered_comment_av = hovered_comment.as_ref().and_then(|(_, c)| {
            self.artwork_by_url(c.user.avatar_url.clone())
                .map(|a| a.image)
        });

        let hero_bg_art = art.clone();
        let hero = obsidian_slab()
            .flex()
            .flex_col()
            .when_some(hero_bg_art, |el, bg_img| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(17.0))
                        .opacity(0.18)
                        .child(
                            img(bg_img)
                                .size_full()
                                .object_fit(ObjectFit::Cover)
                                .rounded(px(17.0)),
                        ),
                )
            })
            .child(self.render_ambient_wash(0.28, 0.16, 17.0))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(17.0))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgba(0x09090d44), 0.0),
                        linear_color_stop(rgba(0x0f0f14e8), 1.0),
                    )),
            )
            .child(specular_meniscus(rim, 18.0))
            .child(
                div()
                    .relative()
                    .p(px(24.0))
                    .flex()
                    .items_stretch()
                    .gap(px(24.0))
                    .child(cover_art(art, track.id, 186.0, 14.0))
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
                                            .flex()
                                            .items_center()
                                            .gap(px(14.0))
                                            .min_w_0()
                                            .child(
                                                play_orb("track-page-play", is_playing, 48.0)
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            if this
                                                                .current_track
                                                                .as_ref()
                                                                .map(|t| t.id)
                                                                == Some(track_play.id)
                                                            {
                                                                this.toggle_play_pause();
                                                            } else {
                                                                this.play_track_from_list(
                                                                    vec![track_play.clone()],
                                                                    0,
                                                                );
                                                            }
                                                            cx.notify();
                                                        },
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(3.0))
                                                    .child(
                                                        div()
                                                            .id("track-page-artist")
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(5.0))
                                                            .cursor_pointer()
                                                            .text_size(px(13.5))
                                                            .text_color(Theme::text_secondary())
                                                            .hover(|s| {
                                                                s.text_color(
                                                                    Theme::sc_orange_bright(),
                                                                )
                                                            })
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.open_artist(artist_id);
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child(track.user.username.clone())
                                                            .when(track.user.verified, |el| {
                                                                el.child(verified_mark())
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(24.0))
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(Theme::text_primary())
                                                            .child(track.title.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(12.5))
                                                            .text_color(Theme::text_muted())
                                                            .child(if let Some(d) = date_str {
                                                                format!("{genre} · {d}")
                                                            } else {
                                                                genre
                                                            }),
                                                    ),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .when_some(hovered_comment, |el, (ratio, comment)| {
                                        let pct = ratio.clamp(0.14, 0.86);
                                        let ts = format_seconds(comment.timestamp_ms as f64 / 1000.0);
                                        el.child(
                                            div()
                                                .absolute()
                                                .top(px(-54.0))
                                                .left(gpui::relative(pct))
                                                .ml(px(-125.0))
                                                .w(px(250.0))
                                                .px(px(10.0))
                                                .py(px(7.0))
                                                .rounded(px(10.0))
                                                .bg(rgba(0x0c0c12f2))
                                                .border_1()
                                                .border_color(Theme::hairline_prism())
                                                .flex()
                                                .items_center()
                                                .gap(px(8.0))
                                                .child(artist_avatar(
                                                    hovered_comment_av.clone(),
                                                    comment.user.id,
                                                    &comment.user.username,
                                                    26.0,
                                                ))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(1.0))
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .justify_between()
                                                                .gap(px(6.0))
                                                                .child(
                                                                    div()
                                                                        .text_size(px(11.0))
                                                                        .font_weight(
                                                                            FontWeight::SEMIBOLD,
                                                                        )
                                                                        .text_color(rim)
                                                                        .truncate()
                                                                        .child(
                                                                            comment.user.username,
                                                                        ),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_size(px(10.5))
                                                                        .text_color(
                                                                            Theme::text_muted(),
                                                                        )
                                                                        .child(ts),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(11.5))
                                                                .text_color(Theme::text_primary())
                                                                .truncate()
                                                                .child(comment.body),
                                                        ),
                                                ),
                                        )
                                    })
                                    .child(mirrored_waveform_enhanced(
                                        "track-page-wf",
                                        samples,
                                        progress,
                                        68.0,
                                        2.0,
                                        &marker_ratios,
                                        Some(seek_cb),
                                        tp_wf_opts,
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .flex_wrap()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .flex_wrap()
                                            .gap(px(8.0))
                                            .child(
                                                toggle_action_btn(
                                                    "tp-like",
                                                    format!(
                                                        "{} {}",
                                                        if is_liked { "♥" } else { "♡" },
                                                        track.format_likes()
                                                    ),
                                                    is_liked,
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.toggle_like(&track_like);
                                                    cx.notify();
                                                })),
                                            )
                                            .child(
                                                toggle_action_btn(
                                                    "tp-repost",
                                                    format!("↻ {}", track.format_reposts()),
                                                    is_reposted,
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.toggle_repost_track(&track_repost);
                                                    cx.notify();
                                                })),
                                            )
                                            .child(
                                                obsidian_btn("tp-add-pl", "+ Playlist").on_click(
                                                    cx.listener(move |this, _, _, cx| {
                                                        this.open_add_to_playlist_modal(
                                                            track_add_pl.clone(),
                                                        );
                                                        cx.notify();
                                                    }),
                                                ),
                                            )
                                            .child(
                                                obsidian_btn("tp-play-next", "Play next").on_click(
                                                    cx.listener(move |this, _, _, cx| {
                                                        this.play_next_in_queue(track_next.clone());
                                                        cx.notify();
                                                    }),
                                                ),
                                            )
                                            .child(obsidian_btn("tp-queue", "+ Queue").on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.add_to_queue(track_queue.clone());
                                                    cx.notify();
                                                }),
                                            ))
                                            .when_some(permalink, |el, url| {
                                                el.child(
                                                    obsidian_btn("tp-open-sc", "Open ↗").on_click(
                                                        cx.listener(move |this, _, _, cx| {
                                                            if let Err(err) =
                                                                oauth::open_in_browser(&url)
                                                            {
                                                                this.show_toast(
                                                                    err.to_string(),
                                                                    true,
                                                                );
                                                            }
                                                            cx.notify();
                                                        }),
                                                    ),
                                                )
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(Theme::text_muted())
                                            .child(format!(
                                                "{} plays · {} comments · {} / {}",
                                                track.format_plays(),
                                                track.format_comments(),
                                                format_seconds(pos),
                                                format_seconds(dur)
                                            )),
                                    ),
                            ),
                    ),
            );

        let meta_block = if track.description.is_some() || !tags.is_empty() {
            Some(
                obsidian_slab()
                    .p(px(20.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .when_some(track.description.clone(), |el, d| {
                        el.child(
                            div()
                                .text_size(px(13.5))
                                .text_color(Theme::text_secondary())
                                .child(d),
                        )
                    })
                    .when(!tags.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(8.0))
                                .children(tags.into_iter().enumerate().map(|(i, tag)| {
                                    let q = tag.clone();
                                    filter_pill(
                                        SharedString::from(format!("tp-tag-{i}")),
                                        format!("#{tag}"),
                                        false,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.search_query = q.clone();
                                        this.run_search();
                                        cx.notify();
                                    }))
                                })),
                        )
                    }),
            )
        } else {
            None
        };

        let comments_section = obsidian_slab()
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
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child(format!("Comments ({})", comments.len())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                filter_pill(
                                    "csort-new",
                                    "Newest",
                                    self.comment_sort == CommentSort::Newest,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.comment_sort = CommentSort::Newest;
                                    cx.notify();
                                })),
                            )
                            .child(
                                filter_pill(
                                    "csort-time",
                                    "Timestamp",
                                    self.comment_sort == CommentSort::Timestamp,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.comment_sort = CommentSort::Timestamp;
                                    cx.notify();
                                })),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        obsidian_well()
                            .id("comment-input-box")
                            .flex_1()
                            .min_w_0()
                            .h(px(40.0))
                            .px(px(14.0))
                            .rounded(px(10.0))
                            .border_color(if comment_focused {
                                Theme::sc_orange()
                            } else {
                                Theme::hairline()
                            })
                            .flex()
                            .items_center()
                            .cursor_text()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.active_input = ActiveInput::Comment;
                                this.input_select_all = false;
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }))
                            .text_size(px(13.0))
                            .text_color(if comment_empty {
                                Theme::text_muted()
                            } else {
                                Theme::text_primary()
                            })
                            .truncate()
                            .child(comment_display),
                    )
                    .child(
                        primary_cta_btn(
                            "post-comment-btn",
                            if self.posting_comment {
                                "Posting..."
                            } else {
                                "Post"
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.submit_comment();
                            cx.notify();
                        })),
                    ),
            )
            .child(hairline_h())
            .child(if self.loading_track_comments && comments.is_empty() {
                div()
                    .py(px(12.0))
                    .text_size(px(13.0))
                    .text_color(Theme::text_muted())
                    .child("Loading comments...")
                    .into_any_element()
            } else if comments.is_empty() {
                div()
                    .py(px(12.0))
                    .text_size(px(13.0))
                    .text_color(Theme::text_muted())
                    .child("No comments yet. Be the first to comment.")
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .children(comments.into_iter().map(|c| {
                        let cid = c.id;
                        let cuid = c.user.id;
                        let track_for_seek = track.clone();
                        let art = self
                            .artwork_by_url(c.user.display_avatar())
                            .map(|a| a.image);
                        let is_mine = my_id == Some(cuid) && cuid != 0;
                        let ratio = (c.timestamp_ms as f32 / dur_ms as f32).clamp(0.0, 1.0);

                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .py(px(10.0))
                                    .flex()
                                    .items_start()
                                    .gap(px(12.0))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("c-av-{cid}")))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if cuid != 0 {
                                                    this.open_artist(cuid);
                                                    cx.notify();
                                                }
                                            }))
                                            .child(artist_avatar(art, cuid, &c.user.username, 32.0)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap(px(3.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "c-user-{cid}"
                                                            )))
                                                            .text_size(px(12.5))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(Theme::text_primary())
                                                            .cursor_pointer()
                                                            .hover(|s| {
                                                                s.text_color(
                                                                    Theme::sc_orange_bright(),
                                                                )
                                                            })
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    if cuid != 0 {
                                                                        this.open_artist(cuid);
                                                                        cx.notify();
                                                                    }
                                                                },
                                                            ))
                                                            .child(c.user.username.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "c-ts-{cid}"
                                                            )))
                                                            .text_size(px(12.0))
                                                            .text_color(Theme::sc_orange_bright())
                                                            .cursor_pointer()
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.seek_track(
                                                                        track_for_seek.clone(),
                                                                        vec![track_for_seek.clone()],
                                                                        0,
                                                                        ratio,
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child(c.format_timestamp()),
                                                    )
                                                    .when_some(c.format_date(), |el, d| {
                                                        el.child(
                                                            div()
                                                                .text_size(px(11.5))
                                                                .text_color(Theme::text_muted())
                                                                .child(d),
                                                        )
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .text_color(Theme::text_secondary())
                                                    .child(c.body),
                                            ),
                                    )
                                    .when(is_mine, |el| {
                                        el.child(
                                            danger_btn(
                                                SharedString::from(format!("c-del-{cid}")),
                                                "Delete",
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.delete_comment(cid);
                                                cx.notify();
                                            })),
                                        )
                                    }),
                            )
                            .child(hairline_h())
                    }))
                    .into_any_element()
            })
            .when(has_more_comments, |el| {
                el.child(
                    div().flex().justify_center().child(
                        obsidian_btn("load-more-comments", "Load more comments").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.load_more_track_comments();
                                cx.notify();
                            }),
                        ),
                    ),
                )
            });

        div()
            .flex()
            .flex_col()
            .gap(px(22.0))
            .child(hero)
            .when_some(meta_block, |el, block| el.child(block))
            .child(comments_section)
            .when(!related.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(20.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_primary())
                                        .child("Related tracks"),
                                )
                                .child(
                                    obsidian_icon_btn("refresh-related", "↻", false).on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            this.refresh_track_extras(track.id);
                                            cx.notify();
                                        }),
                                    ),
                                ),
                        )
                        .child(self.render_stream_rows("related", &related, cx)),
                )
            })
            .into_any_element()
    }
}
