//! What the agent may do (`agent::permissions`), with the user's settings,
//! and the questions it asks the user ("may I open …?").
//!
//! A question waits in a queue the window shows as a card in the top-right
//! corner (`view::permits`), with Allow once, Always allow <site> and
//! Refuse. Nobody answering within [`ASK_TIMEOUT`] refuses.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent::permissions::{Ask, Asker, DEFAULT_SITES, Fetch, Policy};

/// How long a question waits for the user.
pub const ASK_TIMEOUT: Duration = Duration::from_secs(120);

/// The user's answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Once,
    /// Allow, and add the site to Settings → allowed sites.
    AlwaysSite,
    Refuse,
}

struct Pending {
    id: u64,
    ask: Ask,
    tx: Sender<Answer>,
}

static QUEUE: Mutex<Vec<Pending>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);
/// Bumped whenever the queue changes, so the window knows to redraw.
static VERSION: AtomicU64 = AtomicU64::new(0);

/// The rules for an agent working in `cwd`, from the settings.
pub fn policy(cwd: &Path) -> Policy {
    let s = crate::settings::get();
    Policy {
        fetch: fetch_mode(),
        sites: s
            .fetch_sites
            .unwrap_or_else(|| DEFAULT_SITES.iter().map(|s| s.to_string()).collect()),
        asker: Some(asker()),
        ..Policy::reading(cwd)
    }
}

/// Settings → Agent web access.
pub fn fetch_mode() -> Fetch {
    Fetch::parse(
        crate::settings::get()
            .agent_fetch
            .as_deref()
            .unwrap_or("ask"),
    )
}

/// Asks the user through the queue; blocks the calling thread.
fn asker() -> Asker {
    Arc::new(|ask: &Ask| {
        let (tx, rx) = mpsc::channel();
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut q) = QUEUE.lock() {
            q.push(Pending {
                id,
                ask: ask.clone(),
                tx,
            });
        }
        VERSION.fetch_add(1, Ordering::SeqCst);
        let answer = rx.recv_timeout(ASK_TIMEOUT).unwrap_or(Answer::Refuse);
        remove(id);
        match answer {
            Answer::Once => true,
            Answer::AlwaysSite => {
                if let Some(host) = &ask.host {
                    allow_site(host);
                }
                true
            }
            Answer::Refuse => false,
        }
    })
}

fn remove(id: u64) {
    if let Ok(mut q) = QUEUE.lock() {
        let before = q.len();
        q.retain(|p| p.id != id);
        if q.len() != before {
            VERSION.fetch_add(1, Ordering::SeqCst);
        }
    }
}

/// Add `host` to the allowed sites.
fn allow_site(host: &str) {
    let mut s = crate::settings::get();
    let mut sites = s
        .fetch_sites
        .clone()
        .unwrap_or_else(|| DEFAULT_SITES.iter().map(|s| s.to_string()).collect());
    if !sites.iter().any(|h| h.eq_ignore_ascii_case(host)) {
        sites.push(host.to_ascii_lowercase());
        s.fetch_sites = Some(sites);
        let _ = crate::settings::set(s);
    }
}

/// The questions waiting, oldest first.
pub fn pending() -> Vec<(u64, Ask)> {
    QUEUE
        .lock()
        .map(|q| q.iter().map(|p| (p.id, p.ask.clone())).collect())
        .unwrap_or_default()
}

/// Answer question `id`.
pub fn answer(id: u64, a: Answer) {
    if let Ok(q) = QUEUE.lock()
        && let Some(p) = q.iter().find(|p| p.id == id)
    {
        let _ = p.tx.send(a);
    }
    remove(id);
}

/// Changes whenever a question comes or goes.
pub fn version() -> u64 {
    VERSION.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(target: &str) -> Ask {
        Ask {
            target: target.into(),
            host: agent::permissions::host_of(target),
            title: String::new(),
        }
    }

    #[test]
    fn a_question_waits_for_the_answer() {
        let a = asker();
        let t = std::thread::spawn(move || a(&ask("https://q1.example/")));
        let id = loop {
            if let Some((id, _)) = pending()
                .into_iter()
                .find(|(_, a)| a.target == "https://q1.example/")
            {
                break id;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        answer(id, Answer::Once);
        assert!(t.join().unwrap());
        assert!(pending().iter().all(|(i, _)| *i != id));

        let a = asker();
        let t = std::thread::spawn(move || a(&ask("https://q2.example/")));
        let id = loop {
            if let Some((id, _)) = pending()
                .into_iter()
                .find(|(_, a)| a.target == "https://q2.example/")
            {
                break id;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        answer(id, Answer::Refuse);
        assert!(!t.join().unwrap());
    }
}
