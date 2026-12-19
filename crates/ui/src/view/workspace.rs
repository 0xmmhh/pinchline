use super::*;

pub(super) const REVIEW_HEADER_H: f32 = 44.;

impl AppView {
    /// Title-bar tabs for the current navigation state.
    /// A click on a key of a diff row: put the cursor on that change and do
    /// what the key does (T-156).
    pub(super) fn row_action(&mut self, a: diffview::RowAction, cx: &mut Context<Self>) {
        use diffview::RowAction as R;
        let (h, key) = match a {
            R::Review(h, approved) => (
                h,
                if approved {
                    KeyAction::UndoApprove
                } else {
                    KeyAction::Approve
                },
            ),
            R::Toggle(h) => (h, KeyAction::ToggleFold),
            R::GapAbove(h) => (h, KeyAction::ExpandAbove),
            R::GapBelow(h) => (h, KeyAction::ExpandBelow),
        };
        if h != self.hunk_cur {
            self.hunk_cur = h;
            self.line_cur = 0;
            self.ext_cur = None;
        }
        self.dispatch(key, cx);
        cx.notify();
    }

    pub(super) fn close_overlay_ask(&mut self) {
        if self.ask_open && self.ask_overlays() {
            self.ask_open = false;
            if self.composing == Some(Field::Ask) {
                self.composing = None;
                self.focus_field = Some(None);
            }
        }
    }

    /// A click on a workspace tab: what its key does.
    pub(super) fn select_tab(&mut self, tab: Tab) {
        self.close_overlay_ask();
        match tab {
            Tab::Changes => self.nav.set_tab(Tab::Changes),
            Tab::Conversation => self.workspace_key(KeyAction::ConversationTab),
            Tab::Verdict => self.workspace_key(KeyAction::VerdictTab),
        }
    }

    pub(super) fn compact_review(&self) -> bool {
        self.narrow
    }

    /// Shared top edge for the workspace and the Ask card, below Windows chrome.
    pub(super) fn workspace_top_inset(&self) -> f32 {
        if matches!(self.nav.screen, Screen::Workspace { .. }) && !self.compact_review() {
            chrome::TITLEBAR_HEIGHT
        } else if self.win_h < 630. {
            42.
        } else {
            52.
        }
    }

