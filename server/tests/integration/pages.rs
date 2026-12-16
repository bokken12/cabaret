//! The pages as the web UI serves them: each a core page, with tags as classes, targets as
//! links and folds as `<details>`.

use std::sync::Arc;

use cabaret_lib::{ChangedFile, DiffView, HomeSection, Route, Target};
use cabaret_server::{app::App, auth::Auth, sync::Schedule, view::View};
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
    App { cabaret: open_cabaret(fixture.path("main")), schedule: Arc::new(schedule), auth: Auth::Local }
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
fn stack() -> Fixture {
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
        <div class="line" data-cursor><span class="muted"> ╭──────────┬─────────┬──────────────╮</span></div>
        <div class="line"><span class="muted"> │</span><a class="muted" href="/"> review 0 </a><span class="muted">│</span><a class="heading" href="/home?section=owned"> owned 0 </a><span class="muted">│</span><a href="/home?section=workspaces"> workspaces 1 </a><span class="muted">│</span></div>
        <div class="line"><span class="muted">─┴──────────┘         └──────────────┴─</span></div>
        <div class="line"></div>
        <div class="line"><span class="muted">no open changes owned by alice@example.com</span></div>
        </main>
        </body>
        </html>
    "#]].assert_eq(get(&app(&fixture), "/home?section=owned").body());
}

