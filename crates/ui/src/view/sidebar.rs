use super::*;

const OVERVIEW_HEIGHT: f32 = 34.;

impl AppView {
    /// A back / forward arrow (sidebar toolbar and rail); greyed out when
    /// there is nowhere to go.
    pub(super) fn history_button(
        &self,
        id: &'static str,
        icon: Icon,
        on: bool,
        d: isize,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let t = &self.theme;
        chrome::no_drag(
            div()
                .id(id)
                .p(px(5.))
                .rounded(px(crate::settings::rr(6.)))
                .when(on, |d| {
                    d.cursor_pointer()
                        .hover(|d| d.bg(rgba(t.colors.glass_hover)))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.history_go(d, cx);
                }))
                .child(components::icon(
                    icon,
                    18.,
                    if on { t.colors.muted } else { t.colors.faint },
                ))
                .opacity(if on { 1. } else { 0.45 }),
        )
    }

    /// The sidebar's arrows: `-1` back, `1` forward.
    pub(super) fn history_go(&mut self, d: isize, cx: &mut Context<Self>) {
        if let Some(screen) = self.history.target(d, &self.open).cloned() {
            self.history.pos = (self.history.pos as isize + d) as usize;
            self.nav.screen = screen;
            cx.notify();
        }
    }

    pub(super) fn go_to_queue(&mut self, cx: &mut Context<Self>) {
        self.start_when_ready = false;
        self.nav.screen = Screen::Queue;
        cx.notify();
    }

    /// Room for the full sidebar beside the diff (and the Ask panel).
    pub(super) fn sidebar_room(&self) -> bool {
        !self.narrow && (!self.ask_open || self.win_w - self.sidebar_w() - self.ask_width() >= 460.)
    }

    /// The full sidebar, not the rail: wanted (⌘B) and room for it.
    pub(super) fn sidebar_shown(&self) -> bool {
        self.summary_docked() || (self.sidebar && self.sidebar_room())
    }

    /// Toggle between the sidebar and the step rail. Narrow windows use an overlay.
    pub(super) fn toggle_sidebar(&mut self) {
        if self.summary_open {
            self.close_summary();
            return;
        }
        if self.sidebar_room() {
            self.sidebar = !self.sidebar;
        } else {
            self.side_overlay = !self.side_overlay;
        }
    }

    /// The sidebar's width for this window (T-120).
    pub(super) fn sidebar_w(&self) -> f32 {
        if self.summary_docked() {
            return summary_width(self.win_w, self.ask_width());
        }
        (self.win_w * 0.24)
            .clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W)
            .min((self.win_w - self.ask_width() - 12.).max(0.))
    }

    /// `login`'s GitHub picture, or the letter avatar until it is downloaded.
    pub(super) fn user_avatar(&self, login: &str, size: f32) -> gpui::Div {
        match self.avatars.path(login) {
            Some(path) => div()
                .flex_none()
                .size(px(size))
                .child(gpui::img(path).size(px(size)).rounded_full()),
            None => components::avatar(&self.theme, login, size, queue::repo_color(login)),
        }
    }

    /// Download the pictures asked for while rendering, then redraw.
    pub(super) fn fetch_avatars(&self, cx: &mut Context<Self>) {
        let wanted = self.avatars.take_wanted();
        if wanted.is_empty() {
            return;
        }
        let job = cx.background_executor().spawn(async move {
            wanted
                .into_iter()
                .map(|login| {
                    let path = crate::avatars::fetch(&login);
                    (login, path)
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let got = job.await;
            let _ = this.update(cx, |view, cx| {
                for (login, path) in got {
                    view.avatars.loaded(&login, path);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Workspace sidebar (v1-03): back row, PR meta, title, description card,
    /// tabs, step count, the step list and the "From" footer.
    pub(super) fn render_sidebar(&self, step: usize, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.theme;
        let short = self.win_h < 625.;
        let mut files = std::collections::BTreeMap::new();
        let (mut added, mut deleted) = (0usize, 0usize);
        for (i, step) in self.s.steps.iter().enumerate() {
            let (a, d) = self.step_lines(i);
            added += a;
            deleted += d;
            for &k in &step.hunks {
                let h = &self.s.hunks[k];
                *files.entry(&h.path).or_insert(true) &= self.approved.contains(&h.id);
            }
        }
        let done = files.values().filter(|v| **v).count();
        let count = files.len();
        let pct = 100 * done / count.max(1);
        let (repo, title) = self.s.pr.as_ref().map_or_else(
            || (self.s.repo_name.clone(), self.s.branch.clone()),
            |d| {
                (
                    format!("{} #{}", d.pr.repo, d.pr.number),
                    queue::plain_title(&d.title),
                )
            },
        );
        let summary = self.summary_docked();
        let split = crate::settings::get().pane_style.as_deref() == Some("split");
        let steps = self
            .s
            .steps
            .iter()
            .enumerate()
            .map(|(i, st)| {
                let cur = i == step;
                let (done, total) = self.step_done(i);
                let complete = done == total && total > 0;
                let (files_done, files) = self.step_files_done(i);
                let marks = self.step_marks(i);
                let hl = f32::from(u8::from(cur));
                let fade =
                    |c: u32, a: f32| (c & 0xffff_ff00) | ((c & 0xff) as f32 * a).round() as u32;
                let subtitle = if files == 1 {
                    self.s.hunks[st.hunks[0]].path.clone()
                } else {
                    step_subtitle(files_done, files)
                };
                div()
                    .id(("step", i))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.go_step(i as isize - this.nav.step as isize);
                        cx.notify();
                    }))
                    .flex()
                    .gap(px(12.))
                    .px(px(10.))
                    .pt(px(10.))
                    .pb(px(8.))
                    .rounded(px(crate::settings::rr(10.)))
                    .border_1()
                    .bg(rgba(fade(
                        components::with_alpha(t.colors.accent, 0x30),
                        hl,
                    )))
                    .border_color(rgba(fade(t.colors.hairline, hl)))
                    .child(
                        div()
                            .size(px(22.))
                            .flex_none()
                            // Slightly rounded like the app's buttons, not a
                            // circle (user, 2026-12-06).
                            .rounded(px(crate::settings::rr(6.)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(crate::components::fs(13.))
                            .bg(rgba(components::with_alpha(
                                t.colors.accent,
                                (255. * hl).round() as u8,
                            )))
                            .text_color(rgba(diffview::mix_rgba(
                                components::with_alpha(
                                    if complete {
                                        t.colors.success
                                    } else {
                                        t.colors.muted
                                    },
                                    0xff,
                                ),
                                0xffffffff,
                                hl,
                            )))
                            .child(if complete {
                                "✓".to_string()
                            } else {
                                (i + 1).to_string()
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex()
                                    .items_start()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .line_clamp(2)
                                            .text_ellipsis()
                                            .text_size(components::fs(14.))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .child(step_title(&st.title)),
                                    )
                                    .text_size(components::fs(12.))
                                    .when(!marks.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .id(("step-marks", i))
                                                .flex_none()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.))
                                                .children(marks.iter().map(|m| {
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(3.))
                                                        .text_color(rgb(m.color))
                                                        .child(if m.comment {
                                                            components::icon(
                                                                Icon::MessageSquare,
                                                                12.,
                                                                m.color,
                                                            )
                                                            .into_any_element()
                                                        } else {
                                                            div()
                                                                .size(px(7.))
                                                                .rounded_full()
                                                                .bg(rgb(m.color))
                                                                .into_any_element()
                                                        })
                                                        .child(m.count.to_string())
                                                })),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(components::fs(12.))
                                    .text_color(rgb(t.colors.muted))
                                    .child(subtitle),
                            ),
                    )
            })
            .collect::<Vec<_>>();
        if self.side_overlay && self.ask_open {
            return div()
                .w(px(self.sidebar_w()))
                .h_full()
                .pt(px(self.workspace_top_inset()))
                .px(px(10.))
                .pb(px(10.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_between()
                        .px(px(8.))
                        .child("Review steps")
                        .child(
                            components::icon_button(t, "steps-close", Icon::X, false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.dispatch(KeyAction::ToggleSidebar, cx)
                                }),
                            ),
                        ),
                )
                .child(
                    div()
                        .id("overlay-steps")
                        .track_scroll(&self.steps_scroll)
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(steps),
                );
        }
        let panel = div()
            .w(px(self.sidebar_w()))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .pt(px({
                // Split panes already sit below the title bar. Center the return
                // control on the tab row, or align with the compact diff edge.
                let outer = if split && self.sidebar_shown() {
                    chrome::TITLEBAR_HEIGHT + 1.
                } else {
                    0.
                };
                let height = if summary {
                    OVERVIEW_HEIGHT
                } else {
                    scale::CONTROL_MD
                };
                let center = if self.compact_review() && !self.ask_open {
                    0.
                } else {
                    (workspace::REVIEW_HEADER_H - height) / 2.
                };
                self.workspace_top_inset() - outer + center
            }))
            .px(px(12.))
            .pb(px(10.))
            .gap(px(if short { 6. } else { 8. }))
            .when(!split, |d| d.bg(rgba(t.colors.panel)))
            .when(split, |d| {
                d.rounded(px(card_radius()))
                    .border_1()
                    .border_color(rgba(t.colors.hairline))
                    .bg(rgb(t.colors.surface))
            });
        if summary {
            return panel
                .child(self.overview_row(true))
                .child(self.render_summary_pane(cx));
        }
        panel
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .px(px(4.))
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .gap(px(9.))
                            .items_center()
                            .child(gpui::img("AppIcon.svg").size(px(26.)))
                            .child(
                                div()
                                    .text_size(components::fs(18.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Pinchline"),
                            ),
                    )
                    .child(
                        components::icon_button(t, "sidebar-search", Icon::Search, false)
                            .tooltip(components::tooltip(
                                t,
                                "Find in review",
                                Some(&self.kl(KeyAction::Filter)),
                            ))
                            .on_click(
                                cx.listener(|this, _, _, cx| this.dispatch(KeyAction::Filter, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(if short { 4. } else { 9. }))
                    .p(px(11.))
                    .rounded(px(11.))
                    .bg(rgba(t.colors.glass_subtle))
                    .border_1()
                    .border_color(rgba(t.colors.hairline))
                    .text_size(components::fs(12.))
                    .text_color(rgb(t.colors.muted))
                    .child(
                        div()
                            .flex()
                            .gap(px(7.))
                            .items_center()
                            .child(components::icon(
                                if self.s.pr.is_some() {
                                    Icon::GitPullRequest
                                } else {
                                    Icon::GitBranch
                                },
                                15.,
                                t.colors.muted,
                            ))
                            .child(div().flex_1().min_w_0().truncate().child(repo))
                            .child(
                                div()
                                    .text_color(rgb(t.colors.success))
                                    .child(format!("+{added}")),
                            )
                            .child(
                                div()
                                    .text_color(rgb(t.colors.deletion))
                                    .child(format!("−{deleted}")),
                            ),
                    )
                    .child(
                        div()
                            .line_clamp(if short { 1 } else { 2 })
                            .text_ellipsis()
                            .text_size(components::fs(15.))
                            .line_height(components::fs(21.))
                            .text_color(rgb(t.colors.ink))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .id("review-title")
                            .tooltip(components::tooltip(
                                t,
                                &self.s.pr.as_ref().map_or_else(
                                    || {
                                        format!(
                                            "{} · {}",
                                            home_relative(&self.s.repo),
                                            self.s.target
                                        )
                                    },
                                    |d| {
                                        format!(
                                            "{title}  {}",
                                            markdown::excerpt(&d.body)
                                                .chars()
                                                .take(140)
                                                .collect::<String>()
                                        )
                                    },
                                ),
                                None,
                            ))
                            .child(title),
                    )
                    .map(|d| match self.s.importance() {
                        agent::style::Importance::Normal => d,
                        agent::style::Importance::Important => {
                            d.child(pill(t, "Important", t.colors.note_fg))
                        }
                        agent::style::Importance::Critical => {
                            d.child(pill(t, "Critical", t.colors.deletion))
                        }
                    })
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(format!(
                                "{done} of {count} {} reviewed",
                                if count == 1 { "file" } else { "files" }
                            ))
                            .child(format!("{pct}%")),
                    )
                    .map(|d| {
                        if self.s.steps.len() > 32 {
                            d.child(components::progress_bar(
                                t,
                                self.progress().fraction() as f32,
                            ))
                        } else {
                            d.child(
                                div()
                                    .flex()
                                    .gap(px(3.))
                                    .children((0..self.s.steps.len()).map(|i| {
                                        div().flex_1().child(components::progress_bar(
                                            t,
                                            self.step_fraction(i),
                                        ))
                                    })),
                            )
                        }
                    }),
            )
            .child(self.overview_row(false))
            .child(
                div()
                    .px(px(6.))
                    .text_size(components::fs(11.))
                    .text_color(rgb(t.colors.muted))
                    .child("REVIEW STEPS"),
            )
            .child(
                div()
                    .id("steps")
                    .relative()
                    .track_scroll(&self.steps_scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .children(steps),
            )
            .child(
                div()
                    .id("sidebar-file")
                    .cursor_pointer()
                    .flex_none()
                    .px(px(8.))
                    .flex()
                    .gap(px(8.))
                    .items_center()
                    .text_color(rgb(t.colors.muted))
                    .text_size(components::fs(13.))
                    .child(components::icon(Icon::List, 16., t.colors.muted))
                    .child(div().flex_1().child("Go to a file"))
                    .child(self.keycap(&self.kl(KeyAction::FindFile)))
                    .on_click(cx.listener(|this, _, _, cx| this.dispatch(KeyAction::FindFile, cx))),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .border_t_1()
                    .border_color(rgba(t.colors.hairline))
                    .pt(px(8.))
                    .px(px(5.))
                    .gap(px(8.))
                    .items_center()
                    .when_some(self.viewer.as_ref(), |d, login| {
                        d.child(self.user_avatar(login, 25.))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(components::fs(14.))
                            .child(self.viewer.clone().unwrap_or_else(|| "Settings".into())),
                    )
                    .child(
                        components::icon_button(
                            t,
                            "sidebar-settings",
                            Icon::SlidersHorizontal,
                            false,
                        )
                        .tooltip(components::tooltip(
                            t,
                            "Settings",
                            Some(&self.kl(KeyAction::Settings)),
                        ))
                        .on_click(cx.listener(|this, _, _, cx| this.open_settings(cx))),
                    ),
            )
    }

    /// Keep step navigation visible while the sidebar is collapsed.
    pub(super) fn render_rail(&self, step: usize, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.theme;
        let steps = self.s.steps.iter().enumerate().map(|(i, step_info)| {
            let (done, total) = self.step_done(i);
            let complete = done == total && total > 0;
            let cur = i == step;
            div()
                .id(("rail-step", i))
                .tooltip(components::tooltip(t, &step_info.title, None))
                .cursor_pointer()
                .size(px(28.))
                .flex_none()
                .rounded(px(crate::settings::rr(6.)))
                .flex()
                .items_center()
                .justify_center()
                .text_size(crate::components::fs(13.))
                .when(cur, |d| {
                    d.bg(rgb(t.colors.accent))
                        .text_color(rgb(t.colors.brand_fg))
                })
                .when(!cur, |d| {
                    d.text_color(rgb(if complete {
                        t.colors.success
                    } else {
                        t.colors.muted
                    }))
                    .hover(|d| d.bg(rgba(t.colors.glass_hover)))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.go_step(i as isize - this.nav.step as isize);
                    cx.notify();
                }))
                .child(if complete && !cur {
                    "✓".to_string()
                } else {
                    (i + 1).to_string()
                })
        });
        let steps: Vec<_> = steps.collect();
        div()
            .w(px(RAIL_W))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .pt(px(
                chrome::TITLEBAR_HEIGHT + (workspace::REVIEW_HEADER_H - 26.) / 2.
            ))
            .pb(px(11.))
            .bg(rgba(t.colors.panel))
            .child(gpui::img("AppIcon.svg").size(px(26.)))
            .child(
                div()
                    .w(px(24.))
                    .h(px(1.))
                    .bg(rgba(t.colors.hairline_strong)),
            )
            .child(
                div()
                    .id("rail-steps")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.))
                    .children(steps),
            )
            .child(
                components::icon_button(t, "rail-settings", Icon::Settings, false)
                    .tooltip(components::tooltip(t, "Settings", None))
                    .on_click(cx.listener(|this, _, _, cx| this.open_settings(cx))),
            )
    }

    /// One toggle for the step list and summary, with note counts by category.
    fn overview_row(&self, summary: bool) -> gpui::Div {
        let t = &self.theme;
        let marks = if summary { vec![] } else { self.note_counts() };
        div().child(
            div()
                .id("read-description")
                .cursor_pointer()
                .on_click(|_, w, cx| crate::chrome::send(w, Box::new(ReadDescriptionAct), cx))
                .h(px(OVERVIEW_HEIGHT))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(crate::settings::rr(8.)))
                .bg(rgb(t.colors.sunken2))
                .border_1()
                .border_color(rgba(t.colors.hairline))
                .hover(|d| d.bg(rgba(t.colors.glass_hover)))
                .text_size(crate::components::fs(13.))
                .child(components::icon(
                    if summary {
                        Icon::ArrowLeft
                    } else {
                        Icon::Sparkles
                    },
                    16.,
                    t.colors.ink,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(rgb(t.colors.ink))
                        .child(if summary && !(self.sidebar && self.sidebar_room()) {
                            "Close summary"
                        } else if summary {
                            "Back to steps"
                        } else {
                            "AI summary"
                        }),
                )
                .children(marks.into_iter().map(|(count, color)| {
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .text_color(rgb(color))
                        .child(div().size(px(7.)).rounded_full().bg(rgb(color)))
                        .child(count.to_string())
                }))
                .child(components::keycap(t, self.kl(KeyAction::ReadDescription))),
        )
    }
}

fn summary_width(window: f32, ask: f32) -> f32 {
    (window * 0.24)
        .clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W)
        .min((window - ask - 460.).max(212.))
}

#[cfg(test)]
mod summary_tests {
    use super::*;
    #[test]
    fn dock_matches_steps_when_they_fit() {
        for (window, ask) in [(860., 0.), (1160., 414.), (1440., 414.), (1920., 0.)] {
            assert_eq!(
                summary_width(window, ask),
                (window * 0.24).clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W)
            );
        }
    }
    #[test]
    fn leaves_space_for_code_on_compact_windows() {
        for (window, ask) in [(620., 0.), (840., 302.), (950., 342.)] {
            assert!(window - ask - summary_width(window, ask) >= 320.);
        }
    }
}
