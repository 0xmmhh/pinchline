//! A newer release, offered in a card in the top-right corner (user,
//! 2026-12-14). "Update now" downloads this computer's zip, checks it
//! against the release's SHA256SUMS and, when gh can, its attestation,
//! puts it in place of the running copy and restarts. "What's new" shows
//! the release notes; "Later" hides the card until the next start; "Skip
//! this version" never offers that version again.
//!
//! The app looks once a day (`git::update::due`), never in tests, never
//! when Settings → Updates is off or `PINCHLINE_NO_UPDATES` is set.
//! `PINCHLINE_UPDATE_API` points the check at another release list (tests,
//! forks); `PINCHLINE_UPDATE_FAKE=0.9.0` shows the card for a made-up
//! release without asking GitHub (screenshots).

use super::*;
use git::update::{self, Install, Release, Version};

/// The app's own version.
pub(super) fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("the crate version is a version")
}

/// What the card is doing.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum UpdateStage {
    Offered,
    Working(String),
    Failed(String),
}

/// A newer release on offer.
pub(super) struct UpdateOffer {
    pub release: Release,
    pub stage: UpdateStage,
    /// Where this copy can be replaced, or why it cannot (then the card
    /// offers the download page instead).
    pub install: Result<Install, String>,
}

/// `update.json` in the app folder: the last check and a skipped version.
#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
struct Saved {
    checked_at: Option<u64>,
    skipped: Option<String>,
}

fn saved_path() -> Option<std::path::PathBuf> {
    crate::session::app_support_dir().map(|d| d.join("update.json"))
}