#[test]
fn home_links_each_change() {
    expect![[r#"
        <div class="line" data-cursor><span class="muted"> ╭──────────┬─────────┬──────────────╮</span></div>
        <div class="line"><span class="muted"> │</span><a href="/"> review 1 </a><span class="muted">│</span><a class="heading" href="/home?section=owned"> owned 3 </a><span class="muted">│</span><a href="/home?section=workspaces"> workspaces 1 </a><span class="muted">│</span></div>
        <div class="line"><span class="muted">─┴──────────┘         └──────────────┴─</span></div>
        <div class="line"></div>
        <details open>
        <summary class="line"><a href="/change?id=bottom">○   <span class="change-id">bottom</span>    <span class="accent">review by alice@example.com, bob@example.com</span></a></summary>
        <div class="line"><a href="/change?id=behind">├─○   </a><a class="change-id" href="/change?id=behind">behind</a><a href="/change?id=behind">  </a><a class="accent" href="/change?id=behind">rebase onto</a><a href="/change?id=behind"> </a><a class="change-id" href="/change?id=bottom">bottom</a></div>
        <div class="line"><a href="/change?id=top">╰─○   <span class="change-id">top</span>     <span class="accent">add code</span></a></div>
        </details>
    "#]].assert_eq(&page(&app(&stack()), "/home?section=owned"));
}

#[test]
fn change_page() {
    expect![[r#"
        <div class="line" data-cursor><span class="heading">bottom</span></div>
        <div class="line"><span class="muted"> ╭──────────┬────────────┬──────────────┬───────────────╮</span></div>
        <div class="line"><span class="muted"> │</span><a class="heading" href="/change?id=bottom"> overview </a><span class="muted">│</span><a data-key="d" href="/files?change=bottom&amp;view=diff"> [d] diff 2 </a><span class="muted">│</span><a data-key="r" href="/files?change=bottom&amp;view=review"> [r] review 2 </a><span class="muted">│</span><a class="muted" data-key="w" href="/files?change=bottom&amp;view=workspace"> [w] workspace </a><span class="muted">│</span></div>
        <div class="line"><span class="muted">─┘          └────────────┴──────────────┴───────────────┴─</span></div>
        <div class="line"></div>
        <div class="line">Says &lt;more&gt;.</div>
        <div class="line"></div>
        <div class="line"><span class="label">Id:</span> <span class="change-id">bottom</span></div>
        <div class="line"><span class="label">Status:</span> open</div>
        <div class="line"><span class="label">Owners:</span> alice@example.com, bob@example.com</div>
        <div class="line"><span class="label">Endorsed by:</span> <span class="muted">(none)</span></div>
        <div class="line"><span class="label">Reviewing:</span> owners</div>
        <div class="line"><span class="label">Parents:</span> <a class="change-id" href="/change?id=main">main</a></div>
        <div class="line"><span class="label">Tip:</span> <span class="revision">5ba0304fbde0984969fdab5fabe37e4f365f1ff9</span></div>
        <div class="line"><span class="label">Bases:</span> <span class="revision">d66108685f609eb5a44d04bc0a84bf1c490ed197</span></div>
        <div class="line"><span class="label">Workspace:</span> <span class="muted">(none)</span></div>
        <div class="line"></div>
        <div class="line"></div>
        <div class="line"><span class="accent">Next step:</span> <span class="shortcut">[r]</span> <span class="accent">review by alice@example.com, bob@example.com</span></div>
    "#]].assert_eq(&page(&app(&stack()), "/change?id=bottom"));
}

#[test]
fn files_fold_under_their_folders() {
    expect![[r#"
        <div class="line"><span class="heading">bottom</span><span class="muted"> · unreviewed files</span></div>
        <div class="line"><span class="muted"> ╭──────────┬────────────┬──────────────┬───────────────╮</span></div>
        <div class="line"><span class="muted"> │</span><a href="/change?id=bottom"> overview </a><span class="muted">│</span><a data-key="d" href="/files?change=bottom&amp;view=diff"> [d] diff 2 </a><span class="muted">│</span><a class="heading" data-key="r" href="/files?change=bottom&amp;view=review"> [r] review 2 </a><span class="muted">│</span><a class="muted" data-key="w" href="/files?change=bottom&amp;view=workspace"> [w] workspace </a><span class="muted">│</span></div>
        <div class="line"><span class="muted">─┴──────────┴────────────┘              └───────────────┴─</span></div>
        <div class="line"></div>
        <div class="line" data-cursor><a href="/diff?change=bottom&amp;view=review&amp;path=greeting.txt">○ <span class="modified">greeting.txt</span><span class="added"> +1</span></a><form method="post" action="/act"><input type="hidden" name="action" value="mark"><input type="hidden" name="change" value="bottom"><input type="hidden" name="tip" value="5ba0304fbde0984969fdab5fabe37e4f365f1ff9"><input type="hidden" name="path" value="greeting.txt"><input type="hidden" name="back" value="/files?change=bottom&amp;view=review"><button data-key="!m">mark reviewed</button></form></div>
        <div class="line"><a href="/diff?change=bottom&amp;view=review&amp;path=src%2Fnew.txt">○ <span class="added">src/new.txt</span><span class="added"> +1</span></a><form method="post" action="/act"><input type="hidden" name="action" value="mark"><input type="hidden" name="change" value="bottom"><input type="hidden" name="tip" value="5ba0304fbde0984969fdab5fabe37e4f365f1ff9"><input type="hidden" name="path" value="src/new.txt"><input type="hidden" name="back" value="/files?change=bottom&amp;view=review"><button data-key="!m">mark reviewed</button></form></div>
    "#]].assert_eq(&page(&app(&stack()), "/files?change=bottom&view=review"));
}

#[test]
fn diff_folds_files_and_hunks() {
    expect![[r#"
        <div class="line"><span class="heading">bottom</span><span class="muted"> · changed lines</span></div>
        <div class="line"><span class="muted"> ╭──────────┬────────────┬──────────────┬───────────────╮</span></div>
        <div class="line"><span class="muted"> │</span><a href="/change?id=bottom"> overview </a><span class="muted">│</span><a class="heading" data-key="d" href="/files?change=bottom&amp;view=diff"> [d] diff 2 </a><span class="muted">│</span><a data-key="r" href="/files?change=bottom&amp;view=review"> [r] review 2 </a><span class="muted">│</span><a class="muted" data-key="w" href="/files?change=bottom&amp;view=workspace"> [w] workspace </a><span class="muted">│</span></div>
        <div class="line"><span class="muted">─┴──────────┘            └──────────────┴───────────────┴─</span></div>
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
<<<<<<< server-keys
        let Response { status, body, .. } = get(&app, url);
        let line = body.lines().find(|line| line.starts_with("<div class=\"line\"")).unwrap().to_owned();
        format!("{status} {line}")
||||||| base
        let Response { status, body, .. } = get(&app, url);
        let line = body.lines().find(|line| line.starts_with("<div class=\"line\">")).unwrap().to_owned();
        format!("{status} {line}")
=======
        let response = get(&app, url);
        let line = response.body().lines().find(|line| line.starts_with("<div class=\"line\">")).unwrap();
        format!("{} {line}", response.status().as_u16())
>>>>>>> server-auth
    };
    expect![[r#"404 <div class="line" data-cursor><span class="muted">no such page</span></div>"#]]
        .assert_eq(&shown("/nowhere"));
    expect![[r#"404 <div class="line" data-cursor><span class="muted">no such page</span></div>"#]]
        .assert_eq(&shown("/change?id=bottom&extra=1"));
    expect![[r#"404 <div class="line" data-cursor><span class="muted">no such page</span></div>"#]]
        .assert_eq(&shown("/files?change=bottom&view=sideways"));
<<<<<<< server-keys
    expect![[r#"500 <div class="line" data-cursor><span class="muted">The ref partially named &quot;refs/heads/missing&quot; could not be found</span></div>"#]].assert_eq(&shown("/change?id=missing"));
    let post = app.respond(&Request {
        method: Method::Post,
        path: "/",
        query: "",
        body: "",
        from: Provenance::Here,
        host: "localhost",
        cookies: "",
    });
    assert_eq!(post.status, 405);
||||||| base
    expect![[r#"500 <div class="line"><span class="muted">The ref partially named &quot;refs/heads/missing&quot; could not be found</span></div>"#]].assert_eq(&shown("/change?id=missing"));
    let post = app.respond(&Request {
        method: Method::Post,
        path: "/",
        query: "",
        body: "",
        from: Provenance::Here,
        host: "localhost",
        cookies: "",
    });
    assert_eq!(post.status, 405);
=======
    expect![[r#"500 <div class="line"><span class="muted">The ref partially named &quot;refs/heads/missing&quot; could not be found</span></div>"#]].assert_eq(&shown("/change?id=missing"));
    assert_eq!(app.respond(&request(Method::POST, "/").body(String::new()).unwrap()).status(), 405);
>>>>>>> server-auth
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
<<<<<<< server-keys
fn assets() {
    let app = app(&stack());
    let served = |url: &str| {
        let Response { status, content_type, .. } = get(&app, url);
        (status, content_type)
    };
    assert_eq!(served("/style.css"), (200, "text/css; charset=utf-8"));
    assert_eq!(served("/keys.js"), (200, "text/javascript; charset=utf-8"));
}

/// The keys act on what the server marks for them: where the cursor starts, the page stepping
/// out leads to, and the element each bound key presses.
#[test]
fn pages_mark_what_keys_act_on() {
    let fixture = stack();
    let app = app(&fixture);
    let marked = |url: &str| {
        let Response { status, body, .. } = get(&app, url);
        assert_eq!(status, 200, "{body}");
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
    expect![[r#"cursor: <div class="line" data-cursor"#]].assert_eq(&marked("/"));
    expect![[r#"
        href="/">
        cursor: <div class="line" data-cursor
        data-key="d" href="/files?change=bottom&amp;view=diff"
        data-key="r" href="/files?change=bottom&amp;view=review"
        data-key="w" href="/files?change=bottom&amp;view=workspace"
        data-key="!e"
        data-key="!v"
        data-key="!t" value="bottom" size="60"
        data-key="!d" rows="8" cols="80"
        data-key="!o" value="alice@example.com, bob@example.com" size="60""#]]
    .assert_eq(&marked("/change?id=bottom"));
    expect![[r#"
        href="/change?id=bottom">
        data-key="d" href="/files?change=bottom&amp;view=diff"
        data-key="r" href="/files?change=bottom&amp;view=review"
        data-key="w" href="/files?change=bottom&amp;view=workspace"
        cursor: <div class="line" data-cursor
        data-key="!m"
        data-key="!m""#]]
    .assert_eq(&marked("/files?change=bottom&view=review"));
    expect![[r#"
        href="/files?change=bottom&amp;view=review">
        data-key="d" href="/files?change=bottom&amp;view=diff"
        data-key="r" href="/files?change=bottom&amp;view=review"
        data-key="w" href="/files?change=bottom&amp;view=workspace"
        cursor: <summary class="line" data-cursor
        data-key="!m""#]]
    .assert_eq(&marked("/diff?change=bottom&view=review&path=greeting.txt"));
||||||| base
fn stylesheet() {
    let Response { status, content_type, .. } = get(&app(&stack()), "/style.css");
    assert_eq!((status, content_type), (200, "text/css; charset=utf-8"));
=======
fn stylesheet() {
    let response = get(&app(&stack()), "/style.css");
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()[CONTENT_TYPE], "text/css; charset=utf-8");
>>>>>>> server-auth
}

/// A change's id may hold anything a branch name does, so it travels in the query.
#[test]
fn every_view_parses_back_from_its_url() {
    let change = id("team/a&b=c+d");
    let path = |path: &str| path.parse().unwrap();
    let views = [
        View::Page(Route::Home { section: HomeSection::Review }),
        View::Page(Route::Home { section: HomeSection::Owned }),
        View::Page(Route::Home { section: HomeSection::Workspaces }),
        View::Page(Route::Show { change: change.clone() }),
        View::Page(Route::Files { view: DiffView::Workspace, change: change.clone() }),
        View::Diff { change: change.clone(), view: DiffView::Review, paths: vec![] },
        View::Diff { change: change.clone(), view: DiffView::Diff, paths: vec![path("a b/ü.rs"), path("c?.rs")] },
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
        /home?section=owned
        /home?section=workspaces
        /change?id=team%2Fa%26b%3Dc%2Bd
        /files?change=team%2Fa%26b%3Dc%2Bd&view=workspace
        /diff?change=team%2Fa%26b%3Dc%2Bd&view=review
        /diff?change=team%2Fa%26b%3Dc%2Bd&view=diff&path=a+b%2F%C3%BC.rs&path=c%3F.rs
    "#]]
    .assert_eq(&urls);
    let renamed = ChangedFile::Renamed { from: path("old.rs"), path: path("new.rs") };
    let target = Target::Diff { view: DiffView::Review, change, files: vec![renamed] };
    expect!["/diff?change=team%2Fa%26b%3Dc%2Bd&view=review&path=old.rs&path=new.rs"]
        .assert_eq(&View::of(&target).unwrap().href());
}
