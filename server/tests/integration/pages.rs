//! The pages as the web UI serves them: each a core page, with tags as classes, targets as
//! links and folds as `<details>`.

use std::{collections::BTreeSet, sync::Arc};

use cabaret_lib::{Audience, ChangedFile, DiffView, HomeSection, Route, Target, safeguard::SafeguardKind};
use cabaret_server::{
    app::App,
    auth::Auth,
    sync::Schedule,
    view::{Field, View},
};
use expect_test::expect;
use http::{
    Method, Request, Response,
    header::{CONTENT_TYPE, HOST},
};

use super::fixture::{Fixture, alice, bob, id, open_cabaret};

/// A server on `fixture`'s repository that has yet to sync, and never will.
pub fn app(fixture: &Fixture) -> App {
    let (schedule, woken) = Schedule::new();
    // Kept open, as the sync loop keeps it.
    std::mem::forget(woken);
    App {
        cabaret: open_cabaret(fixture.path("main")).rendering_for(Audience::Elsewhere),
        schedule: Arc::new(schedule),
        auth: Auth::Local,
    }
}

/// A request as a browser on the server's own device makes it.
pub fn request(method: Method, url: &str) -> http::request::Builder {
    Request::builder().method(method).uri(url).header(HOST, "localhost")
}

pub fn get(app: &App, url: &str) -> Response<String> {
    app.respond(&request(Method::GET, url).body(String::new()).unwrap())
}

/// The page element of the document at `url`, without the frame every page shares.
pub fn page(app: &App, url: &str) -> String {
    let response = get(app, url);
    let body = response.body();
    assert_eq!(response.status(), 200, "{body}");
    let (_, rest) = body.split_once("<main class=\"page\">\n").unwrap();
    rest.split_once("</main>").unwrap().0.to_owned()
}

/// `bottom`, owned by alice and up for review by bob too, edits a file and adds another under
/// `main`; on it `top` is empty, and `behind` has yet to take its latest commit.
pub fn stack() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[("greeting.txt", "hello\n")]);
    fixture.create("bottom", "main", &alice());
    fixture.cabaret.add_owner(&id("bottom"), &bob()).unwrap();
    fixture.cabaret.set_description(&id("bottom"), Some("Says <more>.".into())).unwrap();
    fixture.commit("bottom", &[("greeting.txt", "hello\nworld\n"), ("src/new.txt", "new\n")]);
    fixture.request_review("bottom");
    fixture.create("top", "bottom", &alice());
    fixture.create("behind", "bottom", &alice());
    fixture.cabaret.add_owner(&id("behind"), &bob()).unwrap();
    fixture.commit("behind", &[("behind.txt", "behind\n")]);
    fixture.mark_all("behind");
    fixture.endorse("behind");
    fixture.commit("bottom", &[("src/new.txt", "newer\n")]);
    fixture
}

