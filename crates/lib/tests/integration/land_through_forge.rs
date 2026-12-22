//! Landing by having the forge merge, against a stand-in for GitHub served here.

use std::{cell::Cell, collections::BTreeSet, thread};

use cabaret_forge::github::GitHub;
use cabaret_lib::{
    Identity, Landing, Reviewing, RevisionId,
    log::{ForgeEvent, LogAction},
    safeguard::SafeguardKind,
};
use expect_test::expect;

use super::fixture::{Fixture, PLACE, bob, id, landed_into};

/// The repository `owner/name` of a GitHub that answers each request, given its method, path and
/// body, as `answer` does.
fn github(answer: impl Fn(&str, &str, &str) -> String + Send + 'static) -> GitHub {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let api = format!("http://{}", server.server_addr());
    thread::spawn(move || {
        for mut request in server.incoming_requests() {
            let mut body = String::new();
            request.as_reader().read_to_string(&mut body).unwrap();
            let path = request.url().strip_prefix("/repos/owner/name").unwrap_or(request.url());
            let answer = answer(request.method().as_str(), path, &body);
            request.respond(tiny_http::Response::from_string(answer)).unwrap();
        }
    });
    GitHub::at("token".into(), "owner".into(), "name".into(), api)
}

/// What GitHub lists of `child`'s pull request.
const LISTED: &str = r#"[{
    "number": 1, "state": "open", "updated_at": "2026-01-01T00:00:00Z",
    "head": {"ref": "child", "repo": {"id": 1}}, "base": {"ref": "main", "repo": {"id": 1}}
}]"#;

/// A repository on an origin, where `child` is ready to land into `main` and has a forge change.
fn ready() -> (Fixture, Fixture) {
    let origin = Fixture::bare();
    origin.solo_root("main", &[("greeting.txt", "hello\n")]);
    let clone = Fixture::with_origin(&origin);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    clone.create("child", "main", &bob());
    clone.commit("child", &[("child.txt", "child\n")]);
    clone.mark_all("child");
    clone.endorse("child");
    let opened = ForgeEvent {
        id: "opened".parse().unwrap(),
        author: Identity("github:bob".into()),
        time: 20,
        place: PLACE,
        actions: vec![LogAction::SetTitle { title: Some("child".into()) }],
    };
    clone.cabaret.import_forge_events(&id("child"), &[opened]).unwrap();
    (origin, clone)
}

/// As where its parent landed and nothing has yet told the forge that it is now on `main`.
#[test]
fn forge_change_into_another_branch_is_not_merged() {
    let (_origin, clone) = ready();
    let github = github(|method, path, _| match (method, path) {
        ("GET", path) if path.starts_with("/pulls?") => LISTED.to_owned(),
        ("POST", "/graphql") => r#"{"data": {"repository": {"pullRequest":
            {"id": "PR_1", "baseRefName": "landed-parent", "isMergeQueueEnabled": false}}}}"#
            .to_owned(),
        _ => panic!("GitHub was asked to {method} {path}"),
    });
    let merge = clone.cabaret.forge_merge(&id("child"), &BTreeSet::new()).unwrap().unwrap();
    let error = clone.cabaret.land_through(&github, &merge).unwrap_err();
    expect!["pull request 1 merges into landed-parent, not main; retarget it first"].assert_eq(&format!("{error:?}"));
}

/// What GitHub tells of `child`'s pull request, its head being `head`, after `events`.
fn history(head: RevisionId, events: &str) -> String {
    format!(
        r#"{{"data": {{"repository": {{"pullRequest": {{
            "id": "PR_1", "createdAt": "2026-01-01T00:00:00Z", "title": "child", "isDraft": false,
            "baseRefName": "main", "headRefName": "child", "headRefOid": "{head}",
            "author": {{"login": "bob"}}, "body": "", "includesCreatedEdit": false,
            "userContentEdits": {{"pageInfo": {{"hasNextPage": false}}, "nodes": []}},
            "timelineItems": {{"pageInfo": {{"hasNextPage": false}}, "nodes": [{events}]}}
        }}}}}}}}"#
    )
}

