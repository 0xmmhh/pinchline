//! The queue's preview (user, 2026-12-15: "list and preview"): the PR the
//! cursor is on, read before it is opened. GitHub's part (title, size,
//! description) is fetched when the cursor stops on a row and for the row
//! after it, and cached; the agent's part (summary, steps, notes) shows when
//! it was made for the PR's current head. `a` prepares it in the background;
//! the top PR waiting for you is prepared by itself (Settings can stop it).

use super::*;
use crate::session::{ReadyPlan, load_ready};

/// How long the cursor rests on a row before GitHub is asked about it.
const SETTLE: Duration = Duration::from_millis(150);
/// The preview needs this much room beside the list; narrower, the list
/// stands alone.
pub(super) const SPLIT_MIN_W: f32 = 940.;

/// What the preview knows about one PR.
#[derive(Default)]
pub(super) struct Preview {
    pub detail: Option<PrDetail>,
    pub ready: Option<ReadyPlan>,
    /// GitHub was asked this run (the cache may be older).
    pub fetched: bool,
    pub fetching: bool,
    pub error: Option<String>,
}

/// Where the agent's part of a PR stands.
enum Ai<'a> {
    Ready(&'a agent::Plan),
    /// Made for an older head: the PR got commits since.
    Outdated,
    CheckingOut,
    Planning(Instant),
    Failed(String),
    NotPrepared,
    NoAgent,
}

impl AppView {
    /// Whether the queue shows the list and the preview side by side.
    pub(super) fn queue_split(&self) -> bool {
        self.github && self.win_w >= SPLIT_MIN_W
    }