#[test]
fn whole_document() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    expect![[r#"
        <!DOCTYPE html>
        <html lang="en">
        <head>
        <meta charset="utf-8">
        <meta name="viewport" content="width=device-width, initial-scale=1">
        <title>Home · Cabaret</title>
        <link rel="stylesheet" href="/style.css">
        <script src="/keys.js" defer></script>
        </head>
        <body>
        <header><a href="/">Cabaret</a> <span class="muted">alice@example.com</span></header>
        <main class="page">
        <nav class="tabs"><a class="muted" href="/">inbox 0</a><a class="showing" aria-current="page" href="/home?section=outbox">outbox 0</a></nav>
        <div class="line"></div>
        <div class="line"><span class="muted">no open changes owned by alice@example.com</span></div>
        </main>
        </body>
        </html>
    "#]].assert_eq(get(&app(&fixture), "/home?section=outbox").body());
}

#[test]
fn home_links_each_change() {
    expect![[r#"
        <nav class="tabs"><a href="/">inbox 3</a><a class="showing" aria-current="page" href="/home?section=outbox">outbox 3</a></nav>
        <div class="line"></div>
        <details open>
        <summary class="line"><a href="/change?id=bottom">○   <span class="change-id">bottom</span>    <span class="accent">review by alice@example.com, bob@example.com</span></a></summary>
        <div class="line"><a href="/change?id=behind">├─○   </a><a class="change-id" href="/change?id=behind">behind</a><a href="/change?id=behind">  </a><a class="accent" href="/change?id=behind">rebase onto</a><a href="/change?id=behind"> </a><a class="change-id" href="/change?id=bottom">bottom</a></div>
        <div class="line"><a href="/change?id=top">╰─○   <span class="change-id">top</span>     <span class="accent">add code</span></a></div>
        </details>
    "#]].assert_eq(&page(&app(&stack()), "/home?section=outbox"));
}

#[test]
fn change_page() {
    expect![[r#"
        <div class="line" data-cursor><span class="heading">bottom</span><a class="edit" data-key="!t" href="/edit?change=bottom&amp;field=title#editing" title="Edit" aria-label="Edit">✎</a></div>
        <nav class="tabs"><a class="showing" aria-current="page" href="/change?id=bottom">overview</a><a data-key="d" href="/files?change=bottom&amp;view=diff">[d] diff 2</a><a data-key="r" href="/files?change=bottom&amp;view=review">[r] review 2</a></nav>
        <div class="line"></div>
        <div class="line"><span class="label">Id:</span> <span class="change-id">bottom</span></div>
        <div class="line field"><span class="label">Status:</span> open <form method="post" action="/act"><input type="hidden" name="action" value="archive"><input type="hidden" name="change" value="bottom"><input type="hidden" name="back" value="/change?id=bottom"><button>Archive</button></form><form method="post" action="/act"><input type="hidden" name="action" value="set-permanent"><input type="hidden" name="change" value="bottom"><input type="hidden" name="permanent" value="true"><input type="hidden" name="back" value="/change?id=bottom"><button>Make permanent</button></form></div>
        <div class="line field"><span class="label">Owners:</span> <span class="chip">alice@example.com<form method="post" action="/act"><input type="hidden" name="action" value="remove-owner"><input type="hidden" name="change" value="bottom"><input type="hidden" name="owner" value="alice@example.com"><input type="hidden" name="back" value="/change?id=bottom"><button title="Remove alice@example.com" aria-label="Remove alice@example.com">×</button></form></span><span class="chip">bob@example.com<form method="post" action="/act"><input type="hidden" name="action" value="remove-owner"><input type="hidden" name="change" value="bottom"><input type="hidden" name="owner" value="bob@example.com"><input type="hidden" name="back" value="/change?id=bottom"><button title="Remove bob@example.com" aria-label="Remove bob@example.com">×</button></form></span><form method="post" action="/act"><input type="hidden" name="action" value="add-owner"><input type="hidden" name="change" value="bottom"><input name="owner" data-key="!o" placeholder="add an owner" size="24" required><input type="hidden" name="back" value="/change?id=bottom"><button>Add owner</button></form></div>
        <div class="line field"><span class="label">Endorsed by:</span> <form method="post" action="/act"><input type="hidden" name="action" value="endorse"><input type="hidden" name="change" value="bottom"><input type="hidden" name="back" value="/change?id=bottom"><button data-key="!e">Endorse</button></form></div>
        <div class="line field"><span class="label">Reviewing:</span> <span class="choice"><form method="post" action="/act"><input type="hidden" name="action" value="set-reviewing"><input type="hidden" name="change" value="bottom"><input type="hidden" name="reviewing" value="none"><input type="hidden" name="back" value="/change?id=bottom"><button>none</button></form><b aria-current="true">owners</b><form method="post" action="/act"><input type="hidden" name="action" value="set-reviewing"><input type="hidden" name="change" value="bottom"><input type="hidden" name="reviewing" value="all"><input type="hidden" name="back" value="/change?id=bottom"><button data-key="!v">all</button></form></span></div>
        <div class="line field"><span class="label">Parents:</span> <span class="chip"><a href="/change?id=main">main</a><form method="post" action="/act"><input type="hidden" name="action" value="remove-parent"><input type="hidden" name="change" value="bottom"><input type="hidden" name="parent" value="main"><input type="hidden" name="back" value="/change?id=bottom"><button title="Remove main" aria-label="Remove main">×</button></form></span><form method="post" action="/act"><input type="hidden" name="action" value="add-parent"><input type="hidden" name="change" value="bottom"><input name="parent" data-key="!p" placeholder="add a parent" size="24" required list="parent-suggestions"><datalist id="parent-suggestions"><option value="behind"><option value="top"></datalist><input type="hidden" name="back" value="/change?id=bottom"><button>Add parent</button></form></div>
        <div class="line"><span class="label">Tip:</span> <span class="revision">5ba0304fbde0984969fdab5fabe37e4f365f1ff9</span></div>
        <div class="line"><span class="label">Bases:</span> <span class="revision">d66108685f609eb5a44d04bc0a84bf1c490ed197</span></div>
        <div class="line"></div>
        <div class="line"></div>
        <div class="line"><span class="accent">Next step:</span> <span class="shortcut">[r]</span> <span class="accent">review by alice@example.com, bob@example.com</span></div>
        <div class="line"></div>
        <div class="line prose">Says &lt;more&gt;.<a class="edit" data-key="!d" href="/edit?change=bottom&amp;field=description#editing" title="Edit" aria-label="Edit">✎</a></div>
    "#]].assert_eq(&page(&app(&stack()), "/change?id=bottom"));
}

#[test]
fn files_fold_under_their_folders() {
    expect![[r#"
        <div class="line"><span class="heading">bottom</span><span class="muted"> · unreviewed files</span></div>
        <nav class="tabs"><a href="/change?id=bottom">overview</a><a data-key="d" href="/files?change=bottom&amp;view=diff">[d] diff 2</a><a class="showing" aria-current="page" data-key="r" href="/files?change=bottom&amp;view=review">[r] review 2</a></nav>
        <div class="line"></div>
        <div class="line" data-cursor><a href="/diff?change=bottom&amp;view=review&amp;path=greeting.txt">○ <span class="modified">greeting.txt</span><span class="added"> +1</span></a><form method="post" action="/act"><input type="hidden" name="action" value="mark"><input type="hidden" name="change" value="bottom"><input type="hidden" name="tip" value="5ba0304fbde0984969fdab5fabe37e4f365f1ff9"><input type="hidden" name="path" value="greeting.txt"><input type="hidden" name="back" value="/files?change=bottom&amp;view=review"><button data-key="!m">mark reviewed</button></form></div>
        <div class="line"><a href="/diff?change=bottom&amp;view=review&amp;path=src%2Fnew.txt">○ <span class="added">src/new.txt</span><span class="added"> +1</span></a><form method="post" action="/act"><input type="hidden" name="action" value="mark"><input type="hidden" name="change" value="bottom"><input type="hidden" name="tip" value="5ba0304fbde0984969fdab5fabe37e4f365f1ff9"><input type="hidden" name="path" value="src/new.txt"><input type="hidden" name="back" value="/files?change=bottom&amp;view=review"><button data-key="!m">mark reviewed</button></form></div>
    "#]].assert_eq(&page(&app(&stack()), "/files?change=bottom&view=review"));
}

#[test]
fn diff_folds_files_and_hunks() {
    expect![[r#"
        <div class="line"><span class="heading">bottom</span><span class="muted"> · changed lines</span></div>
        <nav class="tabs"><a href="/change?id=bottom">overview</a><a class="showing" aria-current="page" data-key="d" href="/files?change=bottom&amp;view=diff">[d] diff 2</a><a data-key="r" href="/files?change=bottom&amp;view=review">[r] review 2</a></nav>
        <div class="line"></div>
        <details open>
        <summary class="line" data-cursor><a href="/diff?change=bottom&amp;view=diff&amp;path=greeting.txt"><span class="modified">greeting.txt</span><span class="added"> +1</span></a></summary>
        <details open>
        <summary class="line"><span class="muted">@@ -1,1 +1,2 @@</span></summary>
        <div class="line"> hello</div>
        <div class="line"><span class="added">+world</span></div>
        </details>
        </details>
        <div class="line"></div>
        <details open>
        <summary class="line"><a href="/diff?change=bottom&amp;view=diff&amp;path=src%2Fnew.txt"><span class="added">src/new.txt</span><span class="added"> +1</span></a></summary>
        <details open>
        <summary class="line"><span class="muted">@@ -1,0 +1,1 @@</span></summary>
        <div class="line"><span class="added">+newer</span></div>
        </details>
        </details>
    "#]].assert_eq(&page(&app(&stack()), "/diff?change=bottom&view=diff"));
    let one = page(&app(&stack()), "/diff?change=bottom&view=diff&path=src%2Fnew.txt");
    assert!(one.contains("+new") && !one.contains("+world"), "{one}");
}

#[test]
fn unknown_pages_and_failures_say_so() {
    let fixture = stack();
    let app = app(&fixture);
    let shown = |url: &str| {
        let response = get(&app, url);
        let line = response.body().lines().find(|line| line.starts_with("<div class=\"line\"")).unwrap();
        format!("{} {line}", response.status().as_u16())
    };
    expect![[r#"404 <div class="line" data-cursor><span class="muted">no such page</span></div>"#]]
        .assert_eq(&shown("/nowhere"));
    expect![[r#"404 <div class="line" data-cursor><span class="muted">no such page</span></div>"#]]
        .assert_eq(&shown("/change?id=bottom&extra=1"));
    expect![[r#"404 <div class="line" data-cursor><span class="muted">no such page</span></div>"#]]
        .assert_eq(&shown("/files?change=bottom&view=sideways"));
    expect![[r#"500 <div class="line" data-cursor><span class="muted">The ref partially named &quot;refs/heads/missing&quot; could not be found</span></div>"#]].assert_eq(&shown("/change?id=missing"));
    assert_eq!(app.respond(&request(Method::POST, "/").body(String::new()).unwrap()).status(), 405);
    // What the server's device has checked out is nothing to those it answers.
    expect![[r#"500 <div class="line" data-cursor><span class="muted">home has no workspaces here</span></div>"#]]
        .assert_eq(&shown("/home?section=workspaces"));
    expect![[r#"500 <div class="line" data-cursor><span class="muted">workspaces are not shown here</span></div>"#]]
        .assert_eq(&shown("/files?change=bottom&view=workspace"));
}

#[test]
fn foot_warns_while_syncing_fails() {
    let fixture = stack();
    let app = app(&fixture);
    let foot = || get(&app, "/").body().lines().find(|line| line.starts_with("<footer")).map(str::to_owned);
    assert_eq!(foot(), None);
    app.schedule.sync(&fixture.cabaret);
    expect![[r#"
        Some(
            "<footer class=\"blocked\">sync failing: The remote named &quot;origin&quot; did not exist · not yet synced with origin</footer>",
        )
    "#]].assert_debug_eq(&foot());
}

#[test]
fn assets() {
    let app = app(&stack());
    let content_type = |url: &str| {
        let response = get(&app, url);
        assert_eq!(response.status(), 200);
        response.headers()[CONTENT_TYPE].clone()
    };
    assert_eq!(content_type("/style.css"), "text/css; charset=utf-8");
    assert_eq!(content_type("/keys.js"), "text/javascript; charset=utf-8");
}

/// The keys act on what the server marks for them: where the cursor starts, the page stepping
/// out leads to, and the element each bound key presses.
#[test]
fn pages_mark_what_keys_act_on() {
    let fixture = stack();
    let app = app(&fixture);
    let marked = |url: &str| {
        let response = get(&app, url);
        let body = response.body();
        assert_eq!(response.status(), 200, "{body}");
        let mut marks = Vec::new();
        for line in body.lines() {
            marks.extend(line.strip_prefix("<link rel=\"up\" ").map(str::to_owned));
            if line.contains("data-cursor") {
                marks.push(format!("cursor: {}", line.split_once('>').unwrap().0));
            }
            for (_, rest) in line.match_indices("data-key=\"").map(|(at, _)| line.split_at(at)) {
                marks.push(rest.split_once('>').unwrap().0.to_owned());
            }
        }
        marks.join("\n")
    };
    expect![""].assert_eq(&marked("/"));
    expect![[r#"
        href="/">
        cursor: <div class="line" data-cursor
        data-key="!t" href="/edit?change=bottom&amp;field=title#editing" title="Edit" aria-label="Edit"
        data-key="d" href="/files?change=bottom&amp;view=diff"
        data-key="r" href="/files?change=bottom&amp;view=review"
        data-key="!o" placeholder="add an owner" size="24" required
        data-key="!e"
        data-key="!v"
        data-key="!p" placeholder="add a parent" size="24" required list="parent-suggestions"
        data-key="!d" href="/edit?change=bottom&amp;field=description#editing" title="Edit" aria-label="Edit""#]]
    .assert_eq(&marked("/change?id=bottom"));
    expect![[r#"
        href="/change?id=bottom">
        data-key="d" href="/files?change=bottom&amp;view=diff"
        data-key="r" href="/files?change=bottom&amp;view=review"
        cursor: <div class="line" data-cursor
        data-key="!m"
        data-key="!m""#]]
    .assert_eq(&marked("/files?change=bottom&view=review"));
    expect![[r#"
        href="/files?change=bottom&amp;view=review">
        data-key="d" href="/files?change=bottom&amp;view=diff"
        data-key="r" href="/files?change=bottom&amp;view=review"
        cursor: <summary class="line" data-cursor
        data-key="!m""#]]
    .assert_eq(&marked("/diff?change=bottom&view=review&path=greeting.txt"));
}

/// A change's id may hold anything a branch name does, so it travels in the query.
#[test]
fn every_view_parses_back_from_its_url() {
    let change = id("team/a&b=c+d");
    let path = |path: &str| path.parse().unwrap();
    let land = Some("c".repeat(40).parse().unwrap());
    let views = [
        View::Page(Route::Home { section: HomeSection::Inbox }),
        View::Page(Route::Home { section: HomeSection::Outbox }),
        View::Page(Route::Home { section: HomeSection::Workspaces }),
        View::Page(Route::Show { change: change.clone(), land: None }),
        View::Page(Route::Files { view: DiffView::Workspace, change: change.clone(), land: None }),
        View::Edit { change: change.clone(), field: Field::Description },
        View::Diff { change: change.clone(), land: None, view: DiffView::Review, paths: vec![] },
        View::Diff {
            change: change.clone(),
            land: None,
            view: DiffView::Diff,
            paths: vec![path("a b/ü.rs"), path("c?.rs")],
        },
        View::Page(Route::Show { change: change.clone(), land }),
        View::Page(Route::Files { view: DiffView::Diff, change: change.clone(), land }),
        View::Diff { change: change.clone(), land, view: DiffView::Diff, paths: vec![path("a b/ü.rs")] },
    ];
    let mut urls = String::new();
    for view in views {
        let url = view.href();
        let (path, query) = url.split_once('?').unwrap_or((&url, ""));
        assert_eq!(View::parse(path, query), Some(view), "{url}");
        urls.push_str(&url);
        urls.push('\n');
    }
    expect![[r#"
        /
        /home?section=outbox
        /home?section=workspaces
        /change?id=team%2Fa%26b%3Dc%2Bd
        /files?change=team%2Fa%26b%3Dc%2Bd&view=workspace
        /edit?change=team%2Fa%26b%3Dc%2Bd&field=description
        /diff?change=team%2Fa%26b%3Dc%2Bd&view=review
        /diff?change=team%2Fa%26b%3Dc%2Bd&view=diff&path=a+b%2F%C3%BC.rs&path=c%3F.rs
        /change?id=team%2Fa%26b%3Dc%2Bd&land=cccccccccccccccccccccccccccccccccccccccc
        /files?change=team%2Fa%26b%3Dc%2Bd&land=cccccccccccccccccccccccccccccccccccccccc&view=diff
        /diff?change=team%2Fa%26b%3Dc%2Bd&land=cccccccccccccccccccccccccccccccccccccccc&view=diff&path=a+b%2F%C3%BC.rs
    "#]]
    .assert_eq(&urls);
    let renamed = ChangedFile::Renamed { from: path("old.rs"), path: path("new.rs") };
    let target = Target::Diff { view: DiffView::Review, change, land: None, files: vec![renamed] };
    expect!["/diff?change=team%2Fa%26b%3Dc%2Bd&view=review&path=old.rs&path=new.rs"]
        .assert_eq(&View::of(&target).unwrap().href());
}

/// A change lists what landed in it, each leading to itself as it landed: read there, with
/// nothing to change, whatever the change has become since.
#[test]
fn landed_change_is_read_as_it_landed() {
    let fixture = stack();
    let allow = BTreeSet::from([SafeguardKind::ParentUnreviewed, SafeguardKind::Unreviewed, SafeguardKind::Unendorsed]);
    fixture.cabaret.land(&id("behind"), &allow).unwrap();
    let commit = fixture.tip("bottom");
    fixture.cabaret.unarchive(&id("behind"), &BTreeSet::new()).unwrap();
    fixture.cabaret.set_title(&id("behind"), Some("Since renamed".into())).unwrap();
    let app = app(&fixture);
    // The land's commit is made when the test runs.
    let page =
        |url: &str| page(&app, &url.replace("COMMIT", &commit.to_string())).replace(&commit.to_string(), "COMMIT");

    let listed = page("/change?id=bottom");
    expect![[r#"
        <div class="line"><span class="label">Landed:</span></div>
        <div class="line"><a href="/change?id=behind&amp;land=COMMIT"><span class="change-id">behind</span></a></div>
    "#]]
    .assert_eq(&listed[listed.find("<div class=\"line\"><span class=\"label\">Landed:").unwrap()..]);
    expect![[r#"
        <div class="line" data-cursor><span class="heading">behind</span><span class="muted"> · as landed</span></div>
        <nav class="tabs"><a class="showing" aria-current="page" href="/change?id=behind&amp;land=COMMIT">overview</a><a data-key="d" href="/files?change=behind&amp;land=COMMIT&amp;view=diff">[d] diff 1</a><a class="muted" data-key="r" href="/files?change=behind&amp;land=COMMIT&amp;view=review">[r] review 0</a></nav>
        <div class="line"></div>
        <div class="line"><span class="label">Id:</span> <a class="change-id" href="/change?id=behind">behind</a></div>
        <div class="line"><span class="label">Landed in:</span> <a class="change-id" href="/change?id=bottom">bottom</a></div>
        <div class="line"><span class="label">Landed at:</span> <span class="revision">COMMIT</span></div>
        <div class="line"><span class="label">Owners:</span> alice@example.com, bob@example.com</div>
        <div class="line"><span class="label">Endorsed by:</span> alice@example.com</div>
        <div class="line"><span class="label">Tip:</span> <span class="revision">a4337aac924efcf1282d4cd29906cf31f029d746</span></div>
        <div class="line"><span class="label">Bases:</span> <span class="revision">6c7c3bfcbf6562b70911cba025cac8f993a37616</span></div>
        <div class="line"></div>
        <div class="line"><span class="muted">(no description)</span></div>
    "#]].assert_eq(&page("/change?id=behind&land=COMMIT"));
    expect![[r#"
        <div class="line"><span class="heading">behind</span><span class="muted"> · changed files · as landed</span></div>
        <nav class="tabs"><a href="/change?id=behind&amp;land=COMMIT">overview</a><a class="showing" aria-current="page" data-key="d" href="/files?change=behind&amp;land=COMMIT&amp;view=diff">[d] diff 1</a><a class="muted" data-key="r" href="/files?change=behind&amp;land=COMMIT&amp;view=review">[r] review 0</a></nav>
        <div class="line"></div>
        <div class="line" data-cursor><a href="/diff?change=behind&amp;land=COMMIT&amp;view=diff&amp;path=behind.txt">○ <span class="added">behind.txt</span><span class="added"> +1</span></a></div>
    "#]].assert_eq(&page("/files?change=behind&land=COMMIT&view=diff"));
    expect![[r#"
        <div class="line" data-cursor><span class="heading">behind</span><span class="muted"> · unreviewed files · as landed</span></div>
        <nav class="tabs"><a href="/change?id=behind&amp;land=COMMIT">overview</a><a data-key="d" href="/files?change=behind&amp;land=COMMIT&amp;view=diff">[d] diff 1</a><a class="showing" aria-current="page" data-key="r" href="/files?change=behind&amp;land=COMMIT&amp;view=review">[r] review 0</a></nav>
        <div class="line"></div>
        <div class="line"><span class="muted">no unreviewed files</span></div>
    "#]].assert_eq(&page("/files?change=behind&land=COMMIT&view=review"));
    expect![[r#"
        <div class="line"><span class="heading">behind</span><span class="muted"> · changed lines · as landed</span></div>
        <nav class="tabs"><a href="/change?id=behind&amp;land=COMMIT">overview</a><a class="showing" aria-current="page" data-key="d" href="/files?change=behind&amp;land=COMMIT&amp;view=diff">[d] diff 1</a><a class="muted" data-key="r" href="/files?change=behind&amp;land=COMMIT&amp;view=review">[r] review 0</a></nav>
        <div class="line"></div>
        <details open>
        <summary class="line" data-cursor><a href="/diff?change=behind&amp;land=COMMIT&amp;view=diff&amp;path=behind.txt"><span class="added">behind.txt</span><span class="added"> +1</span></a></summary>
        <details open>
        <summary class="line"><span class="muted">@@ -1,0 +1,1 @@</span></summary>
        <div class="line"><span class="added">+behind</span></div>
        </details>
        </details>
    "#]].assert_eq(&page("/diff?change=behind&land=COMMIT&view=diff"));
}
