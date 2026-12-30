use crate::theme::Theme;
use crate::ui::app_view::{ActiveInput, ModalState, SoundrustApp};
use crate::ui::components::{
    cover_art, danger_btn, hairline_h, obsidian_btn, obsidian_icon_btn, obsidian_prism,
    obsidian_switch, obsidian_well, primary_cta_btn, specular_meniscus,
};
use gpui::{
    Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px,
};

impl SoundrustApp {
    pub(crate) fn render_modal_overlay(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let modal = self.modal.clone()?;
        let rim = self.effective_rim_accent();

        let body = match modal {
            ModalState::CreatePlaylist { track_to_add } => {
                let focused = self.active_input == ActiveInput::PlaylistTitle;
                let empty = self.modal_title_input.is_empty();
                let display = if empty {
                    "Playlist title...".to_string()
                } else if focused {
                    format!("{}|", self.modal_title_input)
                } else {
                    self.modal_title_input.clone()
                };
                let is_public = self.modal_is_public;
                let subtitle = if let Some(t) = &track_to_add {
                    format!("Will add \"{}\" after creating.", t.title)
                } else {
                    "Create a new playlist on your SoundCloud account.".to_string()
                };

                div()
                    .w(px(440.0))
                    .p(px(22.0))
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
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(Theme::text_primary())
                                    .child("New playlist"),
                            )
                            .child(obsidian_icon_btn("modal-close", "×", false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.close_modal();
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(Theme::text_secondary())
                            .child(subtitle),
                    )
                    .child(
                        obsidian_well()
                            .id("modal-pl-title")
                            .h(px(40.0))
                            .px(px(14.0))
                            .rounded(px(10.0))
                            .border_color(if focused {
                                Theme::sc_orange()
                            } else {
                                Theme::hairline()
                            })
                            .flex()
                            .items_center()
                            .cursor_text()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.active_input = ActiveInput::PlaylistTitle;
                                this.input_select_all = false;
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }))
                            .text_size(px(13.5))
                            .text_color(if empty {
                                Theme::text_muted()
                            } else {
                                Theme::text_primary()
                            })
                            .child(display),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(Theme::text_primary())
                                            .child("Public playlist"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(Theme::text_muted())
                                            .child(if is_public {
                                                "Visible to everyone on SoundCloud"
                                            } else {
                                                "Private — only you can see it"
                                            }),
                                    ),
                            )
                            .child(
                                obsidian_switch("modal-pl-public", is_public).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.modal_is_public = !this.modal_is_public;
                                        cx.notify();
                                    }),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .pt(px(4.0))
                            .flex()
                            .justify_end()
                            .gap(px(8.0))
                            .child(obsidian_btn("modal-cancel", "Cancel").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.close_modal();
                                    cx.notify();
                                },
                            )))
                            .child(primary_cta_btn("modal-create-pl", "Create").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.submit_create_playlist();
                                    cx.notify();
                                }),
                            )),
                    )
                    .into_any_element()
            }
            ModalState::EditPlaylist { playlist_id } => {
                let title_focused = self.active_input == ActiveInput::PlaylistTitle;
                let desc_focused = self.active_input == ActiveInput::PlaylistDescription;
                let title_display = if self.modal_title_input.is_empty() {
                    "Playlist title...".to_string()
                } else if title_focused {
                    format!("{}|", self.modal_title_input)
                } else {
                    self.modal_title_input.clone()
                };
                let desc_display = if self.modal_desc_input.is_empty() {
                    "Optional description...".to_string()
                } else if desc_focused {
                    format!("{}|", self.modal_desc_input)
                } else {
                    self.modal_desc_input.clone()
                };
                let is_public = self.modal_is_public;

                div()
                    .w(px(460.0))
                    .p(px(22.0))
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(Theme::text_primary())
                                    .child("Edit playlist"),
                            )
                            .child(obsidian_icon_btn("modal-close-edit", "×", false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.close_modal();
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        obsidian_well()
                            .id("modal-edit-title")
                            .h(px(40.0))
                            .px(px(14.0))
                            .rounded(px(10.0))
                            .border_color(if title_focused {
                                Theme::sc_orange()
                            } else {
                                Theme::hairline()
                            })
                            .flex()
                            .items_center()
                            .cursor_text()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.active_input = ActiveInput::PlaylistTitle;
                                this.input_select_all = false;
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }))
                            .text_size(px(13.5))
                            .text_color(if self.modal_title_input.is_empty() {
                                Theme::text_muted()
                            } else {
                                Theme::text_primary()
                            })
                            .child(title_display),
                    )
                    .child(
                        obsidian_well()
                            .id("modal-edit-desc")
                            .min_h(px(64.0))
                            .px(px(14.0))
                            .py(px(10.0))
                            .rounded(px(10.0))
                            .border_color(if desc_focused {
                                Theme::sc_orange()
                            } else {
                                Theme::hairline()
                            })
                            .flex()
                            .items_start()
                            .cursor_text()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.active_input = ActiveInput::PlaylistDescription;
                                this.input_select_all = false;
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }))
                            .text_size(px(13.0))
                            .text_color(if self.modal_desc_input.is_empty() {
                                Theme::text_muted()
                            } else {
                                Theme::text_primary()
                            })
                            .child(desc_display),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(Theme::text_primary())
                                    .child("Public playlist"),
                            )
                            .child(
                                obsidian_switch("modal-edit-public", is_public).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.modal_is_public = !this.modal_is_public;
                                        cx.notify();
                                    }),
                                ),
                            ),
                    )
                    .child(hairline_h())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(danger_btn("modal-del-pl", "Delete").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.delete_playlist(playlist_id);
                                    cx.notify();
                                },
                            )))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.0))
                                    .child(obsidian_btn("modal-edit-cancel", "Cancel").on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.close_modal();
                                            cx.notify();
                                        }),
                                    ))
                                    .child(primary_cta_btn("modal-edit-save", "Save").on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            this.submit_edit_playlist(playlist_id);
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    )
                    .into_any_element()
            }
            ModalState::AddToPlaylist { track } => {
                let my_id = self.auth.user_id;
                let editable: Vec<_> = self
                    .playlists
                    .iter()
                    .filter(|p| my_id.map(|id| p.user.id == id).unwrap_or(true) && !p.is_album)
                    .cloned()
                    .collect();
                let track_for_new = track.clone();

                div()
                    .w(px(440.0))
                    .p(px(22.0))
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(Theme::text_primary())
                                    .child("Add to playlist"),
                            )
                            .child(obsidian_icon_btn("modal-close-add", "×", false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.close_modal();
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(Theme::text_secondary())
                            .truncate()
                            .child(format!("{} — {}", track.user.username, track.title)),
                    )
                    .child(hairline_h())
                    .child(if editable.is_empty() {
                        div()
                            .py(px(12.0))
                            .text_size(px(13.0))
                            .text_color(Theme::text_muted())
                            .child("You have no playlists yet. Create one below.")
                            .into_any_element()
                    } else {
                        div()
                            .id("modal-pl-list")
                            .max_h(px(280.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .children(editable.into_iter().map(|pl| {
                                let pid = pl.id;
                                let art = self
                                    .artwork_by_url(pl.display_artwork())
                                    .map(|a| a.image);
                                let already_in = pl.track_ids.contains(&track.id)
                                    || pl.tracks.iter().any(|t| t.id == track.id);
                                let track_clone = track.clone();
                                let pl_clone = pl.clone();

                                div()
                                    .id(SharedString::from(format!("pick-pl-{pid}")))
                                    .px(px(10.0))
                                    .py(px(8.0))
                                    .rounded(px(10.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(Theme::bg_hover()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.add_track_to_playlist(pl_clone.clone(), track_clone.id);
                                        cx.notify();
                                    }))
                                    .child(cover_art(art, pid, 36.0, 7.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_size(px(13.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(Theme::text_primary())
                                                    .truncate()
                                                    .child(pl.title),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(Theme::text_muted())
                                                    .child(format!(
                                                        "{} tracks · {}",
                                                        pl.track_count,
                                                        if pl.is_public { "Public" } else { "Private" }
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(if already_in {
                                                Theme::success()
                                            } else {
                                                Theme::sc_orange_bright()
                                            })
                                            .child(if already_in { "Added" } else { "Add" }),
                                    )
                            }))
                            .into_any_element()
                    })
                    .child(hairline_h())
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(obsidian_btn("modal-add-cancel", "Close").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.close_modal();
                                    cx.notify();
                                },
                            )))
                            .child(
                                primary_cta_btn("modal-new-from-track", "+ New playlist").on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        this.open_create_playlist_modal(
                                            Some(track_for_new.clone()),
                                            window,
                                            cx,
                                        );
                                        cx.notify();
                                    }),
                                ),
                            ),
                    )
                    .into_any_element()
            }
        };

        Some(
            div()
                .id("modal-backdrop")
                .absolute()
                .inset_0()
                .bg(Theme::with_alpha(Theme::bg_void(), 0.72))
                .flex()
                .items_center()
                .justify_center()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_modal();
                    cx.notify();
                }))
                .child(
                    obsidian_prism()
                        .id("modal-surface")
                        .on_click(cx.listener(|_, _, _, cx| {
                            cx.stop_propagation();
                        }))
                        .flex()
                        .flex_col()
                        .child(specular_meniscus(rim, 18.0))
                        .child(body),
                ),
        )
    }
}