fn load_saved() -> Saved {
    saved_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn store_saved(s: &Saved) {
    if let (Some(p), Ok(json)) = (saved_path(), serde_json::to_string_pretty(s)) {
        let _ = std::fs::write(p, json);
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Where this running copy can be replaced.
fn this_install() -> Result<Install, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.canonicalize().unwrap_or(exe);
    update::install_of(&exe)
}

/// Whether the app looks for updates by itself.
fn auto_checks_on() -> bool {
    !cfg!(test)
        && std::env::var_os("PINCHLINE_NO_UPDATES").is_none()
        && crate::settings::get().check_updates != Some(false)
}

impl AppView {
    /// At start: clear what an earlier update left behind, then look for a
    /// release now and then (the first look a few seconds in, so start-up
    /// stays quick).
    pub(super) fn start_update_checks(&mut self, cx: &mut Context<Self>) {
        if cfg!(test) {
            return;
        }
        if let Ok(install) = this_install() {
            cx.background_executor()
                .spawn(async move { update::clean_leftovers(&install) })
                .detach();
        }
        if let Ok(v) = std::env::var("PINCHLINE_UPDATE_FAKE") {
            self.offer_fake_update(&v);
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            loop {
                let go = auto_checks_on() && update::due(load_saved().checked_at, now_secs());
                if go
                    && this
                        .update(cx, |v, cx| v.check_for_update(false, cx))
                        .is_err()
                {
                    break;
                }
                // Hourly, so a Mac that slept through the day still checks.
                cx.background_executor()
                    .timer(Duration::from_secs(60 * 60))
                    .await;
            }
        })
        .detach();
    }

    /// A made-up release for screenshots (`PINCHLINE_UPDATE_FAKE=0.9.0`).
    fn offer_fake_update(&mut self, version: &str) {
        let Some(v) = Version::parse(version) else {
            return;
        };
        self.update = Some(UpdateOffer {
            release: Release {
                tag: format!("v{v}"),
                version: v,
                notes: "## What's new\n\n- Pinchline tells you when a new version is out, and updates itself.\n- The agent may only read files of the pull request.\n\n## Fixes\n\n- Long error messages wrap.".into(),
                page: format!("https://github.com/{}/releases", update::REPO),
                assets: Vec::new(),
            },
            stage: UpdateStage::Offered,
            install: this_install(),
        });
    }

    /// Ask GitHub for the newest release. `manual` (the palette's "Check
    /// for updates") also says when there is none or the check failed, and
    /// shows a skipped version again.
    pub(super) fn check_for_update(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.update_checking {
            return;
        }
        if self
            .update
            .as_ref()
            .is_some_and(|o| matches!(o.stage, UpdateStage::Working(_)))
        {
            return;
        }
        self.update_checking = true;
        let current = current_version();
        let include_pre = current.is_pre();
        let job = cx.background_executor().spawn(async move {
            update::fetch_releases(&SystemRunner).map(|r| update::newer(&r, &current, include_pre))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |v, cx| {
                v.update_checking = false;
                v.update_checked(result, manual, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn update_checked(
        &mut self,
        result: Result<Option<Release>, String>,
        manual: bool,
        cx: &mut Context<Self>,
    ) {
        let mut saved = load_saved();
        match result {
            Ok(found) => {
                saved.checked_at = Some(now_secs());
                store_saved(&saved);
                match found {
                    Some(r) => {
                        let tag = r.version.to_string();
                        let skipped = saved.skipped.as_deref() == Some(tag.as_str());
                        let dismissed = self.update_dismissed.as_ref() == Some(&r.version);
                        if manual || !(skipped || dismissed) {
                            eprintln!("pinchline: Pinchline {tag} is available");
                            self.update = Some(UpdateOffer {
                                release: r,
                                stage: UpdateStage::Offered,
                                install: this_install(),
                            });
                        }
                    }
                    None if manual => {
                        self.show_update_note(
                            format!("v{} is the newest version", current_version()),
                            false,
                            cx,
                        );
                    }
                    None => {}
                }
            }
            Err(e) => {
                eprintln!("pinchline: could not check for updates: {e}");
                if manual {
                    self.show_update_note(format!("Could not check for updates: {e}"), true, cx);
                }
            }
        }
    }

    /// A short answer in the corner, gone after a few seconds.
    fn show_update_note(&mut self, text: String, error: bool, cx: &mut Context<Self>) {
        self.update_note = Some((text.clone(), error));
        let wait = if error { 8 } else { 4 };
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(wait))
                .await;
            let _ = this.update(cx, |v, cx| {
                if v.update_note.as_ref().is_some_and(|(t, _)| *t == text) {
                    v.update_note = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// "Later": hidden until the next start.
    pub(super) fn update_later(&mut self) {
        if let Some(o) = self.update.take() {
            self.update_dismissed = Some(o.release.version);
        }
        self.update_notes = false;
    }

    /// "Skip this version": never offered again (a manual check still
    /// shows it).
    pub(super) fn update_skip(&mut self) {
        if let Some(o) = self.update.take() {
            let mut saved = load_saved();
            saved.skipped = Some(o.release.version.to_string());
            store_saved(&saved);
        }
        self.update_notes = false;
    }

    pub(super) fn open_release_page(&mut self, cx: &mut Context<Self>) {
        let url = self
            .update
            .as_ref()
            .map(|o| o.release.page.clone())
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| format!("https://github.com/{}/releases/latest", update::REPO));
        cx.open_url(&url);
    }

    /// "Update now": download, check, unpack, swap, restart. Each step
    /// shows in the card; a failure leaves the old copy as it was.
    pub(super) fn update_now(&mut self, cx: &mut Context<Self>) {
        let Some(offer) = self.update.as_mut() else {
            return;
        };
        if matches!(offer.stage, UpdateStage::Working(_)) {
            return;
        }
        let install = match &offer.install {
            Ok(i) => i.clone(),
            Err(_) => return self.open_release_page(cx),
        };
        if self.composing.is_some() {
            self.show_toast(
                "Send or cancel what you are writing first, then update".into(),
                cx,
            );
            return;
        }
        let release = offer.release.clone();
        let version = release.version.to_string();
        offer.stage = UpdateStage::Working(format!("Downloading v{version}…"));
        self.update_notes = false;
        cx.notify();
        let work = update::work_dir(&install);
        cx.spawn(async move |this, cx| {
            let set =
                |this: &gpui::WeakEntity<AppView>, cx: &mut gpui::AsyncApp, stage: UpdateStage| {
                    let _ = this.update(cx, |v, cx| {
                        if let Some(o) = v.update.as_mut() {
                            o.stage = stage;
                        }
                        cx.notify();
                    });
                };
            let fail = |this: &gpui::WeakEntity<AppView>, cx: &mut gpui::AsyncApp, msg: String| {
                eprintln!("pinchline: update failed: {msg}");
                set(this, cx, UpdateStage::Failed(msg));
            };
            let (w, r) = (work.clone(), release.clone());
            let checked = cx
                .background_executor()
                .spawn(async move { update::download(&SystemRunner, &r, &w) })
                .await;
            let checked = match checked {
                Ok(c) => c,
                Err(e) => {
                    let _ = std::fs::remove_dir_all(&work);
                    return fail(&this, cx, e);
                }
            };
            set(
                &this,
                cx,
                UpdateStage::Working(match checked.attested {
                    Some(_) => "Checked and attested. Installing…".into(),
                    None => "Checksum matches. Installing…".into(),
                }),
            );
            let (w, i) = (work.clone(), install.clone());
            let swapped = cx
                .background_executor()
                .spawn(async move {
                    let unpacked = w.join("unpacked");
                    update::unpack(&SystemRunner, &checked.zip, &unpacked)?;
                    let target = update::swap(&i, &unpacked)?;
                    let _ = std::fs::remove_dir_all(&w);
                    Ok::<_, String>(target)
                })
                .await;
            let target = match swapped {
                Ok(t) => t,
                Err(e) => {
                    let _ = std::fs::remove_dir_all(&work);
                    return fail(&this, cx, e);
                }
            };
            eprintln!("pinchline: updated to {version}, restarting");
            if let Err(e) = update::relaunch_after_exit(&target, std::process::id()) {
                return fail(
                    &this,
                    cx,
                    format!("v{version} is installed; open Pinchline again yourself ({e})"),
                );
            }
            set(&this, cx, UpdateStage::Working("Restarting…".into()));
            cx.update(|cx| cx.quit());
        })
        .detach();
    }

    /// The card, under whatever else sits in the top-right corner.
    pub(super) fn render_update_card(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let t = &self.theme;
        let Some(offer) = self.update.as_ref() else {
            let (text, error) = self.update_note.as_ref()?;
            let (icon, color) = if *error {
                (Icon::X, t.colors.deletion)
            } else {
                (Icon::Check, t.colors.success)
            };
            return Some(
                div().child(
                    self.card()
                        .max_w(px(340.))
                        .px(px(12.))
                        .py(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(components::fs(13.))
                        .child(components::icon(icon, 14., color))
                        .child(div().text_color(rgb(t.colors.ink)).child(text.clone())),
                ),
            );
        };
        let c = &t.colors;
        let version = offer.release.version.to_string();
        let btn = |id: &'static str, kind: ButtonKind, label: &str| {
            components::button(t, id, kind, None, label, None)
        };
        let body = match &offer.stage {
            UpdateStage::Working(what) => div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(self.ai_activity(what.clone())),
            UpdateStage::Failed(msg) => div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .text_color(rgb(c.ink))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(format!("Version v{version} was not installed")),
                )
                .child(self.error_details("update-error", msg))
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(
                            btn("update-retry", ButtonKind::Primary, "Try again").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.update_now(cx);
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            btn("update-page", ButtonKind::Secondary, "Download page")
                                .on_click(cx.listener(|this, _, _, cx| this.open_release_page(cx))),
                        )
                        .child(btn("update-close", ButtonKind::Ghost, "Close").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.update_later();
                                cx.notify();
                            }),
                        )),
                ),
            UpdateStage::Offered => {
                let main = match &offer.install {
                    Ok(_) => btn("update-now", ButtonKind::Primary, "Update now").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.update_now(cx);
                            cx.notify();
                        }),
                    ),
                    Err(_) => btn("update-page", ButtonKind::Primary, "Download")
                        .on_click(cx.listener(|this, _, _, cx| this.open_release_page(cx))),
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(components::icon(Icon::Sparkles, 16., c.brand))
                            .child(
                                div()
                                    .text_color(rgb(c.ink))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(format!("Version v{version} is available")),
                            ),
                    )
                    .child(div().text_color(rgb(c.muted)).child(match &offer.install {
                        Ok(_) => {
                            "Updating restarts Pinchline; your reviews and drafts stay.".to_string()
                        }
                        Err(why) => why.clone(),
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.))
                            .child(main)
                            .child(
                                btn("update-notes", ButtonKind::Secondary, "What's new").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.update_notes = true;
                                        cx.notify();
                                    }),
                                ),
                            )
                            .child(btn("update-later", ButtonKind::Ghost, "Later").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.update_later();
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .id("update-skip")
                            .cursor_pointer()
                            .text_color(rgb(c.faint))
                            .hover(|d| d.text_color(rgb(c.muted)))
                            .child("Skip this version")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.update_skip();
                                cx.notify();
                            })),
                    )
            }
        };
        Some(
            div().child(
                self.card()
                    .id("update-card")
                    .occlude()
                    .w(px(340.))
                    .p(px(14.))
                    .shadow_lg()
                    .text_size(components::fs(13.))
                    .child(body),
            ),
        )
    }

    /// "What's new": the release notes over the screen.
    pub(super) fn render_update_notes(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if !self.update_notes {
            return None;
        }
        let offer = self.update.as_ref()?;
        let t = &self.theme;
        let notes = notes_body(&offer.release.notes);
        let blocks = markdown::parse(&notes);
        let can_update = offer.install.is_ok() && offer.stage == UpdateStage::Offered;
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgba(components::with_alpha(t.colors.sunken, 0xb3)))
                .occlude()
                .child(
                    div()
                        .w(gpui::relative(0.92))
                        .max_w(px(720.))
                        .max_h(gpui::relative(0.84))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .p(px(20.))
                        .rounded(px(crate::settings::rr(14.)))
                        .border_1()
                        .border_color(rgba(t.colors.hairline_strong))
                        .bg(rgb(t.colors.surface))
                        .shadow_lg()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(components::fs(22.))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .child(format!("What's new in v{}", offer.release.version)),
                                )
                                .child(
                                    div()
                                        .id("notes-close")
                                        .cursor_pointer()
                                        .rounded(px(crate::settings::rr(6.)))
                                        .hover(|d| d.bg(rgba(t.colors.glass_hover)))
                                        .child(components::hint(t, "esc", "close"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.update_notes = false;
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .id("notes-body")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .child(self.render_markdown(&blocks)),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .when(can_update, |d| {
                                    d.child(
                                        components::button(
                                            t,
                                            "notes-update",
                                            ButtonKind::Primary,
                                            None,
                                            "Update now",
                                            Some("↵"),
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.update_now(cx);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                })
                                .child(
                                    components::button(
                                        t,
                                        "notes-page",
                                        ButtonKind::Secondary,
                                        None,
                                        "Open on GitHub",
                                        None,
                                    )
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.open_release_page(cx)),
                                    ),
                                ),
                        ),
                ),
        )
    }

    /// Keys while "What's new" is open: esc closes, ↵ updates.
    pub(super) fn update_notes_key(&mut self, action: KeyAction, cx: &mut Context<Self>) {
        match action {
            KeyAction::Cancel => self.update_notes = false,
            KeyAction::Confirm => self.update_now(cx),
            _ => {}
        }
        cx.notify();
    }
}