    /// Called every frame on the queue: follow the selected row, and start
    /// the automatic preparation once the queue has loaded.
    pub(super) fn preview_follow(&mut self, cx: &mut Context<Self>) {
        if !self.queue_split() {
            return;
        }
        let selected = match self.queue.target() {
            Some(Target::Pr(pr)) => Some(pr),
            _ => None,
        };
        if selected != self.preview_for {
            self.preview_for = selected.clone();
            if let Some(pr) = selected {
                self.preview_load_cached(&pr);
                // The row after it too, so j shows it at once.
                let next = self.next_pr_row();
                if let Some(n) = &next {
                    self.preview_load_cached(n);
                }
                let turn = self.preview_gen.wrapping_add(1);
                self.preview_gen = turn;
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(SETTLE).await;
                    let _ = this.update(cx, |view, cx| {
                        if view.preview_gen != turn {
                            return;
                        }
                        view.fetch_preview(pr, cx);
                        if let Some(n) = next {
                            view.fetch_preview(n, cx);
                        }
                    });
                })
                .detach();
            }
        }
        self.auto_prepare_top(cx);
    }

    /// The PR on the selectable row after the selected one.
    fn next_pr_row(&self) -> Option<PrRef> {
        let rows = self.queue.rows();
        let at = self.queue.selected_row_index()?;
        rows[at + 1..].iter().find_map(|r| match r {
            QueueRow::Item(i) => Some(self.queue.items[*i].pr.clone()),
            _ => None,
        })
    }

    /// The cached detail and plan of `pr`, read once.
    fn preview_load_cached(&mut self, pr: &PrRef) {
        if self.previews.contains_key(&pr.key()) {
            return;
        }
        let detail = JsonCache::new(JsonCache::default_dir())
            .load::<PrDetail>(&detail_key(pr))
            .map(|c| c.value)
            .filter(|d| d.pr == *pr);
        self.previews.insert(
            pr.key(),
            Preview {
                detail,
                ready: load_ready(pr),
                ..Preview::default()
            },
        );
    }

    /// Ask GitHub about `pr` once per run, in the background.
    fn fetch_preview(&mut self, pr: PrRef, cx: &mut Context<Self>) {
        self.preview_load_cached(&pr);
        let Some(p) = self.previews.get_mut(&pr.key()) else {
            return;
        };
        if p.fetched || p.fetching || crate::worst::enabled() {
            if p.fetched {
                self.preview_fetched(&pr, cx);
            }
            return;
        }
        p.fetching = true;
        let ask = pr.clone();
        let job = cx
            .background_executor()
            .spawn(async move { GithubRest::new(SystemRunner).pr_detail(&ask) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |view, cx| {
                let Some(p) = view.previews.get_mut(&pr.key()) else {
                    return;
                };
                p.fetching = false;
                p.fetched = true;
                match result {
                    Ok(d) => {
                        let _ = JsonCache::new(JsonCache::default_dir()).save(&detail_key(&pr), &d);
                        p.detail = Some(d);
                        p.error = None;
                    }
                    Err(e) => p.error = Some(queue::friendly_error(&e.to_string())),
                }
                view.preview_fetched(&pr, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// GitHub answered about `pr`: a preparation waiting for its head goes.
    fn preview_fetched(&mut self, pr: &PrRef, cx: &mut Context<Self>) {
        if self.prepare_when_fetched.as_ref() != Some(pr) {
            return;
        }
        let Some(detail) = self.previews.get(&pr.key()).and_then(|p| p.detail.clone()) else {
            return;
        };
        self.prepare_when_fetched = None;
        if !self.preview_is_ready(pr, &detail) {
            self.start_prepare(detail, cx);
        }
    }

    fn preview_is_ready(&self, pr: &PrRef, detail: &PrDetail) -> bool {
        self.previews
            .get(&pr.key())
            .and_then(|p| p.ready.as_ref())
            .is_some_and(|r| r.head_sha == detail.head_sha)
    }

    /// `a`: the agent prepares the selected PR while you stay here.
    pub(super) fn prepare_selected(&mut self, cx: &mut Context<Self>) {
        let Some(Target::Pr(pr)) = self.queue.target() else {
            self.show_toast("Only a pull request can be prepared".into(), cx);
            return;
        };
        if !self.agent_available() {
            self.show_toast("Set up an agent in Settings first".into(), cx);
            return;
        }
        self.prepare_when_fetched = Some(pr.clone());
        // A failed run starts over; Prepare keeps a running one.
        if matches!(&self.prepare, Prepare::Failed(p, _) if *p == pr) {
            self.prepare = Prepare::Idle;
        }
        self.plan_error = None;
        self.fetch_preview(pr, cx);
        cx.notify();
    }

    /// Once per run: prepare the top PR waiting for you, unless it is ready
    /// for its head or something else is being prepared.
    fn auto_prepare_top(&mut self, cx: &mut Context<Self>) {
        if self.auto_prepared
            || !crate::settings::prepare_top()
            || !self.agent_available()
            || crate::worst::enabled()
            || !matches!(self.prepare, Prepare::Idle)
            || matches!(self.queue.status, QueueStatus::Loading)
        {
            return;
        }
        let Some(top) = self
            .queue
            .items
            .iter()
            .find(|it| it.section == QueueSection::WaitingForYou && !it.is_draft)
            .map(|it| it.pr.clone())
        else {
            return;
        };
        self.auto_prepared = true;
        eprintln!("pinchline: preparing {} (top of the queue)", top.key());
        self.prepare_when_fetched = Some(top.clone());
        self.fetch_preview(top, cx);
    }

    /// A plan arrived: read the plans the preview shows again.
    pub(super) fn preview_plan_changed(&mut self) {
        let keys: Vec<PrRef> = self
            .previews
            .values()
            .filter_map(|p| p.detail.as_ref().map(|d| d.pr.clone()))
            .collect();
        for pr in keys {
            if let Some(p) = self.previews.get_mut(&pr.key()) {
                p.ready = load_ready(&pr);
            }
        }
    }

    fn preview_ai(&self, pr: &PrRef) -> Ai<'_> {
        let entry = self.previews.get(&pr.key());
        let head = entry
            .and_then(|p| p.detail.as_ref())
            .map(|d| d.head_sha.as_str());
        let ready = entry.and_then(|p| p.ready.as_ref());
        if let Some(r) = ready
            && head.is_none_or(|h| h == r.head_sha)
        {
            return Ai::Ready(&r.plan);
        }
        match &self.prepare {
            Prepare::Running(p) if p == pr => return Ai::CheckingOut,
            Prepare::Ready(p, session) if p == pr => {
                if session.planned_by_agent {
                    // Cached a moment ago; the file is read on the next plan.
                    return Ai::CheckingOut;
                }
                if let Some(since) = self.planning_since(session) {
                    return Ai::Planning(since);
                }
                if let Some(e) = &self.plan_error {
                    return Ai::Failed(e.clone());
                }
            }
            Prepare::Failed(p, e) if p == pr => return Ai::Failed(e.clone()),
            _ => {}
        }
        if self.prepare_when_fetched.as_ref() == Some(pr) {
            return Ai::CheckingOut;
        }
        if !self.agent_available() {
            return Ai::NoAgent;
        }
        if ready.is_some() {
            Ai::Outdated
        } else {
            Ai::NotPrepared
        }
    }

    /// The preview pane: the selected PR (or the local review).
    pub(super) fn render_preview(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.theme;
        let pane = div()
            .id("queue-preview")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .rounded(px(card_radius()))
            .bg(rgba(t.colors.glass_surface))
            .border_1()
            .border_color(rgba(t.colors.hairline_strong))
            .px(px(26.))
            .py(px(20.))
            .flex()
            .flex_col()
            .gap(px(16.));
        let body = match self.queue.target() {
            Some(Target::Pr(pr)) => self.preview_pr(&pr, cx),
            Some(Target::Local) => self.preview_local(cx),
            None => div()
                .text_color(rgb(t.colors.muted))
                .child("Nothing selected"),
        };
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .child(pane.child(body))
    }

    fn preview_local(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.theme;
        let l = self.local_session();
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .text_size(crate::components::fs(13.))
                    .text_color(rgb(t.colors.muted))
                    .child(format!("Local repository {}", l.repo_name)),
            )
            .child(
                div()
                    .text_size(crate::components::fs(22.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(l.branch.clone()),
            )
            .child(
                div()
                    .text_color(rgb(t.colors.muted))
                    .child(if l.hunks.is_empty() {
                        "No changes to review".to_string()
                    } else {
                        format!("{} changes in {} files", l.hunks.len(), l.steps.len())
                    }),
            )
            .child(self.preview_actions(None, cx))
    }

    fn preview_pr(&self, pr: &PrRef, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.theme;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let item = self.queue.item(pr);
        let entry = self.previews.get(&pr.key());
        let detail = entry.and_then(|p| p.detail.as_ref());
        let title = detail
            .map(|d| d.title.clone())
            .or_else(|| item.map(|it| it.title.clone()))
            .unwrap_or_default();
        let author = detail
            .map(|d| d.author.clone())
            .or_else(|| item.map(|it| it.author.clone()))
            .unwrap_or_default();
        let muted = |s: String| div().text_color(rgb(t.colors.muted)).child(s);
        // Where it is from and when, apart, without separators.
        let meta = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(14.))
            .text_size(crate::components::fs(13.))
            .child(
                div()
                    .text_color(rgb(t.colors.ink))
                    .child(format!("{}/{} #{}", pr.owner, pr.repo, pr.number)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(self.user_avatar(&author, 18.))
                    .child(muted(author.clone())),
            )
            .children(item.map(|it| {
                muted(format!(
                    "updated {}",
                    queue::relative_time(&it.updated_at, now)
                ))
            }))
            .children(
                entry.and_then(|p| p.fetching.then(|| muted(components::spinner().to_string()))),
            );
        let chip = |label: String, fg: u32, bg: u32| {
            div()
                .px(px(8.))
                .py(px(2.))
                .rounded(px(crate::settings::rr(6.)))
                .bg(rgba(bg))
                .text_color(rgb(fg))
                .text_size(crate::components::fs(12.))
                .child(label)
        };
        let soft = t.colors.glass_hover;
        let mut chips = div().flex().flex_wrap().gap(px(6.));
        if let Some(it) = item {
            chips = chips.child(match it.section {
                QueueSection::WaitingForYou => chip(
                    "Waiting for you".into(),
                    t.colors.brand,
                    components::with_alpha(t.colors.brand, 0x2e),
                ),
                s => chip(
                    queue::section_title(Some(s)).to_string(),
                    t.colors.muted,
                    soft,
                ),
            });
            if it.is_draft {
                chips = chips.child(chip("Draft".into(), t.colors.muted, soft));
            }
        }
        if let Some(d) = detail.filter(|d| d.changed_files > 0) {
            chips =
                chips.child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(crate::settings::rr(6.)))
                        .bg(rgba(soft))
                        .text_size(crate::components::fs(12.))
                        .child(
                            div()
                                .text_color(rgb(t.colors.success))
                                .child(format!("+{}", d.additions)),
                        )
                        .child(
                            div()
                                .text_color(rgb(t.colors.deletion))
                                .child(format!("−{}", d.deletions)),
                        )
                        .child(div().text_color(rgb(t.colors.muted)).child(
                            match d.changed_files {
                                1 => "in 1 file".to_string(),
                                n => format!("in {n} files"),
                            },
                        )),
                );
        }
        if let Some(n) = item.map(|it| it.comments).filter(|n| *n > 0) {
            chips = chips.child(chip(
                if n == 1 {
                    "1 comment".into()
                } else {
                    format!("{n} comments")
                },
                t.colors.muted,
                soft,
            ));
        }
        let description = match (detail, entry) {
            (Some(d), _) if d.body.trim().is_empty() => muted("No description.".into()),
            (Some(d), _) => self.render_markdown(&markdown::parse(&d.body)),
            (None, Some(p)) if p.error.is_some() => div()
                .text_color(rgb(t.colors.deletion))
                .child(p.error.clone().unwrap_or_default()),
            _ => muted(format!("{} Loading…", components::spinner())),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(meta)
            .child(
                div()
                    .text_size(crate::components::fs(22.))
                    .line_height(crate::components::fs(30.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(queue::plain_title(&title)),
            )
            .child(chips)
            .child(self.preview_actions(Some(pr), cx))
            .child(self.preview_ai_box(pr, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(components::section_label(t, "Description"))
                    .child(description),
            )
    }

    fn preview_actions(&self, pr: Option<&PrRef>, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.theme;
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(
                components::button(
                    t,
                    "preview-start",
                    ButtonKind::Primary,
                    None,
                    "Start the review",
                    Some(&self.kl(KeyAction::Confirm)),
                )
                .on_click(cx.listener(|this, _, _, cx| this.dispatch(KeyAction::Confirm, cx))),
            )
            .when(pr.is_some(), |d| {
                d.child(
                    components::button(
                        t,
                        "preview-github",
                        ButtonKind::Secondary,
                        None,
                        "Open on GitHub",
                        Some(&self.kl(KeyAction::OpenOnGithub)),
                    )
                    .on_click(
                        cx.listener(|this, _, _, cx| this.dispatch(KeyAction::OpenOnGithub, cx)),
                    ),
                )
            })
    }

    /// The agent's part: its summary, steps and notes, or where it stands.
    fn preview_ai_box(&self, pr: &PrRef, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.theme;
        let name = agent_name();
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(components::agent_icon(t, &name, 16.))
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("AI summary"),
            );
        let prepare_btn = |label: &str| {
            components::button(
                t,
                "preview-prepare",
                ButtonKind::Secondary,
                None,
                label,
                Some(&self.kl(KeyAction::Prepare)),
            )
            .on_click(cx.listener(|this, _, _, cx| this.prepare_selected(cx)))
        };
        let note = |s: String| {
            div()
                .text_color(rgb(t.colors.muted))
                .line_height(crate::components::fs(21.))
                .child(s)
        };
        let waiting = |s: String| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_color(rgb(t.colors.muted))
                .child(components::spinner().to_string())
                .child(s)
        };
        let inner = match self.preview_ai(pr) {
            Ai::Ready(plan) => {
                let counts = self.plan_note_counts(plan);
                let mut d = div().flex().flex_col().gap(px(12.));
                if !plan.summary.trim().is_empty() {
                    d = d.child(self.render_markdown(&markdown::parse(&plan.summary)));
                }
                d.when(!counts.is_empty(), |d| {
                    d.child(div().flex().gap(px(14.)).children(counts.into_iter().map(
                        |(n, label, color)| {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(crate::components::fs(13.))
                                .child(div().size(px(7.)).rounded_full().bg(rgb(color)))
                                .child(div().text_color(rgb(t.colors.muted)).child(format!("{n} {label}")))
                        },
                    )))
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(components::section_label(t, "Steps"))
                        .children(plan.steps.iter().enumerate().map(|(i, s)| {
                            div()
                                .flex()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .w(px(16.))
                                        .flex_none()
                                        .text_color(rgb(t.colors.faint))
                                        .child((i + 1).to_string()),
                                )
                                .child(div().flex_1().min_w_0().child(s.title.clone()))
                        })),
                )
            }
            Ai::Outdated => div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(note("New commits since the agent prepared it.".into()))
                .child(div().flex().child(prepare_btn("Prepare again"))),
            Ai::CheckingOut => waiting("Checking out the pull request…".into()),
            Ai::Planning(since) => waiting(format!(
                "{name} is reading the change and planning the steps, {}s",
                since.elapsed().as_secs()
            )),
            Ai::Failed(e) => div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(div().text_color(rgb(t.colors.deletion)).child(e))
                .child(div().flex().child(prepare_btn("Try again"))),
            Ai::NotPrepared => div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(note(format!(
                    "Not prepared yet. {name} reads the change, writes a summary and splits the review into steps; it takes a minute or two."
                )))
                .child(div().flex().child(prepare_btn("Prepare"))),
            Ai::NoAgent => note("Set up an agent in Settings to get a summary and steps.".into()),
        };
        div()
            .rounded(px(crate::settings::rr(10.)))
            .bg(rgba(t.colors.glass_subtle))
            .border_1()
            .border_color(rgba(t.colors.hairline))
            .px(px(16.))
            .py(px(14.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(head)
            .child(inner)
    }

    /// A plan's notes by kind: how many, the kind's name, its colour.
    fn plan_note_counts(&self, plan: &agent::Plan) -> Vec<(usize, String, u32)> {
        let mut counts = [0usize; super::changes::NOTE_GROUPS.len()];
        for n in &plan.notes {
            counts[super::changes::note_group(&n.tag)] += 1;
        }
        counts
            .into_iter()
            .enumerate()
            .filter(|&(_, n)| n > 0)
            .map(|(g, n)| {
                let (_, many, one) = super::changes::NOTE_GROUPS[g];
                let label = if n == 1 {
                    one.to_string()
                } else {
                    many.to_lowercase()
                };
                (n, label, self.note_color(g))
            })
            .collect()
    }
}
