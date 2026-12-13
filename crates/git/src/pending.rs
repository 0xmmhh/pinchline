//! Your unsent ("pending") review on GitHub (user, 2026-12-13). GitHub keeps
//! one per person and pull request: a review started on github.com and left
//! unsent made both "Finish review" and "Comment now" fail with 422 ("can
//! only have one pending review per pull request"). The app now adds its
//! comments to that review and sends it, as github.com would.

use crate::{Entry, EntryKind, GitError, GithubRest, PrRef, ReviewComment, Runner};

/// Your unsent review: its REST id, its GraphQL node id, how many comments
/// it already holds and those comments (GitHub's REST list of a pull
/// request's comments leaves unsent ones out).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingReview {
    pub id: u64,
    pub node_id: String,
    pub comments: usize,
    pub entries: Vec<Entry>,
}

/// Your unsent review with its first 100 comments. GitHub shows a pending
/// review to its author only, so the one found is yours.
const PENDING: &str = "query($owner:String!,$name:String!,$number:Int!){repository(\
owner:$owner,name:$name){pullRequest(number:$number){reviews(states:PENDING,first:1){\
nodes{id databaseId comments(first:100){totalCount nodes{databaseId path line startLine \
body createdAt diffHunk author{login __typename} replyTo{databaseId}}}}}}}}";

const ADD_THREAD: &str = "mutation($review:ID!,$path:String!,$body:String!,$line:Int!,\
$side:DiffSide!,$startLine:Int,$startSide:DiffSide){addPullRequestReviewThread(input:{\
pullRequestReviewId:$review,path:$path,body:$body,line:$line,side:$side,\
startLine:$startLine,startSide:$startSide}){thread{id}}}";

const SUBMIT: &str = "mutation($review:ID!,$event:PullRequestReviewEvent!,$body:String){\
submitPullRequestReview(input:{pullRequestReviewId:$review,event:$event,body:$body}){\
pullRequestReview{state}}}";

/// Your unsent review in the reply to [`PENDING`].
pub fn parse_pending(v: &serde_json::Value) -> Option<PendingReview> {
    let r = v
        .pointer("/data/repository/pullRequest/reviews/nodes")?
        .as_array()?
        .first()?;
    let comments = r.get("comments")?;
    let entries = comments
        .get("nodes")
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().filter_map(unsent_entry).collect())
        .unwrap_or_default();
    Some(PendingReview {
        id: r.get("databaseId")?.as_u64()?,
        node_id: r.get("id")?.as_str()?.to_string(),
        comments: comments.get("totalCount")?.as_u64()? as usize,
        entries,
    })
}

