//! Pull request histories as the events importing records, read from responses GitHub gave.

use std::{collections::BTreeSet, fmt::Write};

use cabaret_forge::github::{CommitStatus, GitHub, Open, Response, StatusState, rate_limited};
use cabaret_types::log;
use expect_test::{Expect, expect};

/// The events of the pull request in `response`, each as its id, time, place in that second unless first, and
/// author over its actions. One that was merged is measured from what it was merged onto, standing in for the
/// merge base GitHub is asked for.
fn events(response: &str) -> String {
    let response: Response = serde_json::from_str(response).unwrap();
    let pull_request = response.pull_request().unwrap();
    let mut out = format!("change {}\n", pull_request.change().unwrap());
    let merge = pull_request.merge().unwrap();
    if merge.is_some_and(|merge| merge.squashed) {
        out.push_str("squashed\n");
    }
    let merge_base = merge.map(|merge| merge.onto);
    for event in pull_request.events(merge_base, &BTreeSet::new()).unwrap() {
        write!(out, "{} at {}", event.id, event.time).unwrap();
        if event.place.nth > 0 {
            write!(out, " nth {}", event.place.nth).unwrap();
        }
        writeln!(out, " by {}", event.author).unwrap();
        for action in log::render(&event.actions).unwrap().lines() {
            writeln!(out, "  {action}").unwrap();
        }
    }
    out
}

fn check(response: &str, expected: &Expect) { expected.assert_eq(&events(response)); }

