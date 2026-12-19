//! Updates the way Zed and VS Code do them (user, 2026-12-14: "Download
//! and check the update in the background is the best. Instead of that
//! popup, there can be restart to update, then after opening the app there
//! can be a indicator of whats new").
//!
//! Once a day (`git::update::due`) the app asks GitHub for a newer release.
//! When there is one, it downloads this computer's zip, checks it against
//! the release's SHA256SUMS and, when gh can, its attestation, and unpacks
//! it, all in the background and silently. Then a small "Restart to update"
//! button shows in the top-right corner. Pressing it puts the new copy in
//! place and restarts; quitting puts it in place without restarting. After
//! the restart a "What's new in vX" button opens the release notes.
//!
//! A copy that cannot replace itself (a build folder, a disk image) shows
//! "vX is available" instead, which opens the download page.
//!
//! Never in tests, never when Settings → Update automatically is off or
//! `PINCHLINE_NO_UPDATES` is set (the palette's "Check for updates" still
//! works). `PINCHLINE_UPDATE_API` points the check at another release list
//! (tests, forks); `PINCHLINE_UPDATE_FAKE=0.9.0` shows the button for a
//! made-up release without asking GitHub (screenshots).

use std::path::PathBuf;

use super::*;
use git::update::{self, Install, Release, Version};

/// The app's own version.
pub(super) fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("the crate version is a version")
}

/// Where a newer release is.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum UpdateStage {
    /// Downloading and checking in the background; nothing shows.
    Downloading,
    /// Checked and unpacked: "Restart to update" shows.
    Ready {
        install: Install,
        work: PathBuf,
        unpacked: PathBuf,
    },
    /// Being put in place.
    Installing,
    /// Putting it in place failed after "Restart to update".
    Failed(String),
    /// This copy cannot replace itself (the reason): "vX is available"
    /// opens the download page.
    Manual(String),
    /// A made-up release (`PINCHLINE_UPDATE_FAKE`).
    Fake,
}

/// A newer release.
pub(super) struct UpdateOffer {
    pub release: Release,
    pub stage: UpdateStage,
}

/// Release notes for the "What's new" sheet.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Notes {
    pub version: String,
    pub notes: String,
    pub page: String,
}

impl Notes {
    fn of(r: &Release) -> Self {
        Self {
            version: r.version.to_string(),
            notes: r.notes.clone(),
            page: r.page.clone(),
        }
    }
}

/// `update.json` in the app folder.
#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
struct Saved {
    /// The last check that found nothing new, or got a release ready.
    checked_at: Option<u64>,
    /// The release just put in place: its notes wait for the next start.
    installed: Option<Notes>,
}

