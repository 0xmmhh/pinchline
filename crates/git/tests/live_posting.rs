//! Live tests of posting to a real pull request (user, 2026-12-13): comments
//! on several lines, suggested changes, and a review or "Comment now" while
//! you have a review started on github.com and left unsent.
//!
//! They write to GitHub, so they run only against a test pull request you
//! name, one at a time (they share your one unsent review):
//! `PINCHLINE_LIVE_PR=owner/repo#1 cargo test -p git --test live_posting -- --ignored --test-threads=1 --nocapture`
//!
//! The pull request must change `README.md` with lines 13 to 15 in its diff.

use git::{GithubRest, PrRef, ReviewComment, Side, SystemRunner, Verdict};
use serde_json::Value;

fn live_pr() -> Option<PrRef> {
    let spec = std::env::var("PINCHLINE_LIVE_PR").ok()?;
    let (repo, n) = spec.split_once('#')?;
    let (owner, name) = repo.split_once('/')?;
    Some(PrRef::new(owner, name, n.parse().ok()?))
}

fn gh_json(args: &[&str]) -> Value {
    let out = std::process::Command::new("gh")
        .args(args)
        .output()
        .expect("gh");
    assert!(
        out.status.success(),
        "gh {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("json")
}

fn gh_send(args: &[&str], body: &Value) -> Value {
    use std::io::Write;
    let mut child = std::process::Command::new("gh")
        .args(args)
        .args(["--input", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("gh");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(body.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "gh {args:?} failed");
    serde_json::from_slice(&out.stdout).unwrap_or(Value::Null)
}

fn base(pr: &PrRef) -> String {
    format!("repos/{}/{}/pulls/{}", pr.owner, pr.repo, pr.number)
}

/// Start an unsent review with one comment, as github.com does.
fn start_unsent_review(pr: &PrRef, head: &str, note: &str) -> u64 {
    let r = gh_send(
        &["api", &format!("{}/reviews", base(pr)), "--method", "POST"],
        &serde_json::json!({
            "commit_id": head,
            "comments": [{ "path": "README.md", "line": 14, "side": "RIGHT", "body": note }],
        }),
    );
    assert_eq!(r["state"], "PENDING");
    r["id"].as_u64().unwrap()
}

fn review_comments(pr: &PrRef, review: u64) -> Vec<Value> {
    gh_json(&["api", &format!("{}/reviews/{review}/comments", base(pr))])
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn stamp(what: &str) -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    format!("[test {secs}] {what}")
}

fn range_suggestion(body: &str) -> ReviewComment {
    ReviewComment {
        path: "README.md".into(),
        side: Side::New,
        line: 15,
        body: format!(
            "{body}\n\n```suggestion\n| GET | `/api/orders/{{id}}` | one order |\n| POST | `/api/orders` | create an order (201 + Location) |\n| DELETE | `/api/orders/{{id}}` | remove an order |\n```"
        ),
        start: Some((Side::New, 13)),
    }
}

/// The newest review comment whose body starts with `body`.
fn find_comment(pr: &PrRef, body: &str) -> Value {
    let all = gh_json(&["api", "--paginate", &format!("{}/comments", base(pr))]);
    all.as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|c| c["body"].as_str().is_some_and(|b| b.starts_with(body)))
        .cloned()
        .unwrap_or_else(|| panic!("no comment starting {body:?}"))
}

#[test]
#[ignore = "writes to the pull request named in PINCHLINE_LIVE_PR"]
fn a_comment_now_on_three_lines_with_a_suggestion() {
    let Some(pr) = live_pr() else { return };
    let gh = GithubRest::new(SystemRunner);
    assert!(
        gh.pending_review(&pr).unwrap().is_none(),
        "clear your unsent review first"
    );
    let head = gh.head_sha(&pr).unwrap();
    let body = stamp("comment now on lines 13-15 with a suggestion");
    let joined = gh
        .post_inline_comment(&pr, &head, &range_suggestion(&body))
        .unwrap();
    assert!(!joined, "posted on its own");
    let c = find_comment(&pr, &body);
    assert_eq!(c["start_line"], 13);
    assert_eq!(c["line"], 15);
    assert_eq!(c["side"], "RIGHT");
    assert_eq!(c["start_side"], "RIGHT");
    assert!(c["body"].as_str().unwrap().contains("```suggestion\n"));
    println!("posted {}", c["html_url"]);
}

#[test]
#[ignore = "writes to the pull request named in PINCHLINE_LIVE_PR"]
fn a_review_with_a_range_and_a_suggestion() {
    let Some(pr) = live_pr() else { return };
    let gh = GithubRest::new(SystemRunner);
    assert!(
        gh.pending_review(&pr).unwrap().is_none(),
        "clear your unsent review first"
    );
    let head = gh.head_sha(&pr).unwrap();
    let body = stamp("review: range with a suggestion");
    let one = stamp("review: one line");
    let sent = gh
        .submit_review(
            &pr,
            &head,
            true,
            Verdict::Comment,
            &stamp("review body"),
            &[
                range_suggestion(&body),
                ReviewComment {
                    path: "README.md".into(),
                    side: Side::New,
                    line: 14,
                    body: one.clone(),
                    start: None,
                },
            ],
        )
        .unwrap();
    assert_eq!((sent.comment_count, sent.joined), (2, 0));
    let c = find_comment(&pr, &body);
    assert_eq!(
        (c["start_line"].clone(), c["line"].clone()),
        (13.into(), 15.into())
    );
    let single = find_comment(&pr, &one);
    assert!(single["start_line"].is_null());
    assert_eq!(single["line"], 14);
    assert!(gh.pending_review(&pr).unwrap().is_none());
}

#[test]
#[ignore = "writes to the pull request named in PINCHLINE_LIVE_PR"]
fn a_review_joins_the_review_left_unsent_on_github() {
    let Some(pr) = live_pr() else { return };
    let gh = GithubRest::new(SystemRunner);
    let head = gh.head_sha(&pr).unwrap();
    let web = stamp("left unsent on github.com");
    let id = match gh.pending_review(&pr).unwrap() {
        Some(p) => p.id,
        None => start_unsent_review(&pr, &head, &web),
    };
    let before = review_comments(&pr, id).len();
    let body = stamp("from the app, joins the unsent review");
    let sent = gh
        .submit_review(
            &pr,
            &head,
            true,
            Verdict::Comment,
            &stamp("verdict text"),
            &[range_suggestion(&body)],
        )
        .unwrap();
    assert_eq!(sent.joined, before);
    assert_eq!(sent.comment_count, before + 1);
    assert!(
        gh.pending_review(&pr).unwrap().is_none(),
        "the unsent review went out"
    );
    let review = gh_json(&["api", &format!("{}/reviews/{id}", base(&pr))]);
    assert_eq!(review["state"], "COMMENTED");
    assert_eq!(review_comments(&pr, id).len(), before + 1);
    // The per-review list leaves out line numbers: read the PR's list.
    let mine = find_comment(&pr, &body);
    assert_eq!(mine["pull_request_review_id"], id, "in the same review");
    assert_eq!(
        (mine["start_line"].clone(), mine["line"].clone()),
        (13.into(), 15.into())
    );
    assert_eq!(mine["side"], "RIGHT");
    println!("sent {}", review["html_url"]);
}

#[test]
#[ignore = "writes to the pull request named in PINCHLINE_LIVE_PR"]
fn comment_now_joins_the_unsent_review_and_stays_unsent() {
    let Some(pr) = live_pr() else { return };
    let gh = GithubRest::new(SystemRunner);
    let head = gh.head_sha(&pr).unwrap();
    assert!(
        gh.pending_review(&pr).unwrap().is_none(),
        "clear your unsent review first"
    );
    let id = start_unsent_review(&pr, &head, &stamp("left unsent on github.com"));
    let body = stamp("comment now while a review is unsent");
    let joined = gh
        .post_inline_comment(
            &pr,
            &head,
            &ReviewComment {
                path: "README.md".into(),
                side: Side::New,
                line: 15,
                body: body.clone(),
                start: Some((Side::New, 14)),
            },
        )
        .unwrap();
    assert!(joined, "it joined the unsent review");
    let p = gh.pending_review(&pr).unwrap().expect("still unsent");
    assert_eq!((p.id, p.comments), (id, 2));
    let comments = review_comments(&pr, id);
    assert!(comments.iter().any(|c| c["body"] == body.as_str()));
    // Throw the unsent review away again (only an unsent one can be deleted).
    gh_json(&[
        "api",
        "--method",
        "DELETE",
        &format!("{}/reviews/{id}", base(&pr)),
    ]);
    assert!(gh.pending_review(&pr).unwrap().is_none());
}

#[test]
#[ignore = "writes to the pull request named in PINCHLINE_LIVE_PR"]
fn a_verdict_with_no_comments_sends_the_unsent_review() {
    let Some(pr) = live_pr() else { return };
    let gh = GithubRest::new(SystemRunner);
    let head = gh.head_sha(&pr).unwrap();
    assert!(
        gh.pending_review(&pr).unwrap().is_none(),
        "clear your unsent review first"
    );
    let id = start_unsent_review(&pr, &head, &stamp("unsent, then a bare verdict"));
    // Only text from the app: the comment left on github.com goes with it.
    // (A comment, not an approval: the test must not approve the PR.)
    let sent = gh
        .submit_review(
            &pr,
            &head,
            true,
            Verdict::Comment,
            &stamp("verdict only"),
            &[],
        )
        .unwrap();
    assert_eq!((sent.comment_count, sent.joined), (1, 1));
    let review = gh_json(&["api", &format!("{}/reviews/{id}", base(&pr))]);
    assert_eq!(review["state"], "COMMENTED");
    assert!(gh.pending_review(&pr).unwrap().is_none());
    println!("sent {}", review["html_url"]);
}