/// Each comment on it while closed is an event, and only the closing that lasted says where it left the head.
#[test]
fn closed_pull_request_is_commented_on() {
    expect![[r#"
        change rebase-outcome
        PR_kwDOSmvcWM71arpc at 1784817105 by github:carol
          {"action":"unarchive"}
          {"action":"add-owner","owner":"github:carol"}
          {"action":"set-forge-author","author":"github:carol"}
          {"action":"endorse","endorser":"github:carol"}
          {"action":"set-title","title":"Report a conflicted rebase as its outcome, not a failure"}
          {"action":"add-parent","parent":"main"}
          {"action":"set-reviewing","reviewing":"owners"}
          {"action":"set-description","description":null}
        CE_first at 1785582000 by github:octocat
          {"action":"archive","tip":null}
        IC_closed at 1785582000 by github:hubot
        REE_1 at 1785585600 by github:octocat
          {"action":"unarchive"}
        CE_last at 1785592800 by github:octocat
          {"action":"archive","tip":"6dc8ebf9b0aff9b95b048d45174ee7407c22c8e8"}
        PRR_closed at 1785664800 by github:hubot
    "#]]
    .assert_eq(&events(include_str!("github_responses/closed_and_commented_on.json")));
}

#[test]
fn reviewed() {
    check(
        include_str!("github_responses/reviewed.json"),
        &expect![[r#"
            change highlight-next-step
            PR_kwDOSmvcWM8AAAABG1q_Gg at 1791258786 by github:alice
              {"action":"unarchive"}
              {"action":"add-owner","owner":"github:alice"}
              {"action":"set-forge-author","author":"github:alice"}
              {"action":"endorse","endorser":"github:alice"}
              {"action":"set-title","title":"Highlight the next action beneath the lump of metadata"}
              {"action":"add-parent","parent":"main"}
              {"action":"set-reviewing","reviewing":"owners"}
              {"action":"set-description","description":null}
            PRR_kwDOSmvcWM8AAAABQ6TD9w at 1791296599 by github:bob
              {"action":"add-owner","owner":"github:bob"}
              {"action":"unendorse","endorser":"github:bob"}
            RRE_lADOSmvcWM8AAAABVRjCz88AAAAHmPYP5g at 1791314837 by github:alice
              {"action":"add-owner","owner":"github:bob"}
            PRR_kwDOSmvcWM8AAAABRIX4EA at 1791387272 by github:bob
              {"action":"add-owner","owner":"github:bob"}
              {"action":"endorse","endorser":"github:bob"}
            ME_lADOSmvcWM8AAAABVRjCz88AAAAHnURKJw at 1791387281 by github:bob
              {"action":"archive","tip":null}
            CE_lADOSmvcWM8AAAABVRjCz88AAAAHnURKuA at 1791387281 nth 1 by github:bob
              {"action":"archive","tip":"dfb588a94ecd39c50302aa2635f544d5151abb75"}
        "#]],
    );
}

#[test]
fn renamed_and_retargeted() {
    check(
        include_str!("github_responses/renamed_and_retargeted.json"),
        &expect![[r#"
            change rebase-outcome
            PR_kwDOSmvcWM71arpc at 1784817105 by github:carol
              {"action":"unarchive"}
              {"action":"add-owner","owner":"github:carol"}
              {"action":"set-forge-author","author":"github:carol"}
              {"action":"endorse","endorser":"github:carol"}
              {"action":"set-title","title":"rebase-outcome"}
              {"action":"add-parent","parent":"fix-and-commit"}
              {"action":"set-reviewing","reviewing":"owners"}
              {"action":"set-description","description":null}
            RTE_lADOSmvcWM8AAAABJ6GDic8AAAAGnAhnkg at 1784817126 by github:carol
              {"action":"set-title","title":"Report a conflicted rebase as its outcome, not a failure"}
            BRCE_lADOSmvcWM8AAAABJ6GDic8AAAAGnAvzwQ at 1784817398 by github:bob
              {"action":"remove-parent","parent":"fix-and-commit"}
              {"action":"add-parent","parent":"main"}
            ME_lADOSmvcWM8AAAABJ6GDic8AAAAGnEdBOQ at 1784821941 by github:bob
              {"action":"archive","tip":null}
            CE_lADOSmvcWM8AAAABJ6GDic8AAAAGnEdBeQ at 1784821941 nth 1 by github:bob
              {"action":"archive","tip":"6dc8ebf9b0aff9b95b048d45174ee7407c22c8e8"}
        "#]],
    );
}

#[test]
fn retargeted_automatically() {
    check(
        include_str!("github_responses/retargeted_automatically.json"),
        &expect![[r#"
        change retargeted
        PR_retargeted at 1784817105 by github:carol
          {"action":"unarchive"}
          {"action":"add-owner","owner":"github:carol"}
          {"action":"set-forge-author","author":"github:carol"}
          {"action":"endorse","endorser":"github:carol"}
          {"action":"set-title","title":"Retargeted"}
          {"action":"add-parent","parent":"bottom"}
          {"action":"set-reviewing","reviewing":"owners"}
          {"action":"set-description","description":null}
        ABCSE_1 at 1784817126 by github:bob
          {"action":"remove-parent","parent":"bottom"}
          {"action":"add-parent","parent":"middle"}
        BRCE_1 at 1784817398 by github:carol
          {"action":"remove-parent","parent":"middle"}
          {"action":"add-parent","parent":"other"}
        ABCSE_2 at 1784821941 by github:bob
          {"action":"remove-parent","parent":"other"}
          {"action":"add-parent","parent":"main"}
    "#]],
    );
}

#[test]
fn drafted_dismissed_reopened() {
    check(
        include_str!("github_responses/drafted_dismissed_reopened.json"),
        &expect![[r#"
            change drafted
            PR_drafted at 1767225600 by github:ghost
              {"action":"unarchive"}
              {"action":"set-title","title":"Drafted"}
              {"action":"add-parent","parent":"main"}
              {"action":"set-reviewing","reviewing":"none"}
              {"action":"set-description","description":null}
            RFRE_1 at 1767312000 by github:alice
              {"action":"set-reviewing","reviewing":"owners"}
            RRE_1 at 1767312001 by github:alice
              {"action":"add-owner","owner":"github:bob"}
            RDE_1 at 1767484800 by github:alice
              {"action":"unendorse","endorser":"github:bob"}
            RRRE_1 at 1767484801 by github:alice
              {"action":"remove-owner","owner":"github:bob"}
            CTDE_1 at 1767571200 by github:alice
              {"action":"set-reviewing","reviewing":"none"}
            CE_1 at 1767657600 by github:alice
              {"action":"archive","tip":null}
            RE_1 at 1767744000 by github:ghost
              {"action":"unarchive"}
        "#]],
    );
}

#[test]
fn repository_is_read_from_github_urls_only() {
    let urls = [
        "git@github.com:owner/name",
        "git@github.com:owner/name.git",
        "ssh://git@github.com/owner/name.git",
        "https://github.com/owner/name/",
        "https://gitlab.com/owner/name",
        "https://github.com/owner",
        "https://github.com/owner/name/tree",
        "/srv/git/name.git",
    ];
    let repositories: Vec<_> = urls.map(|url| format!("{url} {:?}\n", GitHub::repository(url))).into_iter().collect();
    expect![[r#"
        git@github.com:owner/name Some(("owner", "name"))
        git@github.com:owner/name.git Some(("owner", "name"))
        ssh://git@github.com/owner/name.git Some(("owner", "name"))
        https://github.com/owner/name/ Some(("owner", "name"))
        https://gitlab.com/owner/name None
        https://github.com/owner None
        https://github.com/owner/name/tree None
        /srv/git/name.git None
    "#]]
    .assert_eq(&repositories.concat());
}

#[test]
fn refused_query_reports_githubs_errors() {
    let response: Response = serde_json::from_str(
        r#"{"data": {"repository": null}, "errors": [{"message": "Could not resolve to a Repository"}]}"#,
    )
    .unwrap();
    expect!["GitHub refused the query: Could not resolve to a Repository"]
        .assert_eq(&format!("{:?}", response.pull_request().unwrap_err()));
}

#[test]
fn events_of_one_second_keep_their_order() {
    let response = include_str!("github_responses/described_and_edited.json")
        .replace(r#""2026-12-10T22:24:06Z""#, r#""2026-12-10T22:23:52Z""#);
    let response: Response = serde_json::from_str(&response).unwrap();
    let events = response.pull_request().unwrap().events(None, &BTreeSet::new()).unwrap();
    let places: Vec<_> = events.iter().map(|event| (event.time, event.place.nth)).collect();
    expect!["[(1796941432, 0), (1796941432, 1)]"].assert_eq(&format!("{places:?}"));
}

#[test]
fn described_and_edited() {
    check(
        include_str!("github_responses/described_and_edited.json"),
        &expect![[r#"
            change described
            PR_kwDOWMSYA88AAAABV5Njqw at 1796941432 by github:alice
              {"action":"unarchive"}
              {"action":"add-owner","owner":"github:alice"}
              {"action":"set-forge-author","author":"github:alice"}
              {"action":"endorse","endorser":"github:alice"}
              {"action":"set-title","title":"described"}
              {"action":"add-parent","parent":"main"}
              {"action":"set-reviewing","reviewing":"owners"}
            PR_kwDOWMSYA88AAAABV5Njqw/body/2026-12-10T22:24:06Z at 1796941446 by github:alice
              {"action":"set-description","description":"Edited last.\n"}
        "#]],
    );
}

#[test]
fn merged() {
    check(
        include_str!("github_responses/merged.json"),
        &expect![[r#"
            change land-merge
            PR_kwDOWMSYA88AAAABV7Kw-Q at 1796951534 by github:alice
              {"action":"unarchive"}
              {"action":"add-owner","owner":"github:alice"}
              {"action":"set-forge-author","author":"github:alice"}
              {"action":"endorse","endorser":"github:alice"}
              {"action":"set-title","title":"land-merge"}
              {"action":"add-parent","parent":"main"}
              {"action":"set-reviewing","reviewing":"owners"}
              {"action":"set-description","description":"Adds land-merge.txt.\n\nSecond paragraph."}
            ME_lADOWMSYA88AAAABnVD8188AAAAJEnCIdA at 1796951547 by github:alice
              {"action":"land","revision":"578710b716c3a9700a1c9e7f5c185699015ea811","bases":["ecff322c3282dac2510273c494688eb1aceda18a"],"commit":"5ae78b878b3994d76a4b723f5894aefbd9f7b833","into":"main"}
              {"action":"archive","tip":"578710b716c3a9700a1c9e7f5c185699015ea811"}
            CE_lADOWMSYA88AAAABnVD8188AAAAJEnCJGQ at 1796951547 nth 1 by github:alice
              {"action":"archive","tip":"578710b716c3a9700a1c9e7f5c185699015ea811"}
        "#]],
    );
}

#[test]
fn merged_pull_request_is_not_read_without_merge_base() {
    let response: Response = serde_json::from_str(include_str!("github_responses/merged.json")).unwrap();
    let refused = response.pull_request().unwrap().events(None, &BTreeSet::new()).unwrap_err();
    expect!["pull request PR_kwDOWMSYA88AAAABV7Kw-Q was merged, so takes a merge base to read"]
        .assert_eq(&format!("{refused:?}"));
}

#[test]
fn squashed() {
    check(
        include_str!("github_responses/squashed.json"),
        &expect![[r#"
            change land-squash
            squashed
            PR_kwDOWMSYA88AAAABV7KyZg at 1796951536 by github:alice
              {"action":"unarchive"}
              {"action":"add-owner","owner":"github:alice"}
              {"action":"set-forge-author","author":"github:alice"}
              {"action":"endorse","endorser":"github:alice"}
              {"action":"set-title","title":"land-squash"}
              {"action":"add-parent","parent":"main"}
              {"action":"set-reviewing","reviewing":"owners"}
              {"action":"set-description","description":"Adds land-squash.txt.\n\nSecond paragraph."}
            ME_lADOWMSYA88AAAABnVD-j88AAAAJEnDmMQ at 1796951566 by github:alice
              {"action":"land","revision":"3e638444ad8ee4f9ffcfd15ee7f82edcd9acecb2","bases":["5ae78b878b3994d76a4b723f5894aefbd9f7b833"],"commit":"8d68998d8b1a9942579f3ac3b9b14faf586494fd","into":"main"}
              {"action":"archive","tip":"3e638444ad8ee4f9ffcfd15ee7f82edcd9acecb2"}
            CE_lADOWMSYA88AAAABnVD-j88AAAAJEnDm4g at 1796951566 nth 1 by github:alice
              {"action":"archive","tip":"3e638444ad8ee4f9ffcfd15ee7f82edcd9acecb2"}
        "#]],
    );
}

/// Assembled from events GitHub gave of several pull requests, none of which a queue both
/// dropped and merged.
#[test]
fn queued() {
    check(
        include_str!("github_responses/queued.json"),
        &expect![[r#"
            change land-queued
            PR_kwDOAQnScc8AAAABolM3XQ at 1797309611 by github:alice
              {"action":"unarchive"}
              {"action":"add-owner","owner":"github:alice"}
              {"action":"set-forge-author","author":"github:alice"}
              {"action":"endorse","endorser":"github:alice"}
              {"action":"set-title","title":"land-queued"}
              {"action":"add-parent","parent":"main"}
              {"action":"set-reviewing","reviewing":"owners"}
              {"action":"set-description","description":null}
            ATMQE_lADOAQnScc8AAAABolM3Xc8AAAAJMtxp9Q at 1797376120 by github:alice
              {"action":"enqueue"}
            RFMQE_lADOAQnScc8AAAABolM3Xc8AAAAJMv1U0Q at 1797377717 by github:github-merge-queue
              {"action":"dequeue","reason":"failed_checks"}
            ATMQE_lADOAQnScc8AAAABolM3Xc8AAAAJG6n9eQ at 1797421489 by github:bob
              {"action":"enqueue"}
            ME_lADOAQnScc8AAAABolM3Xc8AAAAJG8E82g at 1797423291 by github:bob
              {"action":"land","revision":"c4b4e0dab70ad60ca4cf8096b1639f0688a839ae","bases":["6224e044bc15eab79d950917a727e1eaa5933386"],"commit":"e88a5e96b787cac3682aab2eebcaeecf5859d8e6","into":"main"}
              {"action":"archive","tip":"c4b4e0dab70ad60ca4cf8096b1639f0688a839ae"}
            CE_lADOAQnScc8AAAABolM3Xc8AAAAJG8E9OA at 1797423291 nth 1 by github:bob
              {"action":"archive","tip":"c4b4e0dab70ad60ca4cf8096b1639f0688a839ae"}
        "#]],
    );
}

#[test]
fn heads_of_open_pull_requests() {
    let response: Response<Open> = serde_json::from_str(include_str!("github_responses/heads.json")).unwrap();
    let (heads, page) = response.heads().unwrap();
    let heads = heads.iter().fold(String::new(), |heads, head| heads + &format!("{head:?}\n"));
    expect![[r#"
        Head { head_ref_name: "never-checked", is_cross_repository: false, is_draft: true, commit: RevisionId(Sha1(1111111111111111111111111111111111111111)), status: None }
        Head { head_ref_name: "checked-by-others", is_cross_repository: false, is_draft: false, commit: RevisionId(Sha1(2222222222222222222222222222222222222222)), status: None }
        Head { head_ref_name: "waiting", is_cross_repository: false, is_draft: false, commit: RevisionId(Sha1(3333333333333333333333333333333333333333)), status: Some(CommitStatus { state: Pending, description: "owners not yet endorsed: github:bob" }) }
        Head { head_ref_name: "from-a-fork", is_cross_repository: true, is_draft: false, commit: RevisionId(Sha1(4444444444444444444444444444444444444444)), status: None }
    "#]]
    .assert_eq(&heads);
    assert!(page.has_next_page);
}

#[test]
fn status_description_is_cut_to_what_github_takes() {
    let short = CommitStatus::new(StatusState::Pending, &"é".repeat(140));
    let long = CommitStatus::new(StatusState::Pending, &"é".repeat(141));
    expect![[r#"
        CommitStatus { state: Pending, description: "éééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééé" }
        CommitStatus { state: Pending, description: "ééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééé…" }
    "#]]
    .assert_eq(&format!("{short:?}\n{long:?}\n"));
}

#[test]
fn rate_limits_are_told_from_other_refusals() {
    let answers = [
        (403, r#"{"message":"API rate limit exceeded for installation ID 1."}"#),
        (403, r#"{"message":"You have exceeded a secondary rate limit. Please wait a few minutes."}"#),
        (429, ""),
        (403, r#"{"message":"Resource not accessible by integration"}"#),
        (201, r#"{"description":"over the rate limit"}"#),
    ];
    let told = answers.iter().fold(String::new(), |told, (status, body)| {
        told + &format!("{} {status} {body}\n", rate_limited(*status, body.as_bytes()))
    });
    expect![[r#"
        true 403 {"message":"API rate limit exceeded for installation ID 1."}
        true 403 {"message":"You have exceeded a secondary rate limit. Please wait a few minutes."}
        true 429 
        false 403 {"message":"Resource not accessible by integration"}
        false 201 {"description":"over the rate limit"}
    "#]]
    .assert_eq(&told);
}

#[test]
fn asked_by_app() {
    check(
        include_str!("github_responses/asked_by_app.json"),
        &expect![[r#"
    change asked-by-app
    PR_asked-by-app at 1791258786 by github:alice
      {"action":"unarchive"}
      {"action":"add-owner","owner":"github:alice"}
      {"action":"set-forge-author","author":"github:alice"}
      {"action":"endorse","endorser":"github:alice"}
      {"action":"set-title","title":"Asked by an app"}
      {"action":"add-parent","parent":"main"}
      {"action":"set-reviewing","reviewing":"owners"}
      {"action":"set-description","description":null}
    RRE_bob at 1791259200 by github:alice
      {"action":"add-owner","owner":"github:bob"}
    PRR_carol at 1791262800 by github:carol
      {"action":"mark-all","reviewer":"github:carol","revision":"1111111111111111111111111111111111111111"}
      {"action":"endorse","endorser":"github:carol"}
    PRR_bob at 1791266400 by github:bob
      {"action":"add-owner","owner":"github:bob"}
      {"action":"mark-all","reviewer":"github:bob","revision":"2222222222222222222222222222222222222222"}
      {"action":"endorse","endorser":"github:bob"}
    PRR_erin at 1791270000 by github:erin
      {"action":"add-owner","owner":"github:erin"}
      {"action":"endorse","endorser":"github:erin"}
    RRE_dave_again at 1791273600 by github:alice
      {"action":"add-owner","owner":"github:dave"}
    PRR_dave at 1791277200 by github:dave
      {"action":"add-owner","owner":"github:dave"}
      {"action":"unendorse","endorser":"github:dave"}
    CTDE_1 at 1791280800 by github:alice
      {"action":"unendorse","endorser":"github:alice"}
      {"action":"set-reviewing","reviewing":"none"}
"#]],
    );
}

#[test]
fn asked_as_code_owners() {
    check(
        include_str!("github_responses/asked_as_code_owners.json"),
        &expect![[r#"
    change asked-as-code-owners
    PR_asked-as-code-owners at 1791258786 by github:alice
      {"action":"unarchive"}
      {"action":"add-owner","owner":"github:alice"}
      {"action":"set-forge-author","author":"github:alice"}
      {"action":"endorse","endorser":"github:alice"}
      {"action":"set-title","title":"Asked as code owners"}
      {"action":"add-parent","parent":"main"}
      {"action":"set-reviewing","reviewing":"owners"}
      {"action":"set-description","description":null}
    RRE_bob at 1791258786 nth 1 by github:alice
    RRE_dave at 1791258786 nth 2 by github:alice
      {"action":"add-owner","owner":"github:dave"}
    RRE_carol at 1791259200 by github:alice
      {"action":"add-owner","owner":"github:carol"}
    PRR_dave at 1791262800 by github:dave
      {"action":"add-owner","owner":"github:dave"}
      {"action":"mark-all","reviewer":"github:dave","revision":"1111111111111111111111111111111111111111"}
      {"action":"endorse","endorser":"github:dave"}
    RRE_dave_again at 1791266400 by github:alice
"#]],
    );
}

#[test]
fn approval_of_lost_commit_only_endorses() {
    let response: Response = serde_json::from_str(include_str!("github_responses/asked_by_app.json")).unwrap();
    let pull_request = response.pull_request().unwrap();
    expect![[r#"
        {
            RevisionId(
                Sha1(1111111111111111111111111111111111111111),
            ),
            RevisionId(
                Sha1(2222222222222222222222222222222222222222),
            ),
        }
    "#]]
    .assert_debug_eq(&pull_request.recorded());
    let lost = BTreeSet::from(["2222222222222222222222222222222222222222".parse().unwrap()]);
    let events = pull_request.events(None, &lost).unwrap();
    let bob = events.iter().find(|event| event.id.to_string() == "PRR_bob").unwrap();
    expect![[r#"
        {"action":"add-owner","owner":"github:bob"}
        {"action":"endorse","endorser":"github:bob"}
    "#]]
    .assert_eq(&log::render(&bob.actions).unwrap());
}

#[test]
fn opened_by_app() {
    check(
        include_str!("github_responses/opened_by_app.json"),
        &expect![[r#"
    change opened-by-app
    PR_opened-by-app at 1791258786 by github:cabaret
      {"action":"unarchive"}
      {"action":"set-title","title":"Asked by an app"}
      {"action":"add-parent","parent":"main"}
      {"action":"set-reviewing","reviewing":"none"}
      {"action":"set-description","description":null}
    RFRE_1 at 1791259200 by github:alice
      {"action":"set-reviewing","reviewing":"owners"}
"#]],
    );
}
