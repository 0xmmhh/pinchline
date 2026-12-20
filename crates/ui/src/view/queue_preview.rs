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
/// The preview needs this much room beside the list; narrower windows show it inline.
pub(super) const SPLIT_MIN_W: f32 = 940.;

/// What the preview knows about one PR.
#[derive(Default)]
pub(super) struct Preview {
    pub detail: Option<PrDetail>,
    pub ready: Option<ReadyPlan>,
    /// GitHub was asked this run (the cache may be older).
    pub fetched: bool,
    pub(super) ci: Option<git::CiState>,
    pub fetching: bool,
    pub(super) generation: u64,
    pub error: Option<String>,
}

pub(super) struct PreviewJump {
    pr: PrRef,
    head: String,
    link: Link,
}

#[derive(Clone)]
enum Link {
    Step(String),
    Finding(agent::Note),
}

/// Where the agent's part of a PR stands.
enum Ai<'a> {
    Ready(&'a ReadyPlan),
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
        if !self.github {
            return;
        }
        let selected = match self.queue.target() {
            Some(Target::Pr(pr)) => Some(pr),
            _ => None,
        };
        if selected != self.preview_for {
            self.inline_collapsed = false;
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
        let generation = p.generation;
        // Older cached summaries predate file labels. Recover them from the
        // local clone without checking out a PR or starting another agent.
        let legacy = p
            .ready
            .as_ref()
            .filter(|r| r.paths.is_empty())
            .map(|r| r.head_sha.clone());
        let ask = pr.clone();
        let job = cx.background_executor().spawn(async move {
            let (detail, ci) = GithubRest::new(SystemRunner).pr_preview(&ask)?;
            let paths = legacy
                .filter(|head| *head == detail.head_sha)
                .and_then(|_| {
                    let root = crate::settings::workspace()?;
                    let git = git::LocalGit::new(SystemRunner);
                    let repo = git.repo_dir(&root, &ask);
                    let patch = git
                        .pr_diff(&repo, &detail.base_sha, &detail.head_sha)
                        .ok()?;
                    Some(
                        diff::parse_unified_diff(&patch)
                            .into_iter()
                            .map(|h| (h.id.0, h.path))
                            .collect(),
                    )
                });
            Ok::<_, git::GitError>((detail, ci, paths))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |view, cx| {
                let Some(p) = view.previews.get_mut(&pr.key()) else {
                    return;
                };
                if p.generation != generation {
                    return;
                }
                p.fetching = false;
                p.fetched = true;
                match result {
                    Ok((d, ci, paths)) => {
                        if let (Some(ready), Some(paths)) = (&mut p.ready, paths)
                            && ready.head_sha == d.head_sha
                            && ready.paths.is_empty()
                        {
                            ready.paths = paths;
                        }
                        p.ci = Some(ci);
                        let _ = JsonCache::new(JsonCache::default_dir()).save(&detail_key(&pr), &d);
                        p.detail = Some(d);
                        p.error = None;
                    }
                    Err(e) => {
                        p.ci = Some(git::CiState::Unavailable);
                        p.error = Some(queue::friendly_error(&e.to_string()));
                    }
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

    pub(super) fn can_generate_summary(&self) -> bool {
        matches!(self.queue.target(), Some(Target::Pr(pr)) if matches!(self.preview_ai(&pr),Ai::NotPrepared | Ai::Outdated | Ai::Failed(_)))
    }

    pub(super) fn follow_preview_jump(&mut self, cx: &mut Context<Self>) {
        let Some(jump) = self.preview_jump.take() else {
            return;
        };
        if self.s.planned_by_agent
            && self
                .s
                .pr
                .as_ref()
                .is_some_and(|d| d.pr == jump.pr && d.head_sha == jump.head)
        {
            self.close_summary();
            match jump.link {
                Link::Step(id) => {
                    if let Some(i) = self
                        .s
                        .steps
                        .iter()
                        .position(|step| step.hunks.iter().any(|&h| self.s.hunks[h].id.0 == id))
                    {
                        self.go_step(i as isize - self.nav.step as isize);
                        return;
                    }
                }
                Link::Finding(note) => {
                    if let Some(i) = self.s.notes.iter().position(|n| {
                        n.hunk_id == note.hunk_id && n.line == note.line && n.text == note.text
                    }) && self.s.note_pos(&self.s.notes[i]).is_some()
                    {
                        self.open_ai_note(i, cx);
                        return;
                    }
                }
            }
        }
        self.show_toast(
            "The review changed. Open the updated summary to select this item.".into(),
            cx,
        );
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
        if !self.can_generate_summary() {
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
            return Ai::Ready(r);
        }
        match &self.prepare {
            Prepare::Running(p) if p == pr => return Ai::CheckingOut,
            Prepare::Ready(p, session) if p == pr => {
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
            .min_h_0()
            .overflow_y_scroll()
            .px(px(28.))
            .py(px(24.))
            .flex()
            .flex_col()
            .gap(px(16.));
        let body = match self.queue.target() {
            Some(Target::Pr(pr)) => self.preview_pr(&pr, cx),
            Some(Target::Local) => self.preview_local(),
            None => div(),
        };
        let start = self.queue.target().is_some();
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(card_radius()))
            .bg(rgba(t.colors.glass_surface))
            .border_1()
            .border_color(rgba(t.colors.hairline))
            .child(pane.child(body))
            .when(start, |d| d.child(self.preview_start(cx)))
    }

    fn preview_local(&self) -> gpui::Div {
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
                    .text_size(crate::components::fs(24.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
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
    }

    pub(super) fn github_action(&self, cx: &mut Context<Self>) -> impl IntoElement {
        components::fitted_button(
            cx,
            &self.theme,
            "preview-github",
            ButtonKind::Ghost,
            Some(Icon::Github),
            "Open on GitHub",
            Some(&self.kl(KeyAction::OpenOnGithub)),
        )
        .on_click(cx.listener(|this, _, _, cx| this.dispatch(KeyAction::OpenOnGithub, cx)))
    }

    pub(super) fn inline_preview(&self, pr: &PrRef, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .px(px(10.))
            .py(px(8.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(self.preview_pr(pr, cx))
            .child(self.preview_start(cx))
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
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .font_family("OpenMono")
                    .child(components::icon(Icon::GitPullRequest, 16., t.colors.ink))
                    .child(format!("{}/{} #{}", pr.owner, pr.repo, pr.number)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(self.user_avatar(&author, 23.))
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
        let soft = components::control_fill(t);
        let mut chips = div().flex().flex_wrap().gap(px(6.));
        if let Some(it) = item {
            if it.section != QueueSection::Reviewed {
                chips = chips.child(match it.section {
                    QueueSection::WaitingForYou => chip(
                        "Waiting for you".into(),
                        t.colors.ink,
                        components::with_alpha(t.colors.ink, 0x2e),
                    ),
                    s => chip(
                        queue::section_title(Some(s)).to_string(),
                        t.colors.muted,
                        soft,
                    ),
                });
            }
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
            .when(self.queue_split(), |d| {
                d.child(meta).child(
                    div()
                        .text_size(crate::components::fs(24.))
                        .line_height(crate::components::fs(30.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(queue::plain_title(&title)),
                )
            })
            .child(
                chips
                    .items_center()
                    .child(ci_badge(t, entry.and_then(|p| p.ci)))
                    .when(!self.queue_split(), |d| {
                        d.child(div().flex_1()).child(self.github_action(cx))
                    }),
            )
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

    /// Start the review at the foot of either preview.
    fn preview_start(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.theme;
        if self.start_when_ready {
            return div()
                .flex_none()
                .h(px(51.))
                .border_t_1()
                .border_color(rgba(t.colors.hairline))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .text_color(rgb(t.colors.muted))
                .child(components::spinner())
                .child("Opening review…");
        }
        let branch = self.queue.target().and_then(|target| match target {
            Target::Pr(pr) => self
                .previews
                .get(&pr.key())?
                .detail
                .as_ref()
                .map(|d| (d.head_ref.clone(), Some(d.base_ref.clone()))),
            Target::Local => Some((self.local_session().branch.clone(), None)),
        });
        // Reserve the action width before truncating a long branch name.
        div()
            .flex_none()
            .py(px(10.))
            .border_t_1()
            .border_color(rgba(t.colors.hairline))
            .flex()
            .px(px(if self.queue_split() { 20. } else { 0. }))
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family("OpenMono")
                    .text_size(components::fs(12.))
                    .text_color(rgb(t.colors.muted))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .when_some(branch, |d, (head, base)| {
                        d.child(branch_chip(t, &head)).when_some(base, |d, name| {
                            d.child(components::icon(Icon::ArrowRight, 14., t.colors.muted))
                                .child(branch_chip(t, &name))
                        })
                    }),
            )
            .child(
                components::button(
                    t,
                    "preview-start",
                    ButtonKind::Primary,
                    None,
                    "Start review",
                    Some(&self.kl(KeyAction::Confirm)),
                )
                .h(px(30.))
                .on_click(cx.listener(|this, _, _, cx| this.dispatch(KeyAction::Confirm, cx))),
            )
    }

    /// The agent's part: its summary, steps and notes; else one row that
    /// says where it stands, with the one thing to do (user, 2026-12-15:
    /// "too much text", the button hard to see; like GitHub's one-word
    /// "Summary" action).
    fn preview_ai_box(&self, pr: &PrRef, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.theme;
        let name = agent_name();
        let boxed = || {
            div()
                .rounded(px(12.))
                .bg(rgba(t.colors.glass_subtle))
                .border_1()
                .border_color(rgba(t.colors.hairline))
        };
        // One row: the agent's logo, a few words, the action on the right.
        let row = |text: gpui::AnyElement, action: Option<gpui::AnyElement>| {
            boxed()
                .min_h(px(52.))
                .px(px(14.))
                .py(px(8.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(components::agent_icon(t, &name, 16.))
                .child(div().flex_1().min_w_0().child(text))
                .children(action)
        };
        let muted = |s: String| {
            div()
                .text_color(rgb(t.colors.muted))
                .child(s)
                .into_any_element()
        };
        let generate = |label: &str| {
            Some(
                tint_button(t, "preview-prepare", label, &self.kl(KeyAction::Prepare))
                    .on_click(cx.listener(|this, _, _, cx| this.prepare_selected(cx)))
                    .into_any_element(),
            )
        };
        match self.preview_ai(pr) {
            Ai::Ready(ready) => {
                let plan = &ready.plan;
                let path = |id: &str| ready.paths.get(id).cloned();
                let link = |id, target: Link| {
                    let pr = pr.clone();
                    let head = ready.head_sha.clone();
                    div()
                        .id(id)
                        .focusable()
                        .focus_visible(|s| s.bg(rgba(components::control_fill(t))))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .px(px(6.))
                        .py(px(8.))
                        .rounded(px(7.))
                        .hover(|d| d.bg(rgba(t.colors.glass_hover)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_with_jump(
                                Target::Pr(pr.clone()),
                                Some(PreviewJump {
                                    pr: pr.clone(),
                                    head: head.clone(),
                                    link: target.clone(),
                                }),
                                cx,
                            );
                        }))
                };
                let findings = plan.notes.iter().enumerate().map(|(i, n)| {
                    let color = self.note_color(super::changes::note_group(&n.tag));
                    let location = path(&n.hunk_id)
                        .map(|p| {
                            format!("{}:{}", p.rsplit('/').next().unwrap_or(&p), n.line.number)
                        })
                        .unwrap_or_else(|| format!("Line {}", n.line.number));
                    link(("preview-note", i), Link::Finding(n.clone()))
                        .child(div().flex_none().size(px(7.)).rounded_full().bg(rgb(color)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(super::changes::note_headline(n)),
                        )
                        .child(
                            div()
                                .text_size(components::fs(12.))
                                .text_color(rgb(t.colors.muted))
                                .font_family(diffview::mono())
                                .child(location),
                        )
                        .child(components::icon(Icon::ChevronRight, 14., t.colors.muted))
                });
                let steps = plan.steps.iter().enumerate().filter_map(|(i, s)| {
                    let h = s.hunks.first()?;
                    let files = s
                        .hunks
                        .iter()
                        .filter_map(|h| path(&h.id))
                        .collect::<std::collections::BTreeSet<_>>();
                    let scope = match files.len() {
                        0 => None,
                        1 => files.into_iter().next(),
                        n => Some(format!("{n} files")),
                    };
                    Some(
                        link(("preview-step", i), Link::Step(h.id.clone()))
                            .bg(rgba(t.colors.glass_subtle))
                            .px(px(11.))
                            .py(px(5.))
                            .rounded(px(crate::settings::rr(9.)))
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(components::fs(12.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .min_w(px(44.))
                                    .text_color(rgb(t.colors.ink))
                                    .child(format!("Step {}", i + 1)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.))
                                    .child(
                                        div()
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .child(s.title.clone()),
                                    )
                                    .when_some(scope, |d, p| {
                                        d.child(
                                            div()
                                                .truncate()
                                                .font_family(diffview::mono())
                                                .text_size(components::fs(12.))
                                                .text_color(rgb(t.colors.muted))
                                                .child(p),
                                        )
                                    }),
                            )
                            .child(components::icon(Icon::ChevronRight, 14., t.colors.muted)),
                    )
                });
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        boxed()
                            .px(px(16.))
                            .py(px(12.))
                            .flex()
                            .flex_col()
                            .gap(px(9.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(components::icon(Icon::Sparkles, 16., t.colors.ink))
                                    .child(
                                        div()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .child("AI summary"),
                                    ),
                            )
                            .when(!plan.summary.trim().is_empty(), |d| {
                                d.child(self.render_markdown(&markdown::parse(&plan.summary)))
                            })
                            .when(!plan.notes.is_empty(), |d| {
                                d.child(
                                    div()
                                        .border_t_1()
                                        .border_color(rgba(t.colors.hairline))
                                        .pt(px(9.))
                                        .flex()
                                        .flex_col()
                                        .child(components::section_label(t, "Findings"))
                                        .children(findings),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(components::suggested_steps(t))
                            .children(steps),
                    )
            }
            Ai::NotPrepared => row(
                muted("No AI summary yet".into()),
                generate("Generate summary"),
            ),
            Ai::Outdated => row(
                muted("The summary is from an older commit".into()),
                generate("Regenerate"),
            ),
            Ai::CheckingOut => row(
                muted(format!("{} Generating the summary…", components::spinner())),
                None,
            ),
            Ai::Planning(since) => row(
                muted(format!(
                    "{} Generating the summary… {}s",
                    components::spinner(),
                    since.elapsed().as_secs()
                )),
                None,
            ),
            Ai::Failed(e) => row(
                div()
                    .text_color(rgb(t.colors.deletion))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(e)
                    .into_any_element(),
                generate("Try again"),
            ),
            Ai::NoAgent => row(
                muted("No AI agent set up".into()),
                Some(
                    tint_button(t, "preview-agent", "Set up", &self.kl(KeyAction::Settings))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_settings(cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                ),
            ),
        }
    }
}

fn ci_badge(t: &Theme, state: Option<git::CiState>) -> gpui::Div {
    use git::CiState::*;
    let (label, icon, color) = match state {
        Some(Passed) => ("CI passed", Some(Icon::CircleCheck), t.colors.success),
        Some(Failed) => ("CI failed", Some(Icon::X), t.colors.deletion),
        Some(Pending) => ("CI pending", Some(Icon::RefreshCw), t.colors.muted),
        Some(NoChecks) => ("No CI checks", None, t.colors.muted),
        Some(Unavailable) => ("CI unavailable", None, t.colors.muted),
        None => ("Checking CI…", None, t.colors.muted),
    };
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .px(px(8.))
        .py(px(2.))
        .rounded(px(crate::settings::rr(6.)))
        .bg(rgba(components::control_fill(t)))
        .text_color(rgb(t.colors.ink))
        .text_size(components::fs(12.))
        .when_some(icon, |d, i| d.child(components::icon(i, 14., color)))
        .child(label)
}

fn tint_button(t: &Theme, id: &'static str, label: &str, key: &str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .cursor_pointer()
        .h(px(32.))
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(crate::settings::rr(8.)))
        .border_1()
        .border_color(rgba(components::with_alpha(t.colors.ink, 0x59)))
        .bg(rgba(components::with_alpha(t.colors.ink, 0x1f)))
        .hover(|s| s.bg(rgba(components::with_alpha(t.colors.ink, 0x33))))
        .text_size(crate::components::fs(14.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(t.colors.ink))
        .child(components::icon(Icon::Sparkles, 14., t.colors.ink))
        .child(label.to_string())
        .child(components::keycap(t, key.to_string()))
}
