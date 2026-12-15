//! Review threads of a pull request and whether they are resolved (T-225).
//! GitHub's REST API has no "resolved"; GraphQL has the threads, their state
//! and the `resolveReviewThread` / `unresolveReviewThread` mutations.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::{GitError, GithubRest, PrRef, Runner};

/// The cache key of a PR's thread states, kept so a resolved thread is
/// drawn resolved from the first frame (UI review 2026-12-15, I).
pub fn threads_key(pr: &PrRef) -> String {
    format!("threads-{}-{}-{}", pr.owner, pr.repo, pr.number)
}

/// One review thread: the inline comment that starts it and its state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewThread {
    /// GraphQL node id, for the mutations.
    pub id: String,
    pub resolved: bool,
    /// The code it was written on has changed since.
    pub outdated: bool,
    /// Who resolved it, when it is.
    pub resolved_by: Option<String>,
    /// You may resolve or reopen it (the PR's author and people with write
    /// access can).
    pub can_resolve: bool,
    pub can_unresolve: bool,
}

const THREADS_QUERY: &str =
    "query($owner: String!, $name: String!, $number: Int!, $endCursor: String) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      reviewThreads(first: 100, after: $endCursor) {
        pageInfo { hasNextPage endCursor }
        nodes {
          id isResolved isOutdated viewerCanResolve viewerCanUnresolve
          resolvedBy { login }
          comments(first: 1) { nodes { databaseId } }
        }
      }
    }
  }
}";

const RESOLVE: &str =
    "mutation($id: ID!) { resolveReviewThread(input: {threadId: $id}) { thread { isResolved } } }";
const UNRESOLVE: &str = "mutation($id: ID!) { unresolveReviewThread(input: {threadId: $id}) { thread { isResolved } } }";

/// The threads of `gh api graphql --paginate` output (one JSON object per
/// page), by the REST id of the comment that starts each.
pub fn parse_threads(json: &str) -> Result<HashMap<u64, ReviewThread>, GitError> {
    let mut out = HashMap::new();
    for page in serde_json::Deserializer::from_str(json).into_iter::<serde_json::Value>() {
        let page = page.map_err(|e| GitError::Parse(e.to_string()))?;
        crate::github::reject_graphql_errors(&page)?;
        let nodes = page
            .pointer("/data/repository/pullRequest/reviewThreads/nodes")
            .and_then(|n| n.as_array())
            .ok_or_else(|| GitError::Parse("no review threads in GitHub's reply".into()))?;
        for n in nodes {
            let Some(first) = n
                .pointer("/comments/nodes/0/databaseId")
                .and_then(serde_json::Value::as_u64)
            else {
                continue;
            };
            let flag = |k: &str| n.get(k).and_then(serde_json::Value::as_bool) == Some(true);
            out.insert(
                first,
                ReviewThread {
                    id: n
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    resolved: flag("isResolved"),
                    outdated: flag("isOutdated"),
                    resolved_by: n
                        .pointer("/resolvedBy/login")
                        .and_then(|v| v.as_str())
                        .map(String::from),
                    can_resolve: flag("viewerCanResolve"),
                    can_unresolve: flag("viewerCanUnresolve"),
                },
            );
        }
    }
    Ok(out)
}

impl<R: Runner> GithubRest<R> {
    /// The PR's review threads by the REST id of their first comment.
    pub fn review_threads(&self, pr: &PrRef) -> Result<HashMap<u64, ReviewThread>, GitError> {
        let query = format!("query={THREADS_QUERY}");
        let owner = format!("owner={}", pr.owner);
        let name = format!("name={}", pr.repo);
        let number = format!("number={}", pr.number);
        let out = self.runner.run(
            "gh",
            &[
                "api",
                "graphql",
                "--paginate",
                "-f",
                &query,
                "-f",
                &owner,
                "-f",
                &name,
                "-F",
                &number,
            ],
            None,
            None,
        )?;
        parse_threads(&out)
    }

    /// Resolve the thread `id` (GraphQL node id), or open it again. Returns
    /// the state GitHub reports. Outward-facing: callers act on the user's key.
    pub fn set_thread_resolved(&self, id: &str, resolved: bool) -> Result<bool, GitError> {
        let query = format!("query={}", if resolved { RESOLVE } else { UNRESOLVE });
        let id = format!("id={id}");
        let out = self.runner.run(
            "gh",
            &["api", "graphql", "-f", &query, "-f", &id],
            None,
            None,
        )?;
        let v: serde_json::Value =
            serde_json::from_str(&out).map_err(|e| GitError::Parse(e.to_string()))?;
        crate::github::reject_graphql_errors(&v)?;
        let field = if resolved {
            "resolveReviewThread"
        } else {
            "unresolveReviewThread"
        };
        v.pointer(&format!("/data/{field}/thread/isResolved"))
            .and_then(serde_json::Value::as_bool)
            .ok_or_else(|| GitError::Parse("GitHub did not say whether it is resolved".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FakeRunner;

    const PAGE_1: &str = r#"{"data":{"repository":{"pullRequest":{"reviewThreads":{
        "pageInfo":{"hasNextPage":true,"endCursor":"c1"},
        "nodes":[
          {"id":"T1","isResolved":true,"isOutdated":false,"viewerCanResolve":false,
           "viewerCanUnresolve":true,"resolvedBy":{"login":"ann"},
           "comments":{"nodes":[{"databaseId":77}]}},
          {"id":"T2","isResolved":false,"isOutdated":true,"viewerCanResolve":true,
           "viewerCanUnresolve":false,"resolvedBy":null,"comments":{"nodes":[{"databaseId":78}]}}
        ]}}}}}"#;
    const PAGE_2: &str = r#"{"data":{"repository":{"pullRequest":{"reviewThreads":{
        "pageInfo":{"hasNextPage":false,"endCursor":null},
        "nodes":[{"id":"T3","isResolved":false,"isOutdated":false,"viewerCanResolve":true,
          "viewerCanUnresolve":false,"resolvedBy":null,"comments":{"nodes":[]}}]}}}}}"#;

    #[test]
    fn threads_of_every_page_by_their_first_comment() {
        let t = parse_threads(&format!("{PAGE_1}\n{PAGE_2}")).unwrap();
        assert_eq!(t.len(), 2, "a thread without comments is skipped");
        assert_eq!(
            t[&77],
            ReviewThread {
                id: "T1".into(),
                resolved: true,
                outdated: false,
                resolved_by: Some("ann".into()),
                can_resolve: false,
                can_unresolve: true,
            }
        );
        assert!(!t[&78].resolved && t[&78].outdated && t[&78].can_resolve);
    }

    #[test]
    fn graphql_errors_are_errors() {
        let err = parse_threads(r#"{"errors":[{"message":"Not Found"}]}"#).unwrap_err();
        assert!(err.to_string().contains("Not Found"));
    }

    #[test]
    fn resolving_reports_the_new_state() {
        let gh = GithubRest::new(FakeRunner::new().with(
            "gh",
            &["api", "graphql"],
            r#"{"data":{"resolveReviewThread":{"thread":{"isResolved":true}}}}"#,
        ));
        assert!(gh.set_thread_resolved("T2", true).unwrap());
        let calls = gh.runner.calls.borrow();
        assert!(calls[0].1.iter().any(|a| a.contains("resolveReviewThread")));
        assert!(calls[0].1.iter().any(|a| a == "id=T2"));
    }
}