/// Origin merges `child` when asked to, and tells of having done so.
#[test]
fn land_is_recorded_though_syncing_imports_nothing() {
    let (origin, clone) = ready();
    let base = clone.tip("main");
    let head = clone.tip("child");
    let merged = Cell::new(None);
    let github = github(move |method, path, body| match (method, path) {
        ("GET", path) if path.starts_with("/pulls?") => LISTED.to_owned(),
        ("PUT", "/pulls/1/merge") => {
            merged.set(Some(origin.merge("main", "child", &[])));
            format!(r#"{{"sha": "{}"}}"#, merged.get().unwrap())
        }
        ("GET", path) if path == format!("/compare/{base}...{head}?per_page=1") => {
            format!(r#"{{"merge_base_commit": {{"sha": "{base}"}}}}"#)
        }
        ("POST", "/graphql") if body.contains("isMergeQueueEnabled") => r#"{"data": {"repository": {"pullRequest":
            {"id": "PR_1", "baseRefName": "main", "isMergeQueueEnabled": false}}}}"#
            .to_owned(),
        ("POST", "/graphql") => {
            let commit = merged.get().unwrap();
            history(
                head,
                &format!(
                    r#"{{"__typename": "MergedEvent", "id": "ME_1", "createdAt": "2026-01-01T00:01:00Z",
                        "actor": {{"login": "bob"}},
                        "commit": {{"oid": "{commit}", "parents": {{"nodes": [{{"oid": "{base}"}}, {{"oid": "{head}"}}]}}}}}}"#
                ),
            )
        }
        _ => panic!("GitHub was asked to {method} {path}"),
    });
    let merge = clone.cabaret.forge_merge(&id("child"), &BTreeSet::new()).unwrap().unwrap();
    let landing = clone.cabaret.land_through(&github, &merge).unwrap();
    assert_eq!(landed_into(landing), id("main"));
    let child = clone.snapshot("child");
    assert!(child.archived);
    assert_eq!(child.landed, Some(clone.tip("main")));
    assert_eq!(clone.parents(clone.tip("main")), [base, head]);
}

/// The next sync would find nothing new in the approval that landing imported.
#[test]
fn approval_imported_as_landing_queues_opens_review_by_all() {
    let (_origin, clone) = ready();
    clone.cabaret.add_owner(&id("child"), &Identity("github:carol".into())).unwrap();
    // Its lone owner's endorsement already opened it.
    clone.request_review("child");
    let head = clone.tip("child");
    let github = github(move |method, path, body| match (method, path) {
        ("GET", path) if path.starts_with("/pulls?") => LISTED.to_owned(),
        ("POST", "/graphql") if body.contains("isMergeQueueEnabled") => r#"{"data": {"repository": {"pullRequest":
            {"id": "PR_1", "baseRefName": "main", "isMergeQueueEnabled": true}}}}"#
            .to_owned(),
        ("POST", "/graphql") if body.contains("enqueuePullRequest") => {
            r#"{"data": {"enqueuePullRequest": {"mergeQueueEntry": {"id": "MQE_1"}}}}"#.to_owned()
        }
        ("POST", "/graphql") => history(
            head,
            &format!(
                r#"{{"__typename": "PullRequestReview", "id": "PRR_1", "submittedAt": "2026-01-01T00:01:00Z",
                    "author": {{"login": "carol"}}, "state": "APPROVED", "commit": {{"oid": "{head}"}}}},
                {{"__typename": "AddedToMergeQueueEvent", "id": "AMQ_1", "createdAt": "2026-01-01T00:02:00Z",
                    "actor": {{"login": "bob"}}}}"#
            ),
        ),
        _ => panic!("GitHub was asked to {method} {path}"),
    });
    let allow = BTreeSet::from([SafeguardKind::Unreviewed, SafeguardKind::Unendorsed]);
    let merge = clone.cabaret.forge_merge(&id("child"), &allow).unwrap().unwrap();
    assert_eq!(clone.cabaret.land_through(&github, &merge).unwrap(), Landing::Queued { into: id("main") });
    assert_eq!(clone.snapshot("child").reviewing, Reviewing::All);
}