/// One comment of your unsent review, as the conversation holds comments.
fn unsent_entry(c: &serde_json::Value) -> Option<Entry> {
    let text = |k: &str| {
        c.get(k)
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
    };
    let line = |k: &str| {
        c.get(k)
            .and_then(serde_json::Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
    };
    let id = c.get("databaseId").and_then(serde_json::Value::as_u64);
    let diff_hunk = text("diffHunk").filter(|h| !h.is_empty());
    // GraphQL gives a comment no side: the hunk GitHub keeps ends on the
    // commented line, a removed one (`-`) on the old side.
    let side = match diff_hunk.as_deref().and_then(|h| h.lines().last()) {
        Some(l) if l.starts_with('-') => "LEFT",
        _ => "RIGHT",
    };
    Some(Entry {
        id,
        bot: c
            .pointer("/author/__typename")
            .and_then(serde_json::Value::as_str)
            == Some("Bot"),
        author: c
            .pointer("/author/login")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        body: text("body").unwrap_or_default(),
        created_at: text("createdAt")?,
        kind: EntryKind::Inline {
            path: text("path").unwrap_or_default(),
            line: line("line"),
            id,
            reply_to: c
                .pointer("/replyTo/databaseId")
                .and_then(serde_json::Value::as_u64),
            diff_hunk,
            side: Some(side.to_string()),
            start_line: line("startLine"),
        },
        unsent: true,
    })
}

/// The variables of [`ADD_THREAD`] for `c` on review `review`.
pub fn thread_variables(review: &str, c: &ReviewComment) -> serde_json::Value {
    let mut v = serde_json::json!({
        "review": review,
        "path": c.path,
        "body": c.body,
        "line": c.line,
        "side": c.side.gh_name(),
    });
    if let Some((side, line)) = c.start {
        v["startLine"] = line.into();
        v["startSide"] = side.gh_name().into();
    }
    v
}

impl<R: Runner> GithubRest<R> {
    /// Your unsent review on `pr`, if you have one.
    pub fn pending_review(&self, pr: &PrRef) -> Result<Option<PendingReview>, GitError> {
        let v = self.graphql(
            PENDING,
            serde_json::json!({ "owner": pr.owner, "name": pr.repo, "number": pr.number }),
        )?;
        Ok(parse_pending(&v))
    }

    fn graphql(
        &self,
        query: &str,
        variables: serde_json::Value,
    ) -> Result<serde_json::Value, GitError> {
        let payload = serde_json::to_vec(&serde_json::json!({
            "query": query,
            "variables": variables,
        }))
        .map_err(|e| GitError::Parse(e.to_string()))?;
        let out = self.runner.run(
            "gh",
            &["api", "graphql", "--input", "-"],
            None,
            Some(&payload),
        )?;
        let v: serde_json::Value =
            serde_json::from_str(&out).map_err(|e| GitError::Parse(e.to_string()))?;
        crate::github::reject_graphql_errors(&v)?;
        Ok(v)
    }

    /// Add `c` to your unsent review `review` (its node id).
    pub fn add_to_pending(&self, review: &str, c: &ReviewComment) -> Result<(), GitError> {
        self.graphql(ADD_THREAD, thread_variables(review, c))
            .map(drop)
    }

    /// Send your unsent review `review` as `event` with `body`.
    pub fn submit_pending(&self, review: &str, event: &str, body: &str) -> Result<(), GitError> {
        self.graphql(
            SUBMIT,
            serde_json::json!({ "review": review, "event": event, "body": body }),
        )
        .map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Side;

    /// GitHub's reply, trimmed (2026-12-13, 0xjjdd/orders-api#1).
    const REPLY: &str = r#"{"data":{"repository":{"pullRequest":{"reviews":{"nodes":[{
        "id":"PRR_kwDO","databaseId":6321098792,"comments":{"totalCount":3,"nodes":[
        {"databaseId":4905230352,"path":"README.md","line":12,"startLine":null,
         "body":"left unsent","createdAt":"2026-12-13T17:15:19Z",
         "diffHunk":"@@ -11,4 +11,5 @@\n |---|\n | GET |","author":{"login":"me","__typename":"User"},"replyTo":null},
        {"databaseId":2,"path":"a.rs","line":15,"startLine":13,"body":"range",
         "createdAt":"2026-12-13T17:16:00Z","diffHunk":"@@ -1 +1 @@\n-old","author":{"login":"me","__typename":"User"},
         "replyTo":{"databaseId":7}}]}}]}}}}}"#;

    #[test]
    fn your_unsent_review_comes_with_its_comments() {
        let v: serde_json::Value = serde_json::from_str(REPLY).unwrap();
        let p = parse_pending(&v).unwrap();
        assert_eq!(
            (p.id, p.node_id.as_str(), p.comments),
            (6321098792, "PRR_kwDO", 3)
        );
        assert_eq!(p.entries.len(), 2);
        assert!(p.entries.iter().all(|e| e.unsent && e.author == "me"));
        let EntryKind::Inline { line, side, .. } = &p.entries[0].kind else {
            panic!()
        };
        assert_eq!((*line, side.as_deref()), (Some(12), Some("RIGHT")));
        let EntryKind::Inline {
            line,
            start_line,
            side,
            reply_to,
            ..
        } = &p.entries[1].kind
        else {
            panic!()
        };
        assert_eq!((*line, *start_line), (Some(15), Some(13)));
        assert_eq!((side.as_deref(), *reply_to), (Some("LEFT"), Some(7)));
    }

    #[test]
    fn no_unsent_review_is_none() {
        let v = serde_json::json!({"data":{"repository":{"pullRequest":{"reviews":{"nodes":[]}}}}});
        assert_eq!(parse_pending(&v), None);
    }

    #[test]
    fn a_range_adds_its_start_line_and_side() {
        let mut c = ReviewComment {
            path: "README.md".into(),
            side: Side::New,
            line: 15,
            body: "x".into(),
            start: None,
        };
        let one = thread_variables("R", &c);
        assert_eq!(one["line"], 15);
        assert_eq!(one["side"], "RIGHT");
        assert!(one.get("startLine").is_none());
        c.start = Some((Side::New, 13));
        let range = thread_variables("R", &c);
        assert_eq!(range["startLine"], 13);
        assert_eq!(range["startSide"], "RIGHT");
        assert_eq!(range["review"], "R");
    }
}