/// The notes to show under "What's new in vX": without a first heading
/// that says the same ("What's new", GitHub's "What's Changed", …).
fn notes_body(notes: &str) -> String {
    let notes = notes.trim();
    let (first, rest) = notes.split_once('\n').unwrap_or((notes, ""));
    let heading = first.trim_start_matches('#').trim().to_lowercase();
    let same = first.starts_with('#')
        && [
            "what's new",
            "what’s new",
            "what's changed",
            "what’s changed",
            "changes",
            "changelog",
            "release notes",
        ]
        .contains(&heading.trim_end_matches(':'));
    let body = if same { rest.trim() } else { notes };
    if body.is_empty() {
        "This release has no notes.".to_string()
    } else {
        body.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_do_not_repeat_the_title() {
        assert_eq!(
            notes_body("## What's new\n\n- a\n\n## Fixes\n- b"),
            "- a\n\n## Fixes\n- b"
        );
        assert_eq!(notes_body("## What's Changed\n* x by @y"), "* x by @y");
        assert_eq!(notes_body("## Fixes\n- b"), "## Fixes\n- b");
        assert_eq!(notes_body("- a"), "- a");
        assert_eq!(notes_body("## What's new"), "This release has no notes.");
        assert_eq!(notes_body("  "), "This release has no notes.");
    }

    #[test]
    fn the_crate_version_parses() {
        assert!(!current_version().to_string().is_empty());
    }
}
