//! Acting as someone other than git's committer, as a host serving many people from one clone does.

use std::collections::BTreeSet;

use cabaret_lib::{Actor, Cabaret, DiffView, HomeSection, Identity, Pathspec, Route};
use expect_test::expect;
use nonempty_collections::nebts;

use super::fixture::{Fixture, alice, carol, id, shown};

fn dana() -> Identity { Identity("github:dana".into()) }

/// The fixture's repository, which acts as alice, acting as `identity` instead.
fn acting_as(fixture: &Fixture, identity: Identity) -> Cabaret {
    fixture.cabaret.acting_as(Actor::Authenticated(identity))
}

/// `feature`, owned by alice and dana, adds a file on `main`.
fn feature() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("feature", "main", &alice());
    fixture.cabaret.add_owner(&id("feature"), &dana()).unwrap();
    fixture.commit("feature", &[("feature.txt", "feature\n")]);
    fixture
}

#[test]
fn writes_are_attributed_to_and_authored_by_the_actor() {
    let fixture = feature();
    let cabaret = acting_as(&fixture, dana());
    cabaret.mark(&id("feature"), &[Pathspec::literal(&"feature.txt".parse().unwrap())], None).unwrap();
    cabaret.endorse(&id("feature"), &BTreeSet::new()).unwrap();
    expect![[r#"
        message "{\"action\":\"endorse\",\"endorser\":\"github:dana\"}\n{\"action\":\"set-reviewing\",\"reviewing\":\"owners\"}\n"
        actions.jsonl "{\"action\":\"endorse\",\"endorser\":\"github:dana\"}\n{\"action\":\"set-reviewing\",\"reviewing\":\"owners\"}\n"
        description.md ""
        format "v3"
    "#]]
    .assert_eq(&fixture.metadata("feature"));
    expect!["github:dana <github:dana>"].assert_eq(&fixture.author(fixture.log_head("feature")));
    let snapshot = fixture.snapshot("feature");
    assert_eq!(snapshot.review.keys().collect::<Vec<_>>(), [&dana()]);

    // The repository still acts as alice wherever it is not told otherwise.
    fixture.mark_all("feature");
    expect!["Alice Test <alice@example.com>"].assert_eq(&fixture.author(fixture.log_head("feature")));
}

#[test]
fn each_actor_sees_their_own_pages() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("shared", "main", &alice());
    fixture.cabaret.add_owner(&id("shared"), &carol()).unwrap();
    fixture.commit("shared", &[("shared.txt", "shared\n")]);
    fixture.request_review("shared");
    fixture.mark_all("shared");
    fixture.create("alices", "main", &alice());
    fixture.create("carols", "main", &carol());
    let as_carol = acting_as(&fixture, carol());

    let owned =
        |cabaret: &Cabaret| cabaret.page_text(&Route::Home { section: HomeSection::Outbox }).unwrap().to_string();
    expect![[r#"
         ╭─────────┬──────────┬──────────────╮
         │ inbox 2 │ outbox 2 │ workspaces 1 │
        ─┴─────────┘          └──────────────┴─

        ◌   main
        ├─○   alices  add code
        ╰─○   shared  endorsement by alice@example.com, carol@example.com
    "#]]
    .assert_eq(&owned(&fixture.cabaret));
    expect![[r#"
         ╭─────────┬──────────┬──────────────╮
         │ inbox 2 │ outbox 2 │ workspaces 1 │
        ─┴─────────┘          └──────────────┴─

        ◌   main
        ├─○   carols  add code
        ╰─○   shared  review by carol@example.com
    "#]]
    .assert_eq(&owned(&as_carol));

    let next_step = |cabaret: &Cabaret| {
        let page = cabaret.page_text(&Route::Show { change: id("shared"), land: None }).unwrap().to_string();
        page.lines().find(|line| line.starts_with("Next step: ")).unwrap().to_owned()
    };
    expect!["Next step: [!e] endorsement by alice@example.com, carol@example.com"]
        .assert_eq(&next_step(&fixture.cabaret));
    expect!["Next step: [r] review by carol@example.com"].assert_eq(&next_step(&as_carol));

    let left = |cabaret: &Cabaret| cabaret.view_files(&id("shared"), DiffView::Review, &[]).unwrap().len();
    assert_eq!((left(&fixture.cabaret), left(&as_carol)), (0, 1));
}

#[test]
fn a_viewer_sees_the_pages_of_whom_they_view_as_and_writes_nothing() {
    let fixture = feature();
    fixture.checkout("feature");
    fixture.write("feature.txt", "edited\n");
    let dana = fixture.cabaret.acting_as(Actor::Authenticated(dana()));
    let viewer = fixture.cabaret.acting_as(Actor::Viewer(self::dana()));
    let feature = id("feature");
    let page = |cabaret: &Cabaret, route: &Route| cabaret.page_text(route).unwrap().to_string();
    for route in [
        Route::Home { section: HomeSection::Inbox },
        Route::Show { change: feature.clone(), land: None },
        Route::Files { view: DiffView::Review, change: feature.clone(), land: None },
        Route::Files { view: DiffView::Workspace, change: feature.clone(), land: None },
    ] {
        assert_eq!(page(&viewer, &route), page(&dana, &route));
    }

    let before = fixture.refs();
    let none = BTreeSet::new();
    let attempts = [
        ("mark", shown(viewer.mark(&feature, &[], None).map(drop))),
        ("endorse", shown(viewer.endorse(&feature, &none))),
        ("commit", shown(viewer.commit(&feature, &[], &none).map(drop))),
        ("discard", shown(viewer.discard(&feature, &[]))),
        ("create", shown(viewer.create(&id("created"), "", &nebts![id("main")], &alice(), &none))),
        ("sync", shown(viewer.sync().map(drop))),
    ];
    let attempts: String = attempts.iter().map(|(name, outcome)| format!("{name}: {outcome}\n")).collect();
    expect![[r#"
        mark: error: nothing can be changed while viewing as github:dana
        endorse: error: nothing can be changed while viewing as github:dana
        commit: error: nothing can be changed while viewing as github:dana
        discard: error: nothing can be changed while viewing as github:dana
        create: error: nothing can be changed while viewing as github:dana
        sync: error: nothing can be changed while viewing as github:dana
    "#]]
    .assert_eq(&attempts);
    assert_eq!(fixture.refs(), before);
}
