//! `PINCHLINE_SCRIPT=<file>`: a timed script of key presses and typing for demo
//! recordings (dev). One step per line, `#` starts a comment:
//!
//! - `wait 1500`: pause 1.5 s.
//! - `keys ⌘j`: replay keys through the keymap (`\n` Enter, `\t` Tab, `\e` esc).
//! - `type Some text`: type into the field being edited, one character at a
//!   time (`\n` is a new line).
//! - `submit`: what ↵ or ⌘↵ does in the field being edited (Ask, comment,
//!   queue filter, Finish review: approve).
//! - `hold j 8 [ms]`: press a key 8 times, 45 ms apart (or `ms`), so the
//!   cursor visibly travels.
//! - `until workspace|description|plan|answer|submitted|suggested [seconds]`: wait for that state
//!   (default at most 120 s).
//! - `mark name`: only a log line.
//!
//! Each step is logged as `<unix ms>\t<kind>\t<arg>` to `PINCHLINE_SCRIPT_LOG`
//! (stderr when unset), so a recording can be cut and annotated against it.

use super::*;
use std::io::Write as _;

fn log(kind: &str, arg: &str) {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let line = format!("{ms}\t{kind}\t{arg}\n");
    match std::env::var("PINCHLINE_SCRIPT_LOG") {
        Ok(path) => {
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                let _ = f.write_all(line.as_bytes());
            }
        }
        Err(_) => eprint!("review: script {line}"),
    }
}

fn unescape(s: &str) -> String {
    s.replace("\\n", "\n")
        .replace("\\t", "\t")
        .replace("\\e", "\u{1b}")
}

impl AppView {
    /// Whether the state a script's `until` waits for has been reached.
    fn script_reached(&self, what: &str) -> bool {
        match what {
            "workspace" => matches!(self.nav.screen, Screen::Workspace { .. }),
            "description" => {
                matches!(self.nav.screen, Screen::Description { .. })
                    && matches!(self.prepare, Prepare::Ready(..))
            }
            // The plan of the active review, or of the PR prepared on the
            // description screen.
            "plan" => {
                self.planning.is_none()
                    && match &self.prepare {
                        Prepare::Ready(_, s)
                            if !matches!(self.nav.screen, Screen::Workspace { .. }) =>
                        {
                            s.planned_by_agent
                        }
                        _ => self.s.planned_by_agent,
                    }
            }
            "answer" => !self.ask_running(),
            "submitted" => self.submitting.is_none(),
            // "Suggest with AI" has filled the code box (or given up).
            "suggested" => !self.suggest_busy,
            _ => true,
        }
    }

    pub(super) fn run_script(&mut self, cx: &mut Context<Self>) {
        let Ok(path) = std::env::var("PINCHLINE_SCRIPT") else {
            return;
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            eprintln!("pinchline: script {path} could not be read");
            return;
        };
        let steps: Vec<(String, String)> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| match l.split_once(' ') {
                Some((k, a)) => (k.to_string(), a.to_string()),
                None => (l.to_string(), String::new()),
            })
            .collect();
        cx.spawn(async move |this, cx| {
            log("start", &path);
            for (kind, arg) in steps {
                match kind.as_str() {
                    "wait" => {
                        let ms = arg.parse().unwrap_or(500);
                        cx.background_executor()
                            .timer(Duration::from_millis(ms))
                            .await;
                    }
                    "keys" => {
                        log("keys", &arg);
                        let keys = unescape(&arg);
                        let _ = this.update(cx, |view, cx| {
                            view.replay_keys(&keys, cx);
                            cx.notify();
                        });
                    }
                    // `size 1440x900`: the window resizes itself (screenshots
                    // where the window manager keeps it small).
                    "size" => {
                        log("size", &arg);
                        if let Some((w, h)) = arg.trim().split_once('x')
                            && let (Ok(w), Ok(h)) = (w.parse::<f32>(), h.parse::<f32>())
                        {
                            cx.update(|cx| {
                                for handle in cx.windows() {
                                    let _ = handle.update(cx, |_, window, _| {
                                        window.resize(gpui::size(gpui::px(w), gpui::px(h)))
                                    });
                                }
                            });
                        }
                    }
                    "hold" => {
                        log("hold", &arg);
                        let mut it = arg.split_whitespace();
                        let key = unescape(it.next().unwrap_or("j"));
                        let n: usize = it.next().and_then(|v| v.parse().ok()).unwrap_or(1);
                        let ms: u64 = it.next().and_then(|v| v.parse().ok()).unwrap_or(45);
                        for _ in 0..n {
                            let _ = this.update(cx, |view, cx| {
                                view.replay_keys(&key, cx);
                                cx.notify();
                            });
                            cx.background_executor()
                                .timer(Duration::from_millis(ms))
                                .await;
                        }
                    }
                    "type" => {
                        log("type", &arg);
                        let mut typed = String::new();
                        for c in unescape(&arg).chars() {
                            typed.push(c);
                            let now = typed.clone();
                            let _ = this.update(cx, |view, cx| {
                                view.script_type = Some(now);
                                cx.notify();
                            });
                            cx.background_executor()
                                .timer(Duration::from_millis(38))
                                .await;
                        }
                        log("typed", "");
                    }
                    // `submit` presses the main button; `submit now` is
                    // "Comment now" in a line comment and the Comment
                    // verdict in Finish review.
                    "submit" => {
                        log("submit", &arg);
                        let now = arg.trim() == "now";
                        let _ = this.update(cx, |view, cx| {
                            match view.composing {
                                Some(Field::Ask) => view.submit_ask(cx),
                                Some(Field::Comment | Field::Suggest) if now => {
                                    view.comment_now(cx)
                                }
                                Some(Field::Comment | Field::Suggest) => view.add_to_review(cx),
                                Some(Field::Verdict) if now => {
                                    view.submit_review(git::Verdict::Comment, cx)
                                }
                                Some(Field::Verdict) => {
                                    view.submit_review(git::Verdict::Approve, cx)
                                }
                                Some(Field::Filter) => {
                                    view.composing = None;
                                    view.focus_field = Some(None);
                                }
                                _ => {}
                            }
                            cx.notify();
                        });
                    }
                    "until" => {
                        let mut it = arg.split_whitespace();
                        let what = it.next().unwrap_or("").to_string();
                        let limit = it.next().and_then(|s| s.parse().ok()).unwrap_or(120u64);
                        let start = Instant::now();
                        loop {
                            let done = this
                                .update(cx, |view, _| view.script_reached(&what))
                                .unwrap_or(true);
                            if done || start.elapsed().as_secs() >= limit {
                                break;
                            }
                            cx.background_executor()
                                .timer(Duration::from_millis(100))
                                .await;
                        }
                        log("reached", &what);
                    }
                    _ => log(&kind, &arg),
                }
            }
            log("end", "");
        })
        .detach();
    }
}
