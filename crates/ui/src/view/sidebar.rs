use super::*;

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
        let ask = self.ask_open;
        !self.narrow && !(ask && self.win_w - self.sidebar_w() - ASK_W < MAIN_MIN_W)
    }

    /// The full sidebar, not the rail: wanted (⌘B) and room for it.
    pub(super) fn sidebar_shown(&self) -> bool {
        !self.sidebar_hidden && self.sidebar && self.sidebar_room()
    }

    /// ⌘B and the rail's button: show or hide the sidebar beside the diff, or,
    /// with no room for that, open it over the diff and close it again
    /// (T-134: the button used to do nothing in a narrow window).
    pub(super) fn toggle_sidebar(&mut self) {
        if std::mem::take(&mut self.sidebar_hidden) {
            self.sidebar = true;
            self.side_overlay = !self.sidebar_room();
        } else if self.sidebar_room() {
            self.sidebar = !self.sidebar;
        } else {
            self.side_overlay = !self.side_overlay;
        }
    }

    fn hide_sidebar_button(&self, id: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        let t = &self.theme;
        chrome::no_drag(
            components::icon_button(t, id, Icon::X, false)
                .tooltip(components::tooltip(
                    t,
                    "Hide sidebar and step numbers",
                    None,
                ))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.side_overlay = false;
                    this.sidebar_hidden = true;
                    cx.notify();
                })),
        )
    }

    /// The sidebar's width for this window (T-120).
    pub(super) fn sidebar_w(&self) -> f32 {
        (self.win_w * 0.24)
            .clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W)
            .min(self.win_w)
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
        let summary = self.summary_open
            && matches!(
                self.nav.screen,
                Screen::Workspace {
                    tab: Tab::Changes,
                    ..
                }
            );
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
        div()
            .w(px(self.sidebar_w()))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .pt(px(self.workspace_top_inset()))
            .px(px(12.))
            .pb(px(10.))
            .gap(px(if short { 6. } else { 12. }))
            .when(!split, |d| d.bg(rgba(t.colors.panel)))
            .when(split, |d| {
                d.rounded(px(card_radius()))
                    .border_1()
                    .border_color(rgba(t.colors.hairline))
                    .bg(rgb(t.colors.surface))
            })
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .px(px(4.))
                    .gap(px(8.))
                    .child(
                        div()
                            .id("queue-return")
                            .flex()
                            .flex_1()
                            .gap(px(9.))
                            .items_center()
                            .cursor_pointer()
                            .tooltip(components::tooltip(t, "Review queue", None))
                            .child(gpui::img("AppIcon.svg").size(px(26.)))
                            .child(
                                div()
                                    .text_size(components::fs(18.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Pinchline"),
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.go_to_queue(cx))),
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
            .child(self.overview_row(summary))
            .map(|d| {
                if summary {
                    d.child(self.render_summary_pane(cx))
                } else {
                    d.child(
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
                }
            })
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

    /// The collapsed sidebar (T-112): back to the queue, one dot per step
    /// (number, ✓ when done, mint when current; click to go there) and the
    /// button that opens the sidebar again.
    pub(super) fn render_rail(&self, step: usize, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.theme;
        let steps = self.s.steps.iter().enumerate().map(|(i, _)| {
            let (done, total) = self.step_done(i);
            let complete = done == total && total > 0;
            let cur = i == step;
            div()
                .id(("rail-step", i))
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
        let icon_button = |id: &'static str, icon: Icon, tip: &'static str, key: Option<String>| {
            div()
                .id(id)
                .tooltip(components::tooltip(t, tip, key.as_deref()))
                .cursor_pointer()
                .p(px(6.))
                .rounded(px(crate::settings::rr(8.)))
                .hover(|d| d.bg(rgba(t.colors.glass_hover)))
                .child(components::icon(icon, 16., t.colors.muted))
        };
        div()
            .w(px(RAIL_W))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .pt(px(self.workspace_top_inset()))
            .pb(px(12.))
            .bg(rgba(t.colors.panel))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(chrome::no_drag(
                        icon_button(
                            "rail-open",
                            Icon::PanelLeft,
                            "Show the sidebar",
                            Some(self.keymap.label(KeyAction::ToggleSidebar)),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.sidebar_room() {
                                this.sidebar = true;
                            } else {
                                this.side_overlay = true;
                            }
                            cx.notify();
                        })),
                    ))
                    .child(self.hide_sidebar_button("hide-rail", cx)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(self.history_button(
                        "rail-back",
                        Icon::ArrowLeft,
                        self.history.target(-1, &self.open).is_some(),
                        -1,
                        cx,
                    ))
                    .child(self.history_button(
                        "rail-forward",
                        Icon::ArrowRight,
                        self.history.target(1, &self.open).is_some(),
                        1,
                        cx,
                    )),
            )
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
    }

    /// One toggle for the step list and summary, with note counts by category.
    fn overview_row(&self, summary: bool) -> gpui::Div {
        let t = &self.theme;
        let marks = self.note_counts();
        div().child(
            div()
                .id("read-description")
                .cursor_pointer()
                .on_click(|_, w, cx| crate::chrome::send(w, Box::new(ReadDescriptionAct), cx))
                .h(px(34.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(crate::settings::rr(8.)))
                .bg(rgba(components::with_alpha(t.colors.brand, 0x24)))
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
                    t.colors.brand,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(rgb(t.colors.ink))
                        .child(if summary {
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
