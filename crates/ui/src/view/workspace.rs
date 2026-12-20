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
        // A file control targets the diff even when the Ask input owns the keys.
        if self.composing == Some(Field::Ask) {
            self.workspace_key(key);
        } else {
            self.dispatch(key, cx);
        }
        cx.notify();
    }

    /// A click on a workspace tab: what its key does.
    pub(super) fn select_tab(&mut self, tab: Tab) {
        self.side_overlay = false;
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
                            .px(px(if self.review_width() < 460. { 6. } else { 12. }))
                            .py(px(6.))
                            .rounded(px(8.))
                            .font_family("OpenMono")
                            .text_size(
                                components::fs(13.).min(px((self.review_width() - 70.) / 20.)),
                            )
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
    }

    pub(super) fn render_workspace(&self, tab: Tab, cx: &mut Context<Self>) -> gpui::Div {
        let step = self.nav.step;
        let footer = if tab == Tab::Changes && step < self.s.steps.len() {
            self.diff_footer(cx)
        } else if self.ask_open && self.key_bar_shown() {
            Some(
                div()
                    .flex()
                    .items_center()
                    .h(px(changes::FOOTER_H))
                    .child(self.key_btn(
                        "footer-steps",
                        &self.kl(KeyAction::ToggleSidebar),
                        "steps",
                        KeyAction::ToggleSidebar,
                        cx,
                    ))
                    .child(self.key_btn(
                        "footer-help",
                        &self.kl(KeyAction::Help),
                        "keys",
                        KeyAction::Help,
                        cx,
                    )),
            )
        } else {
            None
        };
        let compact = self.compact_review() && !self.ask_open;
        let inset = if compact { 6. } else { 10. };
        let ask_width = self.ask_width();
        let main = match tab {
            Tab::Changes => self.render_changes(step, footer.is_some(), cx),
            Tab::Conversation => self.render_conversation(),
            Tab::Verdict => self.render_verdict(cx),
        };
        let style = crate::settings::get().pane_style;
        let divider = !self.compact_review() && style.as_deref() == Some("divider");
        let split = self.sidebar_shown() && style.as_deref() == Some("split");

        div()
            .relative()
            .flex()
            .size_full()
            .map(|d| {
                if self.compact_review() && !self.summary_docked() {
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
                    .pb(px(if footer.is_some() { 2. } else { 10. }))
                    .when(divider, |d| {
                        d.relative().child(
                            div()
                                .absolute()
                                .left_0()
                                // The narrow rail ends inside the window controls.
                                .top(px(if self.sidebar_shown() {
                                    0.
                                } else {
                                    chrome::TITLEBAR_HEIGHT
                                }))
                                .bottom_0()
                                .w(px(1.))
                                .bg(rgba(self.theme.colors.hairline_strong)),
                        )
                    })
                    .px(px(inset))
                    .pt(px(self.workspace_top_inset()))
                    .flex()
                    .flex_col()
                    .when(!compact, |d| d.child(self.render_folder_tabs(tab, cx)))
                    // One row owns both panel edges, including when a tab has no footer.
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .gap(px(inset))
                            .when(self.stack_ask(), |d| d.flex_col())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .when(!self.stack_ask(), |d| d.h_full())
                                    .rounded(px(card_radius()))
                                    .border_1()
                                    .border_color(rgba(self.theme.colors.hairline))
                                    .bg(rgb(self.theme.colors.surface))
                                    .p(px(8.))
                                    .child(main),
                            )
                            .when(self.ask_open, |d| d.child(self.render_ask())),
                    )
                    .when_some(footer, |d, f| {
                        d.child(div().flex_none().pr(px(ask_width)).child(f))
                    }),
            )
            .when(self.side_overlay && !self.sidebar_shown(), |d| {
                d.child(
                    div()
                        .id("side-backdrop")
                        .absolute()
                        .top_0()
                        .left_0()
                        .right(px(ask_width))
                        .bottom_0()
                        .bg(rgba(components::with_alpha(self.theme.colors.sunken, 0x66)))
                        .occlude()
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
                        .occlude()
                        .child(self.render_sidebar(step, cx)),
                )
            })
    }

    pub(super) fn summary_docked(&self) -> bool {
        self.summary_open
            && matches!(
                self.nav.screen,
                Screen::Workspace {
                    tab: Tab::Changes,
                    ..
                }
            )
    }
    pub(super) fn stack_ask(&self) -> bool {
        self.ask_open && self.summary_docked() && self.win_w < 840.
    }

    /// Horizontal space reserved for Ask, including the gap.
    pub(super) fn ask_width(&self) -> f32 {
        if self.ask_open && !self.stack_ask() {
            ask_width(self.win_w)
        } else {
            0.
        }
    }

    pub(super) fn review_width(&self) -> f32 {
        let sidebar = if self.sidebar_shown() {
            self.sidebar_w()
                + if crate::settings::get().pane_style.as_deref() == Some("split") {
                    8.
                } else {
                    0.
                }
        } else if self.compact_review() {
            0.
        } else {
            RAIL_W
        };
        (self.win_w - sidebar - self.ask_width()).max(0.)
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

fn ask_width(window: f32) -> f32 {
    (window * 0.36).clamp(270., 414.).min(window * 0.44).round()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ask_leaves_room_for_the_review() {
        for (window, ask) in [
            (620., 270.),
            (860., 310.),
            (950., 342.),
            (1080., 389.),
            (1440., 414.),
        ] {
            assert_eq!(ask_width(window), ask);
            let rail = if window < NARROW_W { 0. } else { RAIL_W };
            assert!(window - rail - ask >= 350.);
        }
    }
}