fn saved_path() -> Option<PathBuf> {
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

/// Put the unpacked release in place, noting its notes for the next start
/// first. Blocks (renames, and removing the old copy).
fn put_in_place(
    release: &Release,
    install: &Install,
    work: &std::path::Path,
    unpacked: &std::path::Path,
) -> Result<PathBuf, String> {
    let mut saved = load_saved();
    saved.installed = Some(Notes::of(release));
    store_saved(&saved);
    let result = update::swap(install, unpacked);
    let _ = std::fs::remove_dir_all(work);
    if result.is_err() {
        let mut saved = load_saved();
        saved.installed = None;
        store_saved(&saved);
    }
    result
}

impl AppView {
    /// At start: clear what an earlier update left behind, show "What's
    /// new" after an update, put a ready update in place on quit, and look
    /// for a release now and then (the first look a few seconds in, so
    /// start-up stays quick).
    pub(super) fn start_update_checks(&mut self, cx: &mut Context<Self>) {
        if cfg!(test) {
            return;
        }
        if let Ok(install) = this_install() {
            cx.background_executor()
                .spawn(async move { update::clean_leftovers(&install) })
                .detach();
        }
        let mut saved = load_saved();
        if let Some(n) = saved.installed.take() {
            if Version::parse(&n.version).as_ref() == Some(&current_version()) {
                self.whats_new = Some(n);
            } else {
                store_saved(&saved);
            }
        }
        self.update_quit = Some(cx.on_app_quit(|view, _cx| {
            view.install_on_quit();
            async {}
        }));
        if let Ok(v) = std::env::var("PINCHLINE_UPDATE_FAKE") {
            self.offer_fake_update(&v);
        }
        // PINCHLINE_SHOW_NOTES=1 opens the notes at launch (screenshots).
        if std::env::var_os("PINCHLINE_SHOW_NOTES").is_some() {
            self.open_update_notes();
        }
        if std::env::var_os("PINCHLINE_UPDATE_FAKE").is_some() {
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

    /// Quitting with an update ready: put it in place, without restarting.
    fn install_on_quit(&mut self) {
        let Some(offer) = self.update.as_mut() else {
            return;
        };
        let UpdateStage::Ready {
            install,
            work,
            unpacked,
        } = offer.stage.clone()
        else {
            return;
        };
        offer.stage = UpdateStage::Installing;
        match put_in_place(&offer.release, &install, &work, &unpacked) {
            Ok(_) => eprintln!("pinchline: v{} put in place on quit", offer.release.version),
            Err(e) => eprintln!("pinchline: update on quit failed: {e}"),
        }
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
            stage: UpdateStage::Fake,
        });
    }

    /// Ask GitHub for the newest release, and get a newer one ready.
    /// `manual` (the palette's "Check for updates") also says what it found.
    pub(super) fn check_for_update(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.update_checking {
            return;
        }
        if let Some(o) = &self.update {
            match &o.stage {
                UpdateStage::Downloading | UpdateStage::Installing => return,
                UpdateStage::Ready { .. } | UpdateStage::Fake if manual => {
                    let v = o.release.version.clone();
                    return self.show_update_note(
                        format!("v{v} is ready: restart to update"),
                        false,
                        cx,
                    );
                }
                UpdateStage::Ready { .. } | UpdateStage::Fake => return,
                UpdateStage::Failed(_) | UpdateStage::Manual(_) => {}
            }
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
        match result {
            Ok(Some(r)) => {
                if !manual && self.update_closed.as_ref() == Some(&r.version) {
                    return;
                }
                eprintln!("pinchline: v{} is out", r.version);
                match this_install() {
                    Ok(install) => {
                        if manual {
                            self.show_update_note(
                                format!("Downloading v{}…", r.version),
                                false,
                                cx,
                            );
                        }
                        self.get_ready(r, install, manual, cx);
                    }
                    Err(why) => {
                        self.update = Some(UpdateOffer {
                            release: r,
                            stage: UpdateStage::Manual(why),
                        });
                    }
                }
            }
            Ok(None) => {
                let mut saved = load_saved();
                saved.checked_at = Some(now_secs());
                store_saved(&saved);
                if manual {
                    self.show_update_note(
                        format!("v{} is the newest version", current_version()),
                        false,
                        cx,
                    );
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

    /// Download, check and unpack `release` in the background. A failure
    /// is only logged (a manual check says it); the next hourly look tries
    /// again, since the day's check is not counted.
    fn get_ready(
        &mut self,
        release: Release,
        install: Install,
        manual: bool,
        cx: &mut Context<Self>,
    ) {
        self.update = Some(UpdateOffer {
            release: release.clone(),
            stage: UpdateStage::Downloading,
        });
        let work = update::work_dir(&install);
        cx.spawn(async move |this, cx| {
            let w = work.clone();
            let r = release.clone();
            let ready = cx
                .background_executor()
                .spawn(async move {
                    let checked = update::download(&SystemRunner, &r, &w)?;
                    let unpacked = w.join("unpacked");
                    update::unpack(&SystemRunner, &checked.zip, &unpacked)?;
                    let _ = std::fs::remove_file(&checked.zip);
                    Ok::<_, String>((unpacked, checked.attested))
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                match ready {
                    Ok((unpacked, attested)) => {
                        eprintln!(
                            "pinchline: v{} ready ({})",
                            release.version,
                            if attested.is_some() {
                                "checksum and attestation"
                            } else {
                                "checksum"
                            }
                        );
                        let mut saved = load_saved();
                        saved.checked_at = Some(now_secs());
                        store_saved(&saved);
                        v.update = Some(UpdateOffer {
                            release,
                            stage: UpdateStage::Ready {
                                install,
                                work,
                                unpacked,
                            },
                        });
                    }
                    Err(e) => {
                        let _ = std::fs::remove_dir_all(&work);
                        eprintln!("pinchline: could not get v{} ready: {e}", release.version);
                        v.update = None;
                        if manual {
                            v.show_update_note(
                                format!("Could not download v{}: {e}", release.version),
                                true,
                                cx,
                            );
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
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

    pub(super) fn open_release_page(&mut self, cx: &mut Context<Self>) {
        let url = self
            .update
            .as_ref()
            .map(|o| o.release.page.clone())
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| format!("https://github.com/{}/releases/latest", update::REPO));
        cx.open_url(&url);
    }

    /// "Restart to update": put the ready copy in place and restart. A copy
    /// that cannot replace itself opens the download page instead.
    pub(super) fn restart_to_update(&mut self, cx: &mut Context<Self>) {
        let Some(offer) = self.update.as_mut() else {
            return;
        };
        let (install, work, unpacked) = match &offer.stage {
            UpdateStage::Ready {
                install,
                work,
                unpacked,
            } => (install.clone(), work.clone(), unpacked.clone()),
            UpdateStage::Manual(_) => return self.open_release_page(cx),
            UpdateStage::Fake => {
                self.update_notes = None;
                offer.stage = UpdateStage::Failed(format!(
                    "v{} is made up (PINCHLINE_UPDATE_FAKE): there is nothing to install.",
                    offer.release.version
                ));
                return cx.notify();
            }
            // A failed one is downloaded again.
            UpdateStage::Failed(_) => {
                let release = offer.release.clone();
                if let Ok(install) = this_install() {
                    self.show_update_note(format!("Downloading v{}…", release.version), false, cx);
                    self.get_ready(release, install, true, cx);
                }
                return;
            }
            UpdateStage::Downloading | UpdateStage::Installing => return,
        };
        if !matches!(self.composing, None | Some(Field::Filter)) {
            self.show_update_note(
                "Send or cancel what you are writing first, then restart".into(),
                true,
                cx,
            );
            return;
        }
        let release = offer.release.clone();
        offer.stage = UpdateStage::Installing;
        self.update_notes = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = release.clone();
            let placed = cx
                .background_executor()
                .spawn(async move { put_in_place(&r, &install, &work, &unpacked) })
                .await;
            let fail = |this: &gpui::WeakEntity<AppView>, cx: &mut gpui::AsyncApp, msg: String| {
                eprintln!("pinchline: update failed: {msg}");
                let _ = this.update(cx, |v, cx| {
                    if let Some(o) = v.update.as_mut() {
                        o.stage = UpdateStage::Failed(msg);
                    }
                    cx.notify();
                });
            };
            let target = match placed {
                Ok(t) => t,
                Err(e) => return fail(&this, cx, e),
            };
            eprintln!("pinchline: updated to v{}, restarting", release.version);
            if let Err(e) = update::relaunch_after_exit(&target, std::process::id()) {
                return fail(
                    &this,
                    cx,
                    format!(
                        "v{} is installed; open Pinchline again yourself ({e})",
                        release.version
                    ),
                );
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    }

    /// Open the notes: of the release ready to install, or of the one just
    /// installed.
    pub(super) fn open_update_notes(&mut self) {
        self.update_notes = self
            .update
            .as_ref()
            .filter(|o| {
                matches!(
                    o.stage,
                    UpdateStage::Fake | UpdateStage::Ready { .. } | UpdateStage::Manual(_)
                )
            })
            .map(|o| Notes::of(&o.release))
            .or_else(|| self.whats_new.clone());
        if self.update_notes.is_some() && self.whats_new.is_some() {
            self.whats_new_seen();
        }
    }

    /// The "What's new" button after an update goes away for good.
    fn whats_new_seen(&mut self) {
        if self.whats_new.is_some() {
            let mut saved = load_saved();
            saved.installed = None;
            store_saved(&saved);
        }
    }

    /// The top-right corner: a manual check's answer, "What's new" after
    /// an update, and "Restart to update".
    pub(super) fn render_update_corner(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let t = &self.theme;
        let c = &t.colors;
        let mut out = Vec::new();
        if let Some((text, error)) = self.update_note.as_ref() {
            let (icon, color) = if *error {
                (Icon::X, c.deletion)
            } else {
                (Icon::Check, c.success)
            };
            out.push(
                self.card()
                    .max_w(px(340.))
                    .px(px(12.))
                    .py(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(components::fs(13.))
                    .child(components::icon(icon, 14., color))
                    .child(div().text_color(rgb(c.ink)).child(text.clone()))
                    .into_any_element(),
            );
        }
        // On the queue they sit with its other buttons (user, 2026-12-15:
        // the corner did not line up with them).
        let corner = !matches!(self.nav.screen, Screen::Queue);
        if corner {
            out.extend(self.update_buttons(cx));
        }
        let Some(offer) = self.update.as_ref() else {
            return out;
        };
        let version = offer.release.version.to_string();
        match &offer.stage {
            UpdateStage::Downloading
            | UpdateStage::Ready { .. }
            | UpdateStage::Fake
            | UpdateStage::Manual(_) => {}
            UpdateStage::Installing => out.push(
                self.card()
                    .px(px(12.))
                    .py(px(8.))
                    .text_size(components::fs(13.))
                    .child(self.ai_activity("Restarting…"))
                    .into_any_element(),
            ),
            UpdateStage::Failed(msg) => {
                let btn = |id: &'static str, kind: ButtonKind, label: &str| {
                    components::button(t, id, kind, None, label, None)
                };
                out.push(
                    self.card()
                        .id("update-card")
                        .occlude()
                        .w(px(340.))
                        .p(px(14.))
                        .shadow_lg()
                        .text_size(components::fs(13.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_color(rgb(c.ink))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(format!(
                                    "v{version} was not installed. Running v{}.",
                                    env!("CARGO_PKG_VERSION")
                                )),
                        )
                        .child(self.error_details("update-error", msg))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .child(
                                    btn("update-retry", ButtonKind::Primary, "Try again").on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.restart_to_update(cx);
                                            cx.notify();
                                        }),
                                    ),
                                )
                                .child(
                                    btn("update-page", ButtonKind::Secondary, "Download page")
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.open_release_page(cx)
                                            }),
                                        ),
                                )
                                .child(btn("update-close", ButtonKind::Ghost, "Close").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        if let Some(o) = this.update.take() {
                                            this.update_closed = Some(o.release.version);
                                        }
                                        cx.notify();
                                    }),
                                )),
                        )
                        .into_any_element(),
                );
            }
        }
        out
    }

    /// "What's new in vX" after an update and "Restart to update" when
    /// one is ready: in the top-right corner, or with the queue's buttons.
    pub(super) fn update_buttons(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let t = &self.theme;
        let mut out = Vec::new();
        if let Some(n) = &self.whats_new {
            out.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        components::button(
                            t,
                            "whats-new",
                            ButtonKind::Secondary,
                            Some(Icon::Sparkles),
                            &format!("What's new in v{}", n.version),
                            None,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_update_notes();
                            this.whats_new = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        components::button(
                            t,
                            "whats-new-close",
                            ButtonKind::Ghost,
                            Some(Icon::X),
                            "",
                            None,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.whats_new_seen();
                            this.whats_new = None;
                            cx.notify();
                        })),
                    )
                    .into_any_element(),
            );
        }
        let Some(offer) = self.update.as_ref() else {
            return out;
        };
        let version = offer.release.version.to_string();
        let restart = |label: String| {
            components::button(
                t,
                "restart-to-update",
                ButtonKind::Secondary,
                Some(Icon::Sparkles),
                &label,
                None,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.open_update_notes();
                cx.notify();
            }))
            .into_any_element()
        };
        match &offer.stage {
            UpdateStage::Ready { .. } | UpdateStage::Fake => {
                out.push(restart("Restart to update".into()))
            }
            UpdateStage::Manual(_) => out.push(restart(format!("v{version} is available"))),
            _ => {}
        }
        out
    }

    /// The release notes over the screen (user, 2026-12-15, 4 and 5 in
    /// `popups-mock.html`). A version ready to install says so, with the one
    /// you have, "Later" and "Restart now"; after the update it confirms it
    /// ("✓ Updated") and "Got it" closes. The notes are short lists under
    /// small labels; an item ending in `[d]` shows `d` as the key that
    /// tries it.
    pub(super) fn render_update_notes(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let n = self.update_notes.as_ref()?;
        let t = &self.theme;
        let mode = self.notes_mode(n);
        let mut sections = note_sections(&notes_body(&n.notes));
        // The first list's heading was "What's new" (dropped): when other
        // lists follow, it reads "New" beside "Fixes".
        if sections.len() > 1
            && let Some(first) = sections.first_mut().filter(|s| s.0.is_none())
        {
            first.0 = Some("New".into());
        }
        let title: gpui::Div = match mode {
            NotesMode::Installed => div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .px(px(9.))
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .rounded(px(crate::settings::rr(6.)))
                        .bg(rgba(components::with_alpha(t.colors.success, 0x22)))
                        .text_color(rgb(t.colors.success))
                        .text_size(components::fs(12.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child("✓ Updated"),
                )
                .child(heading(format!("Pinchline {}", n.version))),
            NotesMode::Ready => div()
                .flex()
                .items_baseline()
                .gap(px(10.))
                .child(heading(format!("Pinchline {} is ready", n.version)))
                .child(div().flex_1())
                .child(
                    div()
                        .text_size(components::fs(12.))
                        .text_color(rgb(t.colors.faint))
                        .child(format!("you have {}", current_version())),
                ),
            NotesMode::Download => {
                div().child(heading(format!("Pinchline {} is available", n.version)))
            }
        };
        let sub = match mode {
            NotesMode::Ready => Some(
                "Downloaded and checked. A restart takes a second, and your drafts and \
                 place in the review stay.",
            ),
            NotesMode::Download => Some("This copy can't update itself: download it from GitHub."),
            NotesMode::Installed => None,
        };
        let list = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .children(sections.into_iter().map(|(label, items)| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .when_some(label, |d, label| {
                        d.child(
                            div()
                                .text_size(components::fs(11.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(t.colors.faint))
                                .child(label.to_uppercase()),
                        )
                    })
                    .children(items.into_iter().map(|(text, key)| {
                        div()
                            .flex()
                            .items_start()
                            .gap(px(10.))
                            .child(div().flex_none().text_color(rgb(t.colors.faint)).child("+"))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(self.render_markdown(&markdown::parse(&text))),
                            )
                            .children(key.map(|k| components::keycap(t, k)))
                    }))
            }));
        let page = n.page.clone();
        let (main_label, main_key, later) = match mode {
            NotesMode::Ready => ("Restart now", "↵", true),
            NotesMode::Download => ("Download", "↵", true),
            NotesMode::Installed => ("Got it", "↵", false),
        };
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
                        .max_w(px(540.))
                        .max_h(gpui::relative(0.84))
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .p(px(20.))
                        .rounded(px(crate::settings::rr(12.)))
                        .border_1()
                        .border_color(rgba(t.colors.hairline_strong))
                        .bg(rgb(t.colors.surface))
                        .shadow_lg()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(title)
                                .children(sub.map(|s| {
                                    div()
                                        .text_size(components::fs(13.))
                                        .text_color(rgb(t.colors.muted))
                                        .child(s)
                                })),
                        )
                        .child(
                            div()
                                .id("notes-body")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .text_size(components::fs(14.))
                                .child(list),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .when(!page.is_empty() && mode != NotesMode::Download, |d| {
                                    d.child(
                                        div()
                                            .id("notes-page")
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .text_size(components::fs(13.))
                                            .text_color(rgb(t.colors.muted))
                                            .hover(|d| d.text_color(rgb(t.colors.ink)))
                                            .child(components::keycap(
                                                t,
                                                self.kl(KeyAction::OpenOnGithub),
                                            ))
                                            .child(if mode == NotesMode::Installed {
                                                "all release notes"
                                            } else {
                                                "release notes"
                                            })
                                            .on_click(move |_, _, cx| cx.open_url(&page)),
                                    )
                                })
                                .child(div().flex_1())
                                .when(later, |d| {
                                    d.child(
                                        components::button(
                                            t,
                                            "notes-later",
                                            ButtonKind::Ghost,
                                            None,
                                            "Later",
                                            Some("esc"),
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.update_notes_key(KeyAction::Cancel, cx)
                                            }),
                                        ),
                                    )
                                })
                                .child(
                                    components::button(
                                        t,
                                        "notes-main",
                                        ButtonKind::Primary,
                                        None,
                                        main_label,
                                        Some(main_key),
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.update_notes_key(KeyAction::Confirm, cx)
                                        },
                                    )),
                                ),
                        ),
                ),
        )
    }

    /// What the notes open is about: a ready update, one to download, or
    /// the version just installed.
    fn notes_mode(&self, n: &Notes) -> NotesMode {
        match self.update.as_ref() {
            Some(o) if o.release.version.to_string() == n.version => match o.stage {
                UpdateStage::Ready { .. } | UpdateStage::Fake => NotesMode::Ready,
                _ => NotesMode::Download,
            },
            _ if n.version == env!("CARGO_PKG_VERSION") => NotesMode::Installed,
            _ => NotesMode::Download,
        }
    }

    /// Keys while the notes are open: esc closes (later), ↵ does the main
    /// thing (restart, download, or close after an update), o the notes on
    /// GitHub.
    pub(super) fn update_notes_key(&mut self, action: KeyAction, cx: &mut Context<Self>) {
        let Some(n) = self.update_notes.clone() else {
            return;
        };
        match (action, self.notes_mode(&n)) {
            (KeyAction::Cancel, _) | (KeyAction::Confirm, NotesMode::Installed) => {
                self.update_notes = None
            }
            (KeyAction::Confirm, NotesMode::Ready) => self.restart_to_update(cx),
            (KeyAction::Confirm, NotesMode::Download) | (KeyAction::OpenOnGithub, _)
                if !n.page.is_empty() =>
            {
                cx.open_url(&n.page)
            }
            _ => {}
        }
        cx.notify();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotesMode {
    Ready,
    Download,
    Installed,
}

fn heading(text: String) -> gpui::Div {
    div()
        .text_size(components::fs(18.))
        .font_weight(gpui::FontWeight::BOLD)
        .child(text)
}

/// A list of the notes: its heading, and each item with its key.
type NoteSection = (Option<String>, Vec<(String, Option<String>)>);

/// The notes as lists under their headings: (heading, [(item, key)]).
/// "## Fixes" → "Fixes"; "- Tab goes round all tabs. [⇥]" → the item and
/// its key. Lines that are no list item join the item or paragraph before.
fn note_sections(notes: &str) -> Vec<NoteSection> {
    let mut out: Vec<NoteSection> = Vec::new();
    for line in notes.lines() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        if let Some(h) = l.strip_prefix('#') {
            out.push((
                Some(h.trim_start_matches('#').trim().to_string()),
                Vec::new(),
            ));
            continue;
        }
        if out.is_empty() {
            out.push((None, Vec::new()));
        }
        let items = &mut out.last_mut().expect("pushed above").1;
        match l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")) {
            Some(item) => items.push(split_key(item.trim())),
            None => match items.last_mut() {
                Some((text, _)) => {
                    text.push(' ');
                    text.push_str(l);
                }
                None => items.push((l.to_string(), None)),
            },
        }
    }
    out.retain(|(_, items)| !items.is_empty());
    out
}

/// "Opens the summary. [d]" → ("Opens the summary.", Some("d")).
fn split_key(item: &str) -> (String, Option<String>) {
    if let Some(rest) = item.strip_suffix(']')
        && let Some((text, key)) = rest.rsplit_once(" [")
        && !key.is_empty()
        && key.chars().count() <= 6
    {
        return (text.trim_end().to_string(), Some(key.to_string()));
    }
    (item.to_string(), None)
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
    fn notes_are_lists_under_their_headings_with_keys() {
        let s = note_sections(
            "## New\n\n- Opens the summary. [d]\n- Two\n  lines\n\n## Fixes\n\n- Tab goes round. [⇥]",
        );
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].0.as_deref(), Some("New"));
        assert_eq!(s[0].1[0], ("Opens the summary.".into(), Some("d".into())));
        assert_eq!(s[0].1[1], ("Two lines".into(), None));
        assert_eq!(s[1].1[0], ("Tab goes round.".into(), Some("⇥".into())));
        assert_eq!(
            split_key("A link [here](x)"),
            ("A link [here](x)".into(), None)
        );
    }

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