    fn render_folder_tabs(&self, tab: Tab, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.theme;
        div()
            .flex_none()
            .flex()
            .h(px(REVIEW_HEADER_H))
            .items_center()
            .children(
                // Finishing the review is a tab of its own: "Code" stayed
                // lit over it (UI review 2026-12-15, J).
                [Tab::Changes, Tab::Conversation, Tab::Verdict]
                    .into_iter()
                    .filter(|x| *x != Tab::Verdict || self.s.pr.is_some() || tab == Tab::Verdict)
                    .enumerate()
                    .map(|(index, x)| {
                        let active = x == tab;
                        let enabled = x != Tab::Conversation || self.s.pr.is_some();
                        div()
                            .id(("folder-tab", index))
                            .flex_none()
                            .px(px(if self.win_w < 720. { 8. } else { 12. }))
                            .py(px(6.))
                            .rounded(px(8.))
                            .font_family("OpenMono")
                            .text_size(components::fs(13.))
                            .when(active, |d| d.bg(rgb(t.colors.sunken2)))
                            .when(enabled && !active, |d| {
                                d.hover(|d| d.bg(rgba(t.colors.glass_hover)))
                            })
                            .text_color(rgb(if active {
                                t.colors.ink
                            } else if enabled {
                                t.colors.muted
                            } else {
                                t.colors.faint
                            }))
                            .child(if x == Tab::Verdict {
                                "Finish review"
                            } else {
                                x.label()
                            })
                            .when(enabled, |d| {
                                d.cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select_tab(x);
                                        cx.notify();
                                    }))
                            })
                            .when(!enabled, |d| {
                                d.tooltip(components::tooltip(
                                    t,
                                    "Conversation is only available for GitHub pull requests",
                                    None,
                                ))
                            })
                    }),
            )
            .gap(px(4.))
            .child(div().flex_1())
            .child(self.review_tools(cx))
    }

    pub(super) fn render_workspace(&self, tab: Tab, cx: &mut Context<Self>) -> gpui::Div {
        let step = self.nav.step;
        let footer = (tab == Tab::Changes && step < self.s.steps.len())
            .then(|| self.diff_footer(cx))
            .flatten();
        let ask_bottom = if footer.is_some()
            && self.compact_review()
            && !self.in_composer()
            && self.visual.is_none()
            && self.search().is_none()
        {
            40.
        } else {
            changes::FOOTER_H + 2.
        };
        let main = match tab {
            Tab::Changes => self.render_changes(step, footer.is_some(), cx),
            Tab::Conversation => self.render_conversation(),
            Tab::Verdict => self.render_verdict(cx),
        };
        let tabs = self.render_folder_tabs(tab, cx);
        let style = crate::settings::get().pane_style;
        let divider = self.sidebar_shown() && style.as_deref() == Some("divider");
        let split = self.sidebar_shown() && style.as_deref() == Some("split");
        let summary_overlay = self.summary_open && tab == Tab::Changes && !self.sidebar_shown();
        div()
            .relative()
            .flex()
            .size_full()
            .map(|d| {
                if self.compact_review() {
                    return d;
                }
                let shown = self.sidebar_shown();
                if shown {
                    d.child(
                        div()
                            .flex_none()
                            .h_full()
                            .when(split, |d| {
                                d.pl(px(8.)).pt(px(chrome::TITLEBAR_HEIGHT)).pb(px(8.))
                            })
                            .child(self.render_sidebar(step, cx)),
                    )
                } else {
                    d.child(self.render_rail(step, cx))
                }
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pb(px(if footer.is_some() { 2. } else { 12. }))
                    .when(divider, |d| {
                        d.border_l_1()
                            .border_color(rgba(self.theme.colors.hairline_strong))
                    })
                    .px(px(if self.compact_review() {
                        6.
                    } else if divider {
                        0.
                    } else {
                        10.
                    }))
                    .pt(px(self.workspace_top_inset()))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .when(!self.compact_review(), |d| d.child(tabs))
                            .child(crate::transitions::probe(&self.tabs_spot)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .when(!divider, |d| {
                                d.rounded(px(card_radius()))
                                    .border_1()
                                    .border_color(rgba(self.theme.colors.hairline))
                            })
                            .bg(rgb(self.theme.colors.surface))
                            .p(px(8.))
                            .child(main),
                    )
                    .children(footer),
            )
            // No room beside the diff: the sidebar opens over it; a click
            // outside, esc or picking a step closes it (T-134). It covers the
            // rail too: beside it, the steps and buttons showed twice (T-208).
            .when(
                (self.side_overlay || summary_overlay) && !self.sidebar_shown(),
                |d| {
                    d.child(
                        div()
                            .id("side-backdrop")
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .h_full()
                            .bg(rgba(components::with_alpha(self.theme.colors.sunken, 0x66)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.side_overlay = false;
                                this.close_summary();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .h_full()
                            .bg(rgb(self.theme.colors.surface))
                            .border_r_1()
                            .border_color(rgba(self.theme.colors.hairline))
                            .shadow_lg()
                            .child(self.render_sidebar(step, cx)),
                    )
                },
            )
            // The Ask panel docks on the right; the diff narrows (D). With
            // no room for both, it lies over the diff instead (T-116).
            .when(self.ask_open, |d| {
                if self.ask_overlays() {
                    d.child(
                        div()
                            .absolute()
                            .top_0()
                            .right_0()
                            .h_full()
                            .w(px(ASK_W))
                            // The panel is glass; over the diff it needs a
                            // solid layer or the text underneath shows
                            // through (T-126).
                            .child(
                                div()
                                    .absolute()
                                    .top(px(self.ask_top()))
                                    .bottom(px(ask_bottom))
                                    .left_0()
                                    .right(px(12.))
                                    .rounded(px(card_radius()))
                                    .bg(rgb(self.theme.colors.surface)),
                            )
                            .child(self.render_ask(ask_bottom)),
                    )
                } else {
                    d.child(self.render_ask(ask_bottom))
                }
            })
    }

    pub(super) fn sync_layout(&mut self, window: &mut Window) {
        if !self.start_when_ready {
            self.history.observe(&self.nav.screen, &self.open);
        }
        // A jump to a note: aim at the middle each frame until the layout
        // has caught up with the step change or unfold.
        if self.center_note > 0 {
            self.center_note -= 1;
            self.follow = false;
            if let Some(target) = self.note_center_offset() {
                motion::scroll_to(&self.scroll, -target);
            }
            window.request_animation_frame();
        }
        if self.follow {
            self.follow = false;
            if let Some(line_top) = self.cursor_line_top() {
                // Keep an open composer under the line in view too (T-118).
                let composer =
                    self.composer_at == Some((self.nav.step, self.hunk_cur, self.line_cur));
                let (offset, height) = self.annotation_bounds().unwrap_or((0., rows::LINE_H));
                let target = motion::follow_offset(
                    f32::from(self.scroll.offset().y),
                    line_top + offset,
                    if composer {
                        self.composer_height()
                    } else {
                        height
                    },
                    f32::from(self.scroll.bounds().size.height),
                    f32::from(self.scroll.max_offset().y),
                    0.25,
                );
                motion::scroll_to(&self.scroll, target);
            }
        }
        let seen_pending = self.track_seen();
        if std::env::var_os("PINCHLINE_PROFILE").is_some()
            && let Some(line_top) = self.cursor_line_top()
        {
            let offset = f32::from(self.scroll.offset().y);
            let cards = self.card_models(self.nav.step);
            let viewport = self.scroll.bounds();
            let layout: Vec<String> = (0..cards.len())
                .filter_map(|c| {
                    let b = self.scroll.bounds_for_item(c)?;
                    Some(format!(
                        "{}:{:.0}+{:.0}/{:.0}",
                        c,
                        f32::from(b.top() - viewport.top()),
                        f32::from(b.size.height),
                        cards[c].header_h() + cards[c].body_height()
                    ))
                })
                .collect();
            eprintln!("pinchline: cards {}", layout.join(" "));
            eprintln!(
                "pinchline: follow line={} cursor_y={:.0} offset={:.0} heading={:.0} view_h={:.0} max={:.0}",
                self.line_cur,
                line_top + offset,
                offset,
                f32::from(self.scroll.offset().y),
                f32::from(self.scroll.bounds().size.height),
                f32::from(self.scroll.max_offset().y)
            );
        }
        if seen_pending {
            window.request_animation_frame();
        }
    }
}
