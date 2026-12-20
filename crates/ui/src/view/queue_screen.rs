use super::*;

impl AppView {
    /// Scroll the queue so the selected row is on screen (T-124), from the
    /// rows' last painted places.
    pub(super) fn queue_follow_selection(&mut self) {
        if self.github && !self.queue_split() {
            self.inline_collapsed = true;
            self.align_queue_row.set(true);
            return;
        }
        let Some(i) = self.queue.selected_row_index() else {
            return;
        };
        let Some(mut row) = self.queue_rows.borrow().get(i).copied() else {
            return;
        };
        row.origin.y += self.queue_scroll.offset().y;
        keep_in_view(&self.queue_scroll, row);
    }

    /// `Queue N` in the sidebar: open PRs plus the local review.
    pub(super) fn sync_queue_count(&mut self) {
        self.nav.queue_count = self.queue.count() + usize::from(self.queue.has_local);
    }

    /// Fetch the queue from GitHub on the background executor, then save it
    /// to the cache and show it. Failures keep whatever is on screen.
    pub(super) fn refresh_queue(&mut self, cx: &mut Context<Self>) {
        if !self.github || self.refreshing.is_some() {
            return;
        }
        self.preview_for = None;
        self.preview_gen = self.preview_gen.wrapping_add(1);
        for preview in self.previews.values_mut() {
            preview.generation = preview.generation.wrapping_add(1);
            preview.fetching = false;
            preview.fetched = false;
            preview.ci = None;
        }
        let started = Instant::now();
        self.refreshing = Some(started);
        cx.notify();
        if let QueueStatus::Failed(_) = self.queue.status {
            self.queue.status = QueueStatus::Loading;
        }
        let fetch = cx.background_executor().spawn(async move {
            GithubRest::new(SystemRunner).queue().map(|items| {
                if crate::worst::enabled() {
                    crate::worst::queue(items)
                } else {
                    items
                }
            })
        });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            // The rows and the toast show at once; only the "Refreshing"
            // spinner stays long enough to be seen when GitHub is quick.
            let _ = this.update(cx, |view, cx| {
                match result {
                    Ok(items) => {
                        if !crate::worst::enabled() {
                            let _ =
                                JsonCache::new(JsonCache::default_dir()).save(QUEUE_KEY, &items);
                        }
                        let n = items.len();
                        view.queue.set_items(crate::queue::for_review(items));
                        view.queue.status = QueueStatus::Fresh;
                        if matches!(view.nav.screen, Screen::Queue)
                            && !std::mem::take(&mut view.quiet_refresh)
                        {
                            let msg = match n {
                                1 => "Up to date, 1 pull request".to_string(),
                                n => format!("Up to date, {n} pull requests"),
                            };
                            view.show_toast(msg, cx);
                        }
                    }
                    Err(err) => view.queue.status = QueueStatus::Failed(err.to_string()),
                }
                view.sync_queue_count();
                cx.notify();
            });
            let shown = started.elapsed();
            if shown < Duration::from_millis(600) {
                cx.background_executor()
                    .timer(Duration::from_millis(600) - shown)
                    .await;
            }
            let _ = this.update(cx, |view, cx| {
                view.refreshing = None;
                cx.notify();
            });
        })
        .detach();
    }

    /// "Open PR from link…": the filter field, empty, ready for a paste (it
    /// opens a GitHub PR link as soon as one is in it).
    pub(super) fn open_pr_link(&mut self, cx: &mut Context<Self>) {
        self.drop_filter();
        self.dispatch(KeyAction::Filter, cx);
    }

    /// The queue is empty because GitHub is not set up here (no `gh` or not
    /// signed in): the empty queue offers Setup instead of a retry.
    pub(super) fn queue_needs_setup(&self) -> bool {
        self.github
            && self.queue.count() == 0
            && matches!(&self.queue.status, QueueStatus::Failed(e) if queue::needs_setup(e))
    }

    /// Whether the queue has any row to move to or open.
    fn queue_has_rows(&self) -> bool {
        self.queue.count() > 0 || self.queue.has_local
    }

    fn queue_clear(&self) -> bool {
        self.github
            && !self.queue_has_rows()
            && self.composing != Some(Field::Filter)
            && self.queue.filter.is_empty()
            && matches!(
                self.queue.status,
                QueueStatus::Fresh | QueueStatus::Cached(_)
            )
    }

    /// What the queue body says when it has no rows (T-091): loading,
    /// the error with what to do, or that nothing is waiting.
    pub(super) fn queue_placeholder(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if !self.queue.filter.is_empty() && self.queue.target().is_none() {
            return Some(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .mt(px(32.))
                    .gap(px(12.))
                    .child("No matches")
                    .child(
                        self.shortcut_button("filter-reset", "esc", "clear filter")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.drop_filter();
                                cx.notify();
                            })),
                    ),
            );
        }
        if self.queue.count() > 0 || (!self.github && self.queue.has_local) {
            return None;
        }
        let t = &self.theme;
        if self.queue_clear() {
            return Some(
                div().flex_1().flex().items_center().justify_center().child(
                    self.card()
                        .w_full()
                        .max_w(px(520.))
                        .p(px(24.))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(gpui::img("AppIcon.svg").size(px(38.)))
                        .child(
                            div()
                                .text_size(components::fs(21.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child("Your review queue is clear"),
                        )
                        .child(
                            div()
                                .text_color(rgb(t.colors.muted))
                                .child("No open pull requests need your review."),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(8.))
                                .child(
                                    components::button(
                                        t,
                                        "empty-refresh",
                                        ButtonKind::Primary,
                                        None,
                                        "Refresh queue",
                                        Some(&self.kl(KeyAction::Refresh)),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| this.refresh_queue(cx))),
                                )
                                .child(
                                    components::button(
                                        t,
                                        "empty-link",
                                        ButtonKind::Ghost,
                                        None,
                                        "Open PR from link…",
                                        None,
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| this.open_pr_link(cx))),
                                )
                                .child(
                                    components::button(
                                        t,
                                        "empty-local",
                                        ButtonKind::Ghost,
                                        None,
                                        "Open local repository…",
                                        None,
                                    )
                                    .on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.pick_local_repository(cx)
                                        }),
                                    ),
                                )
                                .children(self.update_buttons(cx)),
                        ),
                ),
            );
        }
        let (title, detail) = match &self.queue.status {
            // --offline with nothing changed: say so instead of a blank body.
            _ if !self.github => (
                "No local changes".to_string(),
                format!(
                    "This window does not ask GitHub. Press {} to open a repository.",
                    self.kl(KeyAction::OpenLocal)
                ),
            ),
            QueueStatus::Loading => (
                format!("{} Loading pull requests…", components::spinner()),
                "Asking GitHub for your PRs and the ones waiting for your review.".to_string(),
            ),
            QueueStatus::Failed(e) if self.queue_needs_setup() && queue::gh_missing(e) => (
                "Install the GitHub CLI".to_string(),
                "Pinchline reaches GitHub through the GitHub CLI (gh), which is not on this computer."
                    .to_string(),
            ),
            QueueStatus::Failed(_) if self.queue_needs_setup() => (
                "Sign in to GitHub".to_string(),
                "Pinchline lists your pull requests and posts your reviews through GitHub."
                    .to_string(),
            ),
            QueueStatus::Failed(e) => (
                "Could not load the queue".to_string(),
                format!(
                    "{}. Press {} to try again.",
                    queue::friendly_error(e).trim_end_matches('.'),
                    self.kl(KeyAction::Refresh)
                ),
            ),
            _ => (
                "Nothing waiting for you".to_string(),
                "No open pull requests are yours or ask for your review.".to_string(),
            ),
        };
        Some(
            div()
                .pt(px(40.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(crate::components::fs(20.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(div().text_color(rgb(t.colors.muted)).child(detail))
                // The full error under the short one, when the short one
                // leaves something out (user, 2026-12-07).
                .when_some(
                    match &self.queue.status {
                        QueueStatus::Failed(e)
                            if !self.queue_needs_setup()
                                && queue::friendly_error(e).trim() != e.trim() =>
                        {
                            Some(e.clone())
                        }
                        _ => None,
                    },
                    |d, e| {
                        d.child(
                            div()
                                .pt(px(8.))
                                .w_full()
                                .max_w(px(640.))
                                .child(self.error_details("queue-error", &e)),
                        )
                    },
                )
                .when(self.queue_needs_setup(), |d| {
                    let gh_missing = matches!(
                        &self.queue.status,
                        QueueStatus::Failed(e) if queue::gh_missing(e)
                    );
                    d.child(
                        div().pt(px(10.)).child(
                            components::button(
                                t,
                                "queue-sign-in",
                                ButtonKind::Primary,
                                None,
                                if gh_missing {
                                    "Set up GitHub"
                                } else {
                                    "Sign in with GitHub"
                                },
                                // ↵ opens the selected row when there is one
                                // (user, 2026-12-13: which does ↵ do?).
                                (!self.queue_has_rows())
                                    .then(|| self.kl(KeyAction::Confirm))
                                    .as_deref(),
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.open_setup(cx))),
                        ),
                    )
                }),
        )
    }

    /// Review queue (v1-01): a centered column under a glass header card,
    /// sections with counts, PR rows, and the key-hint bar bottom-left.
    pub(super) fn render_queue(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.theme;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let (status, status_color) = match &self.queue.status {
            QueueStatus::Loading => (
                format!("{} Loading pull requests…", components::spinner()),
                t.colors.muted,
            ),
            // The spinner on the right already says it (T-121).
            QueueStatus::Cached(_) if self.refreshing.is_some() && !self.quiet_refresh => {
                (String::new(), t.colors.faint)
            }
            QueueStatus::Cached(_) => (
                format!("{} Refreshing…", components::spinner()),
                t.colors.faint,
            ),
            QueueStatus::Fresh | QueueStatus::Offline => (String::new(), t.colors.faint),
            QueueStatus::Failed(e) => (queue::friendly_error(e), t.colors.deletion),
        };
        // With no rows yet the body says what is going on (loading, the
        // error and its fix); the header would only repeat it, or claim
        // "0 open pull requests" before GitHub has answered.
        let body_explains = self.github && self.queue.count() == 0;
        let (status, subtitle) = match self.queue.status {
            QueueStatus::Loading | QueueStatus::Failed(_) if body_explains => {
                (String::new(), String::new())
            }
            QueueStatus::Offline => (status, "local review".to_string()),
            _ => (status, String::new()),
        };
        let filtering = self.composing == Some(Field::Filter) || !self.queue.filter.is_empty();
        let split = self.queue_split() && self.queue_has_rows();
        let clear = self.queue_clear();
        let subtitle = if self.queue.filter.trim().is_empty() {
            subtitle
        } else {
            let n = self
                .queue
                .rows()
                .iter()
                .filter(|r| matches!(r, QueueRow::Item(_)))
                .count();
            format!("{n} matching \"{}\"", self.queue.filter.trim())
        };
        let header = div()
            .px(px(6.))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            // In a narrow window the status and error shorten, so the
            // right side stays inside the card (UI review 2026-12-16).
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(crate::components::fs(24.))
                            .line_height(crate::components::fs(36.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("Review queue"),
                    )
                    .when(!subtitle.is_empty() || !status.is_empty(), |d| {
                        d.child(
                            div()
                                .flex()
                                .gap(px(10.))
                                .min_w_0()
                                .text_size(crate::components::fs(15.))
                                .child(
                                    div()
                                        .flex_none()
                                        .text_color(rgb(t.colors.muted))
                                        .child(subtitle.clone()),
                                )
                                .when(!status.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_color(rgb(status_color))
                                            .child(status.clone()),
                                    )
                                }),
                        )
                    }),
            )
            // The right side balances the title: the spinner while GitHub
            // answers (T-116), or the filter key.
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    // The first load has its own message in the body.
                    .when(
                        self.refreshing.is_some()
                            && !self.quiet_refresh
                            && !matches!(self.queue.status, QueueStatus::Loading),
                        |d| {
                            d.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .text_size(crate::components::fs(14.))
                                    .text_color(rgb(t.colors.muted))
                                    .child(components::spinner())
                                    .child("Refreshing…"),
                            )
                        },
                    )
                    // Not while the filter is open: it is right below.
                    .when(self.queue_has_rows() && !filtering, |d| {
                        d.child(self.key_btn(
                            "queue-filter-top",
                            &self.kl(KeyAction::Filter),
                            "filter",
                            KeyAction::Filter,
                            cx,
                        ))
                    }),
            );
        let pick_local = cx.listener(|this, _, _, cx| this.pick_local_repository(cx));
        let open_pr_link = cx.listener(|this, _, _, cx| this.open_pr_link(cx));
        let placeholder = self.queue_placeholder(cx);
        let rows: Vec<gpui::Div> = self
            .queue
            .rows()
            .into_iter()
            .map(|row| match &row {
                QueueRow::Section { section, count } => div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(12.))
                    .pt(px(if split { 14. } else { 20. }))
                    .pb(px(if split { 6. } else { 8. }))
                    .child(components::section_label(t, queue::section_title(*section)))
                    // A small pill with the count: one size, centred, readable
                    // (a bare coloured digit sat on its own baseline, T-132).
                    .child(
                        div()
                            .min_w(px(20.))
                            .h(px(18.))
                            .px(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(crate::settings::pill()))
                            // "Waiting for you" is the one that asks for action: its
                            // count carries the accent (T-135).
                            .when(*section == Some(QueueSection::WaitingForYou), |d| {
                                d.bg(rgba(components::with_alpha(t.colors.ink, 0x2e)))
                                    .text_color(rgb(t.colors.ink))
                            })
                            .when(*section != Some(QueueSection::WaitingForYou), |d| {
                                d.bg(rgba(t.colors.glass_hover))
                                    .text_color(rgb(t.colors.ink))
                            })
                            .text_size(crate::components::fs(12.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(count.to_string()),
                    ),
                QueueRow::Local => {
                    let l = self.local_session();
                    self.queue_row(
                        row.clone(),
                        "queue-local",
                        self.queue.is_selected(&row),
                        components::avatar(
                            t,
                            &l.repo_name,
                            if split { 24. } else { 30. },
                            t.colors.ink,
                        ),
                        l.branch.clone(),
                        (
                            if l.hunks.is_empty() {
                                "no changes to review".to_string()
                            } else {
                                format!(
                                    "{}, {} changes in {} files",
                                    l.repo_name,
                                    l.hunks.len(),
                                    l.steps.len()
                                )
                            },
                            String::new(),
                        ),
                        l.target.clone(),
                        false,
                        split,
                        cx,
                    )
                }
                QueueRow::Item(i) => {
                    let it = &self.queue.items[*i];
                    let comments = match it.comments {
                        0 => String::new(),
                        1 => ", 1 comment".to_string(),
                        n => format!(", {} comments", queue::count(n.into())),
                    };
                    self.queue_row(
                        row.clone(),
                        gpui::ElementId::Name(format!("queue-{}", it.pr.key()).into()),
                        self.queue.is_selected(&row),
                        // The author's GitHub picture.
                        self.user_avatar(&it.author, 24.),
                        queue::plain_title(&it.title),
                        if split {
                            (it.pr.repo.clone(), format!(" #{}", it.pr.number))
                        } else {
                            (
                                format!("{}/{}", it.pr.owner, it.pr.repo),
                                format!(
                                    " #{}{}{}",
                                    it.pr.number,
                                    if it.author == it.pr.owner {
                                        String::new()
                                    } else {
                                        format!(", {}", it.author)
                                    },
                                    comments
                                ),
                            )
                        },
                        queue::relative_time(&it.updated_at, now),
                        it.is_draft,
                        split,
                        cx,
                    )
                    .when(
                        !split
                            && self.github
                            && self.queue.is_selected(&row)
                            && !self.inline_collapsed,
                        |d| d.child(self.inline_preview(&it.pr, cx)),
                    )
                }
                QueueRow::ShowOlder { section, hidden } => {
                    let section = *section;
                    div().child(
                        div()
                            .id(gpui::ElementId::Name(format!("older-{section:?}").into()))
                            .px(px(26.))
                            .py(px(8.))
                            .text_size(crate::components::fs(16.))
                            .text_color(rgb(t.colors.muted))
                            .cursor_pointer()
                            .hover(|d| d.text_color(rgb(t.colors.ink)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.queue.expand(section);
                                cx.notify();
                            }))
                            .child(format!("Show {hidden} older")),
                    )
                }
            })
            .collect();
        // One field: the magnifier and "esc clear" inside its single border
        // (UI review 2026-12-15, M). Beside the preview it is always there:
        // a click or `/` starts typing.
        let focused = self.composing == Some(Field::Filter);
        let filter_box = (filtering || split).then(|| {
            div()
                .id("queue-filter-box")
                .h(px(40.))
                .px(px(12.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(crate::settings::rr(10.)))
                .bg(rgba(t.colors.glass_surface))
                .border_1()
                .border_color(rgba(if focused {
                    components::with_alpha(t.colors.muted, 0xff)
                } else {
                    t.colors.hairline_strong
                }))
                .child(components::icon(Icon::Search, 15., t.colors.muted))
                .child(if filtering {
                    div().flex_1().min_w_0().children(
                        self.filter_field
                            .as_ref()
                            .map(|f| Textarea::new(f).appearance(false)),
                    )
                } else {
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(rgb(t.colors.faint))
                        .truncate()
                        .child(if self.win_w < 1120. {
                            "Filter pull requests"
                        } else {
                            "Filter by title, repository or author"
                        })
                })
                .child(if filtering {
                    div()
                        .id("filter-clear")
                        .cursor_pointer()
                        .child(self.hint("esc", "clear"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.drop_filter();
                            cx.notify();
                        }))
                        .into_any_element()
                } else {
                    components::keycap(t, self.kl(KeyAction::Filter)).into_any_element()
                })
                .when(!filtering, |d| {
                    d.cursor_pointer().on_click(
                        cx.listener(|this, _, _, cx| this.dispatch(KeyAction::Filter, cx)),
                    )
                })
        });
        // One row however narrow the window (UI review 2026-12-16): the
        // labels shorten to their first two words instead of wrapping.
        let open_buttons = div()
            .min_w_0()
            .flex()
            .gap(px(8.))
            // "Restart to update" / "What's new" in line with the rest.
            .children(self.update_buttons(cx))
            .child(
                components::fitted_button(
                    cx,
                    t,
                    "open-local-repository",
                    ButtonKind::Ghost,
                    None,
                    "Open local repository…",
                    Some(&self.kl(KeyAction::OpenLocal)),
                )
                .on_click(pick_local),
            )
            .when(self.github, |d| {
                d.child(
                    components::fitted_button(
                        cx,
                        t,
                        "open-pr-link",
                        ButtonKind::Ghost,
                        None,
                        "Open PR from link…",
                        Some(&self.kl(KeyAction::OpenPrLink)),
                    )
                    .on_click(open_pr_link),
                )
            })
            .when(
                split && matches!(self.queue.target(), Some(Target::Pr(_))),
                |d| d.child(self.github_action(cx)),
            );
        let align = self
            .align_queue_row
            .take()
            .then(|| self.queue.selected_row_index())
            .flatten();
        let anchor = self.queue_anchor.take();
        let selected = self.queue.selected_row_index();
        let rows_box = div()
            .on_children_prepainted({
                let rows_at = self.queue_rows.clone();
                let scroll = self.queue_scroll.clone();
                // Kept in content coordinates, so they stay right while the
                // list scrolls.
                move |bounds, window, _| {
                    let dy = scroll.offset().y;
                    // If the previous preview was above the clicked row, compensate
                    // for its removal so the disclosure stays under the pointer.
                    if let Some(y) = anchor
                        && let Some(b) = selected.and_then(|i| bounds.get(i))
                        && y != b.top()
                    {
                        let mut offset = scroll.offset();
                        offset.y = (dy + y - b.top()).min(px(0.));
                        scroll.set_offset(offset);
                        window.on_next_frame(|w, _| w.refresh());
                    }
                    // After collapsing, follow the new row only if it left the viewport.
                    if let Some(b) = align.and_then(|i| bounds.get(i)) {
                        keep_in_view(&scroll, *b);
                        window.on_next_frame(|w, _| w.refresh());
                    }
                    *rows_at.borrow_mut() = bounds
                        .into_iter()
                        .map(|mut b| {
                            b.origin.y -= dy;
                            b
                        })
                        .collect();
                }
            })
            .children(rows);
        let has_rows = self.queue.count() > 0 || self.queue.has_local;
        let key_bar = if !crate::settings::show_shortcuts() {
            div().h(px(10.)).flex_none()
        } else if self.start_when_ready {
            div().h(px(44.)).flex_none()
        } else {
            self.queue_key_bar(split, cx)
        };
        if split {
            // The list and the preview (user, 2026-12-15): the header is one
            // line, the open buttons on its right.
            let refreshing = self.refreshing.is_some()
                && !self.quiet_refresh
                && !matches!(self.queue.status, QueueStatus::Loading);
            let list_w = (self.win_w * 0.4).clamp(360., 520.);
            // The title, the count and the error share one baseline (UI
            // review 2026-12-16: the smaller text sat lower).
            let title = (crate::components::fs(24.), gpui::FontWeight::BOLD);
            let title_lh = crate::components::fs(32.);
            let small = crate::components::fs(14.);
            let small_lh = crate::components::baseline_line_height(
                cx,
                small,
                gpui::FontWeight::NORMAL,
                (title.0, title.1, title_lh),
            );
            return div()
                .size_full()
                .relative()
                .flex()
                .flex_col()
                .pt(px(self.workspace_top_inset() + 6.))
                .px(px(16.))
                .gap(px(12.))
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(16.))
                        .px(px(4.))
                        .child(
                            div()
                                .flex()
                                .items_start()
                                .gap(px(14.))
                                .min_w_0()
                                .child(
                                    div()
                                        .flex_none()
                                        .font_family("OpenMono")
                                        .text_size(title.0)
                                        .line_height(title_lh)
                                        .font_weight(title.1)
                                        .child("Review queue"),
                                )
                                .when(!subtitle.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .text_size(small)
                                            .line_height(small_lh)
                                            .text_color(rgb(t.colors.muted))
                                            .child(subtitle),
                                    )
                                })
                                .when(!status.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .text_size(small)
                                            .line_height(small_lh)
                                            .text_color(rgb(status_color))
                                            .child(status),
                                    )
                                }),
                        )
                        .child(div().flex_1())
                        .when(refreshing, |d| {
                            d.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .text_size(crate::components::fs(14.))
                                    .text_color(rgb(t.colors.muted))
                                    .child(components::spinner())
                                    .child("Refreshing…"),
                            )
                        })
                        .child(open_buttons),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .gap(px(12.))
                        .child(
                            div()
                                .w(px(list_w))
                                .flex_none()
                                .h_full()
                                .flex()
                                .flex_col()
                                .rounded(px(card_radius()))
                                .bg(rgba(t.colors.glass_surface))
                                .border_1()
                                .border_color(rgba(t.colors.hairline))
                                .overflow_hidden()
                                .child(div().flex_none().p(px(12.)).children(filter_box))
                                .children(placeholder)
                                .child(
                                    div()
                                        .id("queue-scroll")
                                        .track_scroll(&self.queue_scroll)
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_y_scroll()
                                        .px(px(12.))
                                        .pb(px(12.))
                                        .when(has_rows, |d| d.child(rows_box)),
                                ),
                        )
                        .child(self.render_preview(cx)),
                )
                .child(key_bar);
        }
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .px(px(12.))
            .items_center()
            // Same top margin as the description sheet, so the column
            // clears the window buttons and floats evenly (T-146).
            .pt(px(self.workspace_top_inset() + 6.))
            .child(
                div()
                    .id("queue-scroll")
                    .track_scroll(&self.queue_scroll)
                    .w_full()
                    .max_w(px(806.))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .pb(px(24.))
                    .when(!clear, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .flex()
                                .flex_wrap()
                                .gap(px(6.))
                                .items_center()
                                .child(header.flex_1().min_w(px(250.)))
                                .child(open_buttons.flex_wrap()),
                        )
                    })
                    .children(filter_box.map(|f| f.mt(px(12.))))
                    .when_some(placeholder, |d, p| d.child(p))
                    // T-119: the rows sit on the same dark glass as the
                    // header, so they read on any wallpaper.
                    // The local review has its row even when GitHub has no PRs.
                    .when(has_rows, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .mt(px(12.))
                                .px(px(8.))
                                .pb(px(8.))
                                .rounded(px(card_radius()))
                                .bg(rgba(t.colors.glass_surface))
                                .border_1()
                                .border_color(rgba(t.colors.hairline))
                                .child(rows_box),
                        )
                    }),
            )
            .child(key_bar)
    }

    /// The queue's keys, in the page's flow under the list (UI review
    /// 2026-12-15, B). Never wider than the window: in a narrow one the
    /// hints wrap onto a second line instead of running off the edge.
    fn queue_key_bar(&self, split: bool, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex_none()
            .w_full()
            .px(px(if split { 0. } else { 10. }))
            .pt(px(if split { 0. } else { 6. }))
            .pb(px(10.))
            .flex()
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(2.))
                    .when(
                        self.queue.target().is_some() && self.composing != Some(Field::Filter),
                        |d| {
                            d.child(div().px(px(9.)).opacity(0.82).child(
                                self.hint(
                                    &self.kl2(KeyAction::MoveDown, KeyAction::MoveUp),
                                    "move",
                                ),
                            ))
                            .child(self.key_btn(
                                "queue-open",
                                &self.kl(KeyAction::Confirm),
                                "review",
                                KeyAction::Confirm,
                                cx,
                            ))
                            .when(self.can_generate_summary(), |d| {
                                d.child(self.key_btn(
                                    "queue-prepare",
                                    &self.kl(KeyAction::Prepare),
                                    "Generate summary",
                                    KeyAction::Prepare,
                                    cx,
                                ))
                            })
                            .child(self.key_btn(
                                "queue-filter",
                                &self.kl(KeyAction::Filter),
                                "filter",
                                KeyAction::Filter,
                                cx,
                            ))
                        },
                    )
                    .when(self.github, |d| {
                        d.child(
                            self.shortcut_button(
                                "queue-refresh",
                                &self.kl(KeyAction::Refresh),
                                "refresh",
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.refresh_queue(cx))),
                        )
                    })
                    .child(
                        self.shortcut_button(
                            "queue-settings",
                            &self.kl(KeyAction::Settings),
                            "settings",
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_settings(cx);
                            cx.notify();
                        })),
                    )
                    .child(self.key_btn(
                        "queue-keys",
                        &self.kl(KeyAction::Help),
                        "all keys",
                        KeyAction::Help,
                        cx,
                    )),
            )
    }

    /// One queue row: avatar, title (+ badges), meta line, time on the right.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn queue_row(
        &self,
        row: QueueRow,
        id: impl Into<gpui::ElementId>,
        selected: bool,
        avatar: gpui::Div,
        title: String,
        meta: (String, String),
        right: String,
        draft: bool,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let t = &self.theme;
        let list_width = if compact {
            (self.win_w * 0.4).clamp(360., 520.)
        } else {
            (self.win_w - 20.).min(806.)
        };
        let room = list_width
            - if compact { 106. } else { 118. }
            - components::text_width(cx, &right, components::fs(13.), gpui::FontWeight::NORMAL)
            - if draft { 55. } else { 0. };
        let clipped =
            components::text_width(cx, &title, components::fs(15.), gpui::FontWeight::SEMIBOLD)
                > room;
        let id: gpui::ElementId = id.into();
        let inline = !compact && matches!(row, QueueRow::Item(_)) && self.github;
        div().pb(px(8.)).child(
            components::list_row_with(t, id, false, false)
                .when(!selected, |d| {
                    d.hover(|d| d.bg(rgba(t.colors.glass_subtle)))
                })
                .cursor_pointer()
                .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                    if this.queue.select(&row) {
                        if inline {
                            this.queue_anchor
                                .set(this.queue.selected_row_index().and_then(|i| {
                                    this.queue_rows
                                        .borrow()
                                        .get(i)
                                        .map(|b| b.top() + this.queue_scroll.offset().y)
                                }));
                            this.inline_collapsed = selected && !this.inline_collapsed;
                            cx.notify();
                        } else if !compact || ev.click_count() >= 2 {
                            this.dispatch(KeyAction::Confirm, cx);
                        } else {
                            cx.notify();
                        }
                    }
                }))
                .rounded(px(crate::settings::rr(9.)))
                .px(px(10.))
                .py(px(4.))
                .gap(px(10.))
                .border_1()
                .border_color(rgba(0))
                .when(selected, |d| {
                    d.bg(rgba(components::control_fill(t)))
                        .border_color(rgba(t.colors.hairline))
                })
                .child(avatar)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_size(components::fs(15.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(
                                    div()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .id("queue-row-title")
                                        .when(clipped, |d| {
                                            d.tooltip(components::tooltip(t, &title, None))
                                        })
                                        .child(title),
                                )
                                .when(draft, |d| {
                                    d.child(
                                        div()
                                            .flex_none()
                                            .px(px(7.))
                                            .rounded(px(crate::settings::rr(6.)))
                                            .bg(rgba(t.colors.glass_hover))
                                            .text_size(crate::components::fs(12.))
                                            .text_color(rgb(t.colors.muted))
                                            .child("Draft"),
                                    )
                                }),
                        )
                        // The repository gives way; the number, author and
                        // comment count stay (T-123).
                        .child(
                            div()
                                .flex()
                                .font_family("OpenMono")
                                .text_size(components::fs(12.))
                                .text_color(rgb(t.colors.muted))
                                .whitespace_nowrap()
                                .child(
                                    div()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(meta.0),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .max_w(relative(0.75))
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(meta.1),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(crate::components::fs(13.))
                        .text_color(rgb(t.colors.muted))
                        .opacity(0.75)
                        .child(right),
                )
                .when(inline, |d| {
                    d.child(components::icon(
                        if selected && !self.inline_collapsed {
                            Icon::ChevronDown
                        } else {
                            Icon::ChevronRight
                        },
                        14.,
                        t.colors.muted,
                    ))
                }),
        )
    }
}
