//! The pages as the web UI serves them: each a core page, with tags as classes, targets as
//! links and folds as `<details>`.

use std::{collections::BTreeSet, fmt::Write, fs, sync::Arc};

use cabaret_html::view::{Ask, Field, Toward, View};
use cabaret_lib::{Audience, ChangedFile, DiffView, HomeSection, Route, safeguard::SafeguardKind};
use cabaret_server::{app::App, auth::Auth, sync::Schedule};
use expect_test::expect;
use http::{
    Method, Request, Response,
    header::{CONTENT_TYPE, HOST, LOCATION},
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
        exports: Arc::default(),
        auth: Auth::Local,
        ui: None,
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
    let (_, rest) = body.split_once("<main class=\"page hints\">\n").unwrap();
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
        <header class="frame"><a href="/">Cabaret</a><a class="button" data-key="@" data-over href="/view-as?back=%2Fhome%3Fsection%3Doutbox" title="View as someone other than alice@example.com" aria-label="View as someone other than alice@example.com">alice@example.com</a></header>
        <main class="page hints">
        <header class="heading">
        <h1>Home</h1>
        <div class="actions"><a class="button" data-key="!n" data-over href="/create">Create change</a></div>
        </header>
        <nav class="tabs"><a href="/">Inbox <span class="count none">0</span></a><a href="/home?section=outbox" aria-current="page">Outbox <span class="count none">0</span></a></nav>
        <p class="empty">alice@example.com is waiting on nothing</p>
        <menu hidden><a class="button" data-key="!n" data-over href="/create">Create change</a><button data-on-change data-key="^">Go to a parent</button><button data-on-change data-key="$">Go to a child</button><button data-on-change data-key="d">Diff</button><button data-on-change data-key="r">Review</button><button data-on-change data-key="!t">Edit title</button><button data-on-change data-key="!d">Edit description</button><button data-on-change data-key="!c">Create child</button><button data-on-change data-key="!pc">Create parent</button><button data-on-change data-key="!oa">Add owner</button><button data-on-change data-key="!or">Remove owner</button><button data-on-change data-key="!pa">Add parent</button><button data-on-change data-key="!pr">Remove parent</button><button data-on-change data-key="!pf">Fix parents</button><button data-on-change data-each="land" data-key="!l">Land</button><button data-on-change data-each="rebase" data-key="!r">Rebase</button><button data-on-change data-each="toggle-archived" data-key="!a">Archive or unarchive</button><button data-on-change data-each="toggle-endorsed" data-key="!e">Endorse or withdraw</button><button data-on-change data-each="widen-reviewing" data-key="!v">Widen reviewing</button></menu>
        </main>
        </body>
        </html>
    "#]].assert_eq(get(&app(&fixture), "/home?section=outbox").body());
}

#[test]
fn home_links_each_change() {
    expect![[r#"
        <header class="heading">
        <h1>Home</h1>
        <div class="actions"><a class="button" data-key="!n" data-over href="/create">Create change</a></div>
        </header>
        <nav class="tabs"><a href="/">Inbox <span class="count">3</span></a><a href="/home?section=outbox" aria-current="page">Outbox <span class="count">3</span></a></nav>
        <ul class="stacks">
        <li><details open><summary class="row context" data-row><a class="title" href="/change?id=main">main</a></summary>
        <ul class="stack">
        <li><details open><summary class="row" data-row><a class="title" href="/change?id=bottom">bottom</a><span class="detail"><span class="step">review by alice@example.com, bob@example.com</span></span></summary>
        <ul class="stack">
        <li><div class="row" data-row><a class="title" href="/change?id=behind">behind</a><span class="detail"><span class="step">rebase onto <a href="/change?id=bottom">bottom</a></span></span></div></li>
        <li><div class="row" data-row><a class="title" href="/change?id=top">top</a><span class="detail"><span class="step">add code</span></span></div></li>
        </ul>
        </details></li>
        </ul>
        </details></li>
        </ul>
        <menu hidden><button data-selection="extend" data-key="V">Select from the cursor on</button></menu>
        <div class="selection actions" hidden><b></b><button data-on-change data-each="rebase" data-key="!r">Rebase</button><button data-on-change data-each="land" data-key="!l">Land</button><button data-on-change data-each="toggle-archived" data-key="!a">Archive or unarchive</button><button data-selection="clear">Clear</button></div>
        <menu hidden><a class="button" data-key="!n" data-over href="/create">Create change</a><button data-on-change data-key="^">Go to a parent</button><button data-on-change data-key="$">Go to a child</button><button data-on-change data-key="d">Diff</button><button data-on-change data-key="r">Review</button><button data-on-change data-key="!t">Edit title</button><button data-on-change data-key="!d">Edit description</button><button data-on-change data-key="!c">Create child</button><button data-on-change data-key="!pc">Create parent</button><button data-on-change data-key="!oa">Add owner</button><button data-on-change data-key="!or">Remove owner</button><button data-on-change data-key="!pa">Add parent</button><button data-on-change data-key="!pr">Remove parent</button><button data-on-change data-key="!pf">Fix parents</button><button data-on-change data-each="land" data-key="!l">Land</button><button data-on-change data-each="rebase" data-key="!r">Rebase</button><button data-on-change data-each="toggle-archived" data-key="!a">Archive or unarchive</button><button data-on-change data-each="toggle-endorsed" data-key="!e">Endorse or withdraw</button><button data-on-change data-each="widen-reviewing" data-key="!v">Widen reviewing</button></menu>
    "#]].assert_eq(&page(&app(&stack()), "/home?section=outbox"));
}

#[test]
fn change_page() {
    expect![[r#"
        <a class="up" rel="up" href="/">‹ Home</a>
        <header class="heading">
        <div>
        <h1 data-row data-cursor>bottom<a class="edit" data-key="!t" href="/edit?change=bottom&amp;field=title" title="Edit title" aria-label="Edit title">✎</a></h1>
        </div>
        <div class="actions"><div class="split"><a class="button" data-key="!c" data-over href="/create-child?of=bottom">Create child</a><button popovertarget="others" title="Other ways to create" aria-label="Other ways to create">▾</button><div id="others" popover><a class="button" data-key="!pc" data-over href="/create-parent?of=bottom">Create parent</a></div></div></div>
        </header>
        <nav class="tabs"><a href="/change?id=bottom" aria-current="page">Overview</a><a data-key="d" href="/files?change=bottom&amp;view=diff">Diff <span class="count">2</span></a><a data-key="r" href="/files?change=bottom&amp;view=review">Review <span class="count">2</span></a></nav>
        <section class="next" data-row>
        <p><span class="label">Next step</span><span class="step">review by alice@example.com, bob@example.com</span></p>
        <div class="actions"><span class="primary"><a class="button" href="/files?change=bottom&amp;view=review">Review</a></span><form method="post" action="/act"><input type="hidden" name="action" value="endorse"><input type="hidden" name="change" value="bottom"><input type="hidden" name="back" value="/change?id=bottom"><button data-key="!e">Endorse</button></form></div>
        </section>
        <div class="columns">
        <article class="description" data-row>
        <h2>Description<a class="edit" data-key="!d" href="/edit?change=bottom&amp;field=description" title="Edit description" aria-label="Edit description">✎</a></h2>
        <div class="prose">Says &lt;more&gt;.</div>
        </article>
        <dl class="facts">
        <div class="fact" data-row><dt>Status</dt><dd><span class="badge">open</span><form method="post" action="/act"><input type="hidden" name="action" value="archive"><input type="hidden" name="change" value="bottom"><input type="hidden" name="back" value="/change?id=bottom"><button data-key="!a">Archive</button></form><form method="post" action="/act"><input type="hidden" name="action" value="set-permanent"><input type="hidden" name="change" value="bottom"><input type="hidden" name="permanent" value="true"><input type="hidden" name="back" value="/change?id=bottom"><button>Make permanent</button></form></dd></div>
        <div class="fact" data-row><dt>Reviewing</dt><dd><span class="choice"><form method="post" action="/act"><input type="hidden" name="action" value="set-reviewing"><input type="hidden" name="change" value="bottom"><input type="hidden" name="reviewing" value="none"><input type="hidden" name="back" value="/change?id=bottom"><button>none</button></form><b aria-current="true">owners</b><form method="post" action="/act"><input type="hidden" name="action" value="set-reviewing"><input type="hidden" name="change" value="bottom"><input type="hidden" name="reviewing" value="all"><input type="hidden" name="back" value="/change?id=bottom"><button data-key="!v">all</button></form></span></dd></div>
        <div class="fact" data-row><dt>Owners</dt><dd><span class="chip">alice@example.com<form method="post" action="/act"><input type="hidden" name="action" value="remove-owner"><input type="hidden" name="change" value="bottom"><input type="hidden" name="owner" value="alice@example.com"><input type="hidden" name="back" value="/change?id=bottom"><button title="Remove alice@example.com" aria-label="Remove alice@example.com">×</button></form></span><span class="chip">bob@example.com<form method="post" action="/act"><input type="hidden" name="action" value="remove-owner"><input type="hidden" name="change" value="bottom"><input type="hidden" name="owner" value="bob@example.com"><input type="hidden" name="back" value="/change?id=bottom"><button title="Remove bob@example.com" aria-label="Remove bob@example.com">×</button></form></span><details class="ask"><summary title="Add owner" aria-label="Add owner">+</summary><form method="post" action="/act"><input type="hidden" name="action" value="add-owner"><input type="hidden" name="change" value="bottom"><input name="owner" data-key="!oa" placeholder="email or github:login" size="24" required><input type="hidden" name="back" value="/change?id=bottom"><button>Add owner</button></form></details></dd></div>
        <div class="fact" data-row><dt>Endorsed by</dt><dd><span class="empty">none</span></dd></div>
        <div class="fact" data-row><dt>Parents</dt><dd><span class="chip"><a href="/change?id=main">main</a><form method="post" action="/act"><input type="hidden" name="action" value="remove-parent"><input type="hidden" name="change" value="bottom"><input type="hidden" name="parent" value="main"><input type="hidden" name="back" value="/change?id=bottom"><button title="Remove main" aria-label="Remove main">×</button></form></span><a class="add" data-key="!pa" href="/edit?change=bottom&amp;field=parent" title="Add parent" aria-label="Add parent">+</a></dd></div>
        <div class="fact" data-row><dt>Tip</dt><dd><code title="5ba0304fbde0984969fdab5fabe37e4f365f1ff9">5ba0304fbde0</code></dd></div>
        <div class="fact" data-row><dt>Bases</dt><dd><code title="d66108685f609eb5a44d04bc0a84bf1c490ed197">d66108685f60</code></dd></div>
        </dl>
        </div>
        <menu hidden><a class="button" data-key="!n" data-over href="/create">Create change</a><a class="button" data-key="^" data-over href="/step?of=bottom&amp;to=parents">Go to a parent</a><a class="button" data-key="$" data-over href="/step?of=bottom&amp;to=children">Go to a child</a><a class="button" data-key="!or" data-over href="/remove-owner?of=bottom">Remove owner</a><a class="button" data-key="!pr" data-over href="/remove-parent?of=bottom">Remove parent</a></menu>
    "#]].assert_eq(&page(&app(&stack()), "/change?id=bottom"));
}

#[test]
fn crs_lead_to_the_diff_adding_them() {
    let fixture = stack();
    fixture.create("asking", "main", &alice());
    fixture.commit(
        "asking",
        &[("a.rs", "f();\n// CR: <why>?\n// CR(alice@example.com for bob@example.com): look\n// CR-soon: tidy\n")],
    );
    let app = app(&fixture);
    let show = page(&app, "/change?id=asking");
    let start = show.find("<h2>CRs</h2>").unwrap();
    assert!(show.find("<h2>Description").unwrap() < start);
    expect![[r#"
        <h2>CRs</h2>
        <ul class="stacks">
        <li><div class="row" data-row><a class="title" href="/line?change=asking&amp;path=a.rs&amp;line=2">// CR: &lt;why&gt;?</a><span class="detail"><span class="badge">asks you</span><span class="path">a.rs:2</span></span></div></li>
        <li><div class="row" data-row><a class="title" href="/line?change=asking&amp;path=a.rs&amp;line=3">// CR(alice@example.com for bob@example.com): look</a><span class="detail"><span class="path">a.rs:3</span></span></div></li>
        <li><div class="row" data-row><a class="title" href="/line?change=asking&amp;path=a.rs&amp;line=4">// CR-soon: tidy</a><span class="detail"><span class="badge">soon</span><span class="path">a.rs:4</span></span></div></li>
        </ul>
    "#]].assert_eq(&show[start..start + show[start..].find("</section>").unwrap()]);
    assert!(page(&app, "/line?change=asking&path=a.rs&line=2").contains("<ins>+// CR: &lt;why&gt;?</ins>"));
}

#[test]
fn conflicts_lead_to_the_lines_opening_them() {
    let fixture = stack();
    fixture.create("clashing", "main", &alice());
    fixture.commit("clashing", &[("clash.txt", "ours\n")]);
    fixture.commit("main", &[("clash.txt", "theirs\n")]);
    fixture.cabaret.rebase(&id("clashing"), None, &BTreeSet::new()).unwrap();
    let app = app(&fixture);
    let show = page(&app, "/change?id=clashing");
    let start = show.find("<h2>Conflicts</h2>").unwrap();
    assert!(show.find("<h2>Description").unwrap() < start);
    expect![[r#"
        <h2>Conflicts</h2>
        <ul class="stacks">
        <li><div class="row" data-row><a class="title" href="/line?change=clashing&amp;path=clash.txt&amp;line=1">clash.txt:1</a></div></li>
        </ul>
    "#]].assert_eq(&show[start..start + show[start..].find("</section>").unwrap()]);
    assert!(page(&app, "/line?change=clashing&path=clash.txt&line=1").contains("&lt;&lt;&lt;&lt;"));
}

#[test]
fn files_fold_under_their_folders() {
    expect![[r#"
        <a class="up" rel="up" href="/change?id=bottom">‹ bottom</a>
        <header class="heading">
        <div>
        <h1>bottom</h1>
        </div>
        <div class="actions"><div class="split"><a class="button" data-key="!c" data-over href="/create-child?of=bottom">Create child</a><button popovertarget="others" title="Other ways to create" aria-label="Other ways to create">▾</button><div id="others" popover><a class="button" data-key="!pc" data-over href="/create-parent?of=bottom">Create parent</a></div></div></div>
        </header>
        <nav class="tabs"><a href="/change?id=bottom">Overview</a><a data-key="d" href="/files?change=bottom&amp;view=diff">Diff <span class="count">2</span></a><a data-key="r" href="/files?change=bottom&amp;view=review" aria-current="page">Review <span class="count">2</span></a></nav>
        <ul class="files">
        <li><div class="row file" data-row data-cursor><span class="kind modified" title="modified">M</span><a class="title" href="/diff?change=bottom&amp;view=review&amp;path=greeting.txt">greeting.txt</a><span class="counts"><span class="added">+1</span></span></div></li>
        <li><div class="row file" data-row><span class="kind added" title="added">A</span><a class="title" href="/diff?change=bottom&amp;view=review&amp;path=src%2Fnew.txt">src/new.txt</a><span class="counts"><span class="added">+1</span></span></div></li>
        </ul>
        <menu hidden><button data-selection="extend" data-key="V">Select from the cursor on</button></menu>
        <div class="selection actions" hidden><b></b><button data-selection="open" data-opens>Open diffs</button><form data-of-files method="post" action="/act"><input type="hidden" name="action" value="mark"><input type="hidden" name="change" value="bottom"><input type="hidden" name="tip" value="5ba0304fbde0984969fdab5fabe37e4f365f1ff9"><input type="hidden" name="path" value="greeting.txt"><input type="hidden" name="back" value="/files?change=bottom&amp;view=review"><button data-key="!m">Mark reviewed</button></form><button data-selection="clear">Clear</button></div>
        <menu hidden data-change-page="/change?id=bottom"><a class="button" data-key="!n" data-over href="/create">Create change</a><a class="button" data-key="^" data-over href="/step?of=bottom&amp;to=parents&amp;view=review">Go to a parent</a><a class="button" data-key="$" data-over href="/step?of=bottom&amp;to=children&amp;view=review">Go to a child</a><button data-on-change data-key="d">Diff</button><button data-on-change data-key="r">Review</button><button data-on-change data-key="!t">Edit title</button><button data-on-change data-key="!d">Edit description</button><button data-on-change data-key="!c">Create child</button><button data-on-change data-key="!pc">Create parent</button><button data-on-change data-key="!oa">Add owner</button><button data-on-change data-key="!or">Remove owner</button><button data-on-change data-key="!pa">Add parent</button><button data-on-change data-key="!pr">Remove parent</button><button data-on-change data-key="!pf">Fix parents</button><button data-on-change data-key="!l">Land</button><button data-on-change data-key="!r">Rebase</button><button data-on-change data-key="!a">Archive or unarchive</button><button data-on-change data-key="!e">Endorse or withdraw</button><button data-on-change data-key="!v">Widen reviewing</button></menu>
    "#]].assert_eq(&page(&app(&stack()), "/files?change=bottom&view=review"));
}

/// A folder's link stays short however many files it holds, and leads to those alone.
#[test]
fn folders_link_to_what_they_hold() {
    let fixture = stack();
    let files = ["a[1]/b/one.txt", "a[1]/b/two.txt", "a[1]/three.txt", "a1/four.txt"];
    fixture.commit("top", &files.map(|file| (file, "text\n")));
    let app = app(&fixture);
    let titles = |url: &str| -> String {
        let page = page(&app, url);
        let rows = page.split("<summary").skip(1).filter_map(|row| row.split("<a class=\"title\" ").nth(1));
        rows.flat_map(|row| [row.split("</a>").next().unwrap(), "\n"]).collect()
    };
    expect![[r#"
        href="/folder?change=top&amp;view=diff&amp;path=a%5B1%5D">a[1]/
        href="/folder?change=top&amp;view=diff&amp;path=a%5B1%5D%2Fb">b/
    "#]]
    .assert_eq(&titles("/files?change=top&view=diff"));
    expect![[r#"
        href="/diff?change=top&amp;view=diff&amp;path=a%5B1%5D%2Fb%2Fone.txt">a[1]/b/one.txt
        href="/diff?change=top&amp;view=diff&amp;path=a%5B1%5D%2Fb%2Ftwo.txt">a[1]/b/two.txt
    "#]]
    .assert_eq(&titles("/folder?change=top&view=diff&path=a%5B1%5D%2Fb"));
}

#[test]
fn diff_folds_files_and_hunks() {
    expect![[r#"
        <a class="up" rel="up" href="/files?change=bottom&amp;view=diff">‹ bottom</a>
        <header class="heading">
        <div>
        <h1>bottom</h1>
        </div>
        <div class="actions"><div class="split"><a class="button" data-key="!c" data-over href="/create-child?of=bottom">Create child</a><button popovertarget="others" title="Other ways to create" aria-label="Other ways to create">▾</button><div id="others" popover><a class="button" data-key="!pc" data-over href="/create-parent?of=bottom">Create parent</a></div></div></div>
        </header>
        <nav class="tabs"><a href="/change?id=bottom">Overview</a><a data-key="d" href="/files?change=bottom&amp;view=diff" aria-current="page">Diff <span class="count">2</span></a><a data-key="r" href="/files?change=bottom&amp;view=review">Review <span class="count">2</span></a></nav>
        <details class="diff" open>
        <summary class="row file" data-row data-cursor><span class="kind modified" title="modified">M</span><a class="title" href="/diff?change=bottom&amp;view=diff&amp;path=greeting.txt">greeting.txt</a><span class="counts"><span class="added">+1</span></span></summary>
        <pre class="hunk" data-row><b>@@ -1,1 +1,2 @@</b><span> hello</span><ins>+world</ins></pre>
        </details>
        <details class="diff" open>
        <summary class="row file" data-row><span class="kind added" title="added">A</span><a class="title" href="/diff?change=bottom&amp;view=diff&amp;path=src%2Fnew.txt">src/new.txt</a><span class="counts"><span class="added">+1</span></span></summary>
        <pre class="hunk" data-row><b>@@ -1,0 +1,1 @@</b><ins>+newer</ins></pre>
        </details>
        <menu hidden><button data-says data-key="^">greeting.txt is the first file</button><button data-says data-key="$">src/new.txt is the last file</button></menu>
        <menu hidden><a class="button" data-key="!n" data-over href="/create">Create change</a></menu>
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
        let line = response.body().lines().find(|line| line.starts_with("<p class=\"empty\"")).unwrap();
        format!("{} {line}", response.status().as_u16())
    };
    expect![[r#"404 <p class="empty">no such page</p>"#]].assert_eq(&shown("/nowhere"));
    expect![[r#"404 <p class="empty">no such page</p>"#]].assert_eq(&shown("/change?id=bottom&extra=1"));
    expect![[r#"404 <p class="empty">no such page</p>"#]].assert_eq(&shown("/files?change=bottom&view=sideways"));
    expect![[r#"500 <p class="empty">missing has no branch</p>"#]].assert_eq(&shown("/change?id=missing"));
    assert_eq!(app.respond(&request(Method::POST, "/").body(String::new()).unwrap()).status(), 405);
    // What the server's device has checked out is nothing to those it answers.
    expect![[r#"500 <p class="empty">home has no workspaces here</p>"#]].assert_eq(&shown("/home?section=workspaces"));
    expect![[r#"500 <p class="empty">workspaces are not shown here</p>"#]]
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
            marks.extend(line.strip_prefix("<a class=\"up\" rel=\"up\" ").map(str::to_owned));
            if line.contains("data-cursor") {
                let (before, _) = line.split_once(" data-cursor").unwrap();
                marks.push(format!("cursor: {}", &before[before.rfind('<').unwrap()..]));
            }
            for (_, rest) in line.match_indices("data-key=\"").map(|(at, _)| line.split_at(at)) {
                marks.push(rest.split_once('>').unwrap().0.to_owned());
            }
        }
        marks.join("\n")
    };
    expect![[r#"
        data-key="@" data-over href="/view-as?back=%2F" title="View as someone other than alice@example.com" aria-label="View as someone other than alice@example.com"
        data-key="!n" data-over href="/create"
        data-key="V"
        data-key="!r"
        data-key="!l"
        data-key="!a"
        data-key="!n" data-over href="/create"
        data-key="^"
        data-key="$"
        data-key="d"
        data-key="r"
        data-key="!t"
        data-key="!d"
        data-key="!c"
        data-key="!pc"
        data-key="!oa"
        data-key="!or"
        data-key="!pa"
        data-key="!pr"
        data-key="!pf"
        data-key="!l"
        data-key="!r"
        data-key="!a"
        data-key="!e"
        data-key="!v""#]].assert_eq(&marked("/"));
    expect![[r#"
        data-key="@" data-over href="/view-as?back=%2Fchange%3Fid%3Dbottom" title="View as someone other than alice@example.com" aria-label="View as someone other than alice@example.com"
        href="/">‹ Home</a>
        cursor: <h1 data-row
        data-key="!t" href="/edit?change=bottom&amp;field=title" title="Edit title" aria-label="Edit title"
        data-key="!c" data-over href="/create-child?of=bottom"
        data-key="!pc" data-over href="/create-parent?of=bottom"
        data-key="d" href="/files?change=bottom&amp;view=diff"
        data-key="r" href="/files?change=bottom&amp;view=review"
        data-key="!e"
        data-key="!d" href="/edit?change=bottom&amp;field=description" title="Edit description" aria-label="Edit description"
        data-key="!a"
        data-key="!v"
        data-key="!oa" placeholder="email or github:login" size="24" required
        data-key="!pa" href="/edit?change=bottom&amp;field=parent" title="Add parent" aria-label="Add parent"
        data-key="!n" data-over href="/create"
        data-key="^" data-over href="/step?of=bottom&amp;to=parents"
        data-key="$" data-over href="/step?of=bottom&amp;to=children"
        data-key="!or" data-over href="/remove-owner?of=bottom"
        data-key="!pr" data-over href="/remove-parent?of=bottom""#]]
    .assert_eq(&marked("/change?id=bottom"));
    expect![[r#"
        data-key="@" data-over href="/view-as?back=%2Ffiles%3Fchange%3Dbottom%26view%3Dreview" title="View as someone other than alice@example.com" aria-label="View as someone other than alice@example.com"
        href="/change?id=bottom">‹ bottom</a>
        data-key="!c" data-over href="/create-child?of=bottom"
        data-key="!pc" data-over href="/create-parent?of=bottom"
        data-key="d" href="/files?change=bottom&amp;view=diff"
        data-key="r" href="/files?change=bottom&amp;view=review" aria-current="page"
        cursor: <div class="row file" data-row
        data-key="V"
        data-key="!m"
        data-key="!n" data-over href="/create"
        data-key="^" data-over href="/step?of=bottom&amp;to=parents&amp;view=review"
        data-key="$" data-over href="/step?of=bottom&amp;to=children&amp;view=review"
        data-key="d"
        data-key="r"
        data-key="!t"
        data-key="!d"
        data-key="!c"
        data-key="!pc"
        data-key="!oa"
        data-key="!or"
        data-key="!pa"
        data-key="!pr"
        data-key="!pf"
        data-key="!l"
        data-key="!r"
        data-key="!a"
        data-key="!e"
        data-key="!v""#]]
    .assert_eq(&marked("/files?change=bottom&view=review"));
    expect![[r#"
        data-key="@" data-over href="/view-as?back=%2Fdiff%3Fchange%3Dbottom%26view%3Dreview%26path%3Dgreeting.txt" title="View as someone other than alice@example.com" aria-label="View as someone other than alice@example.com"
        href="/files?change=bottom&amp;view=review">‹ bottom</a>
        data-key="!c" data-over href="/create-child?of=bottom"
        data-key="!pc" data-over href="/create-parent?of=bottom"
        data-key="d" href="/files?change=bottom&amp;view=diff"
        data-key="r" href="/files?change=bottom&amp;view=review" aria-current="page"
        cursor: <summary class="row file" data-row
        data-key="!m"
        data-key="^"
        data-key="$" href="/diff?change=bottom&amp;view=review&amp;path=src%2Fnew.txt"
        data-key="!n" data-over href="/create""#]]
    .assert_eq(&marked("/diff?change=bottom&view=review&path=greeting.txt"));
}

/// With thousands of changes, a page of one that read the others would be slow, so those it has no
/// need of are made unreadable.
#[test]
fn a_changes_pages_read_no_unrelated_change() {
    let fixture = stack();
    let app = app(&fixture);
    fs::write(fixture.path("main/.git/refs/cabaret/changes/behind"), "1".repeat(40)).unwrap();
    let mut statuses = String::new();
    for url in [
        "/change?id=top",
        "/files?change=top&view=diff",
        "/files?change=top&view=review",
        "/diff?change=bottom&view=diff",
        "/edit?change=top&field=title",
        "/edit?change=top&field=parent",
        "/",
    ] {
        writeln!(statuses, "{} {url}", get(&app, url).status().as_u16()).unwrap();
    }
    expect![[r#"
        200 /change?id=top
        200 /files?change=top&view=diff
        200 /files?change=top&view=review
        200 /diff?change=bottom&view=diff
        200 /edit?change=top&field=title
        500 /edit?change=top&field=parent
        500 /
    "#]]
    .assert_eq(&statuses);
}

/// Stepping asks only where there is a choice, and keeps to the kind of page stepped from.
#[test]
fn stepping_leads_to_the_changes_next_to_one() {
    let fixture = stack();
    let app = app(&fixture);
    let step = |query: &str| {
        let response = get(&app, &format!("/step?{query}"));
        match response.headers().get(LOCATION) {
            Some(to) => to.to_str().unwrap().to_owned(),
            None => {
                let body = response.body();
                body.split_once("<main class=\"page\">\n").unwrap().1.split_once("</main>").unwrap().0.to_owned()
            }
        }
    };
    expect!["/change?id=bottom"].assert_eq(&step("of=top&to=parents"));
    expect!["/files?change=bottom&view=review"].assert_eq(&step("of=top&to=parents&view=review"));
    expect![[r#"
        <h1>Children of “bottom”</h1>
        <div class="picker">
        <input placeholder="filter" aria-label="Filter" autocomplete="off" autofocus>
        <nav><a class="choice picked" href="/change?id=behind">behind</a><a class="choice" href="/change?id=top">top</a></nav>
        </div>
        <a rel="up" href="/change?id=bottom">Cancel</a>
    "#]].assert_eq(&step("of=bottom&to=children"));
    expect![[r#"
        <h1>Children of “top”</h1>
        <p class="empty">no children</p>
        <a rel="up" href="/change?id=top">Cancel</a>
    "#]]
    .assert_eq(&step("of=top&to=children"));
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
        View::Edit { change: change.clone(), field: Field::Parent },
        View::Diff { change: change.clone(), land: None, view: DiffView::Review, paths: vec![] },
        View::Diff {
            change: change.clone(),
            land: None,
            view: DiffView::Diff,
            paths: vec![path("a b/ü.rs"), path("c?.rs")],
        },
        View::Folder { change: change.clone(), land: None, view: DiffView::Diff, folder: path("a b") },
        View::Page(Route::Show { change: change.clone(), land }),
        View::Page(Route::Files { view: DiffView::Diff, change: change.clone(), land }),
        View::Diff { change: change.clone(), land, view: DiffView::Diff, paths: vec![path("a b/ü.rs")] },
        View::Line { change: change.clone(), path: path("a b/ü.rs"), line: 12 },
        View::Ask(Ask::Create),
        View::Ask(Ask::CreateChild(change.clone())),
        View::Ask(Ask::CreateParent(change.clone())),
        View::Ask(Ask::RemoveOwner(change.clone())),
        View::Ask(Ask::RemoveParent(change.clone())),
        View::Ask(Ask::Step { change: change.clone(), toward: Toward::Parents, view: None }),
        View::Ask(Ask::Step { change: change.clone(), toward: Toward::Children, view: Some(DiffView::Review) }),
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
        /edit?change=team%2Fa%26b%3Dc%2Bd&field=parent
        /diff?change=team%2Fa%26b%3Dc%2Bd&view=review
        /diff?change=team%2Fa%26b%3Dc%2Bd&view=diff&path=a+b%2F%C3%BC.rs&path=c%3F.rs
        /folder?change=team%2Fa%26b%3Dc%2Bd&view=diff&path=a+b
        /change?id=team%2Fa%26b%3Dc%2Bd&land=cccccccccccccccccccccccccccccccccccccccc
        /files?change=team%2Fa%26b%3Dc%2Bd&land=cccccccccccccccccccccccccccccccccccccccc&view=diff
        /diff?change=team%2Fa%26b%3Dc%2Bd&land=cccccccccccccccccccccccccccccccccccccccc&view=diff&path=a+b%2F%C3%BC.rs
        /line?change=team%2Fa%26b%3Dc%2Bd&path=a+b%2F%C3%BC.rs&line=12
        /create
        /create-child?of=team%2Fa%26b%3Dc%2Bd
        /create-parent?of=team%2Fa%26b%3Dc%2Bd
        /remove-owner?of=team%2Fa%26b%3Dc%2Bd
        /remove-parent?of=team%2Fa%26b%3Dc%2Bd
        /step?of=team%2Fa%26b%3Dc%2Bd&to=parents
        /step?of=team%2Fa%26b%3Dc%2Bd&to=children&view=review
    "#]]
    .assert_eq(&urls);
    let renamed = ChangedFile::Renamed { from: path("old.rs"), path: path("new.rs") };
    expect!["/diff?change=team%2Fa%26b%3Dc%2Bd&view=review&path=old.rs&path=new.rs"]
        .assert_eq(&View::diff((&change).into(), DiffView::Review, [&renamed]).href());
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
    fixture.cabaret.set_title(&id("behind"), Some("Since renamed".into()), &BTreeSet::new()).unwrap();
    let app = app(&fixture);
    // The land's commit is made when the test runs.
    let page = |url: &str| {
        page(&app, &url.replace("COMMIT", &commit.to_string()))
            .replace(&commit.to_string(), "COMMIT")
            .replace(&commit.to_string()[..12], "SHORT")
    };

    let listed = page("/change?id=bottom");
    expect![[r#"
        <section class="landed">
        <h2>Landed</h2>
        <ul class="stacks">
        <li><div class="row" data-row><a class="title" href="/change?id=behind&amp;land=COMMIT">behind</a></div></li>
        </ul>
        </section>
        <menu hidden><a class="button" data-key="!n" data-over href="/create">Create change</a><a class="button" data-key="^" data-over href="/step?of=bottom&amp;to=parents">Go to a parent</a><a class="button" data-key="$" data-over href="/step?of=bottom&amp;to=children">Go to a child</a><a class="button" data-key="!or" data-over href="/remove-owner?of=bottom">Remove owner</a><a class="button" data-key="!pr" data-over href="/remove-parent?of=bottom">Remove parent</a></menu>
    "#]]
    .assert_eq(&listed[listed.find("<section class=\"landed\">").unwrap()..]);
    expect![[r#"
        <a class="up" rel="up" href="/change?id=behind">‹ Since renamed</a>
        <header class="heading">
        <div>
        <h1>behind</h1>
        <p><a class="id" href="/change?id=behind">behind</a><span class="badge">as landed</span></p>
        </div>
        </header>
        <nav class="tabs"><a href="/change?id=behind&amp;land=COMMIT" aria-current="page">Overview</a><a data-key="d" href="/files?change=behind&amp;land=COMMIT&amp;view=diff">Diff <span class="count">1</span></a><a data-key="r" href="/files?change=behind&amp;land=COMMIT&amp;view=review">Review <span class="count none">0</span></a></nav>
        <div class="columns">
        <article class="description" data-row>
        <h2>Description</h2>
        <p class="empty">no description</p>
        </article>
        <dl class="facts">
        <div class="fact" data-row><dt>Landed in</dt><dd><span class="chip"><a href="/change?id=bottom">bottom</a></span></dd></div>
        <div class="fact" data-row><dt>Landed at</dt><dd><code title="COMMIT">SHORT</code></dd></div>
        <div class="fact" data-row><dt>Owners</dt><dd><span class="chip">alice@example.com</span><span class="chip">bob@example.com</span></dd></div>
        <div class="fact" data-row><dt>Endorsed by</dt><dd><span class="chip">alice@example.com</span></dd></div>
        <div class="fact" data-row><dt>Tip</dt><dd><code title="a4337aac924efcf1282d4cd29906cf31f029d746">a4337aac924e</code></dd></div>
        <div class="fact" data-row><dt>Bases</dt><dd><code title="6c7c3bfcbf6562b70911cba025cac8f993a37616">6c7c3bfcbf65</code></dd></div>
        </dl>
        </div>
        <menu hidden><a class="button" data-key="!n" data-over href="/create">Create change</a><a class="button" data-key="^" data-over href="/step?of=behind&amp;to=parents">Go to a parent</a><a class="button" data-key="$" data-over href="/step?of=behind&amp;to=children">Go to a child</a></menu>
    "#]].assert_eq(&page("/change?id=behind&land=COMMIT"));
    expect![[r#"
        <a class="up" rel="up" href="/change?id=behind&amp;land=COMMIT">‹ Since renamed as landed</a>
        <header class="heading">
        <div>
        <h1>behind</h1>
        <p><a class="id" href="/change?id=behind">behind</a><span class="badge">as landed</span></p>
        </div>
        </header>
        <nav class="tabs"><a href="/change?id=behind&amp;land=COMMIT">Overview</a><a data-key="d" href="/files?change=behind&amp;land=COMMIT&amp;view=diff" aria-current="page">Diff <span class="count">1</span></a><a data-key="r" href="/files?change=behind&amp;land=COMMIT&amp;view=review">Review <span class="count none">0</span></a></nav>
        <ul class="files">
        <li><div class="row file" data-row data-cursor><span class="kind added" title="added">A</span><a class="title" href="/diff?change=behind&amp;land=COMMIT&amp;view=diff&amp;path=behind.txt">behind.txt</a><span class="counts"><span class="added">+1</span></span></div></li>
        </ul>
        <menu hidden><button data-selection="extend" data-key="V">Select from the cursor on</button></menu>
        <div class="selection actions" hidden><b></b><button data-selection="open" data-opens>Open diffs</button><button data-selection="clear">Clear</button></div>
        <menu hidden><a class="button" data-key="!n" data-over href="/create">Create change</a><a class="button" data-key="^" data-over href="/step?of=behind&amp;to=parents&amp;view=diff">Go to a parent</a><a class="button" data-key="$" data-over href="/step?of=behind&amp;to=children&amp;view=diff">Go to a child</a></menu>
    "#]].assert_eq(&page("/files?change=behind&land=COMMIT&view=diff"));
    expect![[r#"
        <a class="up" rel="up" href="/change?id=behind&amp;land=COMMIT">‹ Since renamed as landed</a>
        <header class="heading">
        <div>
        <h1>behind</h1>
        <p><a class="id" href="/change?id=behind">behind</a><span class="badge">as landed</span></p>
        </div>
        </header>
        <nav class="tabs"><a href="/change?id=behind&amp;land=COMMIT">Overview</a><a data-key="d" href="/files?change=behind&amp;land=COMMIT&amp;view=diff">Diff <span class="count">1</span></a><a data-key="r" href="/files?change=behind&amp;land=COMMIT&amp;view=review" aria-current="page">Review <span class="count none">0</span></a></nav>
        <p class="empty">no unreviewed files</p>
        <menu hidden><a class="button" data-key="!n" data-over href="/create">Create change</a><a class="button" data-key="^" data-over href="/step?of=behind&amp;to=parents&amp;view=review">Go to a parent</a><a class="button" data-key="$" data-over href="/step?of=behind&amp;to=children&amp;view=review">Go to a child</a></menu>
    "#]].assert_eq(&page("/files?change=behind&land=COMMIT&view=review"));
    expect![[r#"
        <a class="up" rel="up" href="/files?change=behind&amp;land=COMMIT&amp;view=diff">‹ Since renamed as landed</a>
        <header class="heading">
        <div>
        <h1>behind</h1>
        <p><a class="id" href="/change?id=behind">behind</a><span class="badge">as landed</span></p>
        </div>
        </header>
        <nav class="tabs"><a href="/change?id=behind&amp;land=COMMIT">Overview</a><a data-key="d" href="/files?change=behind&amp;land=COMMIT&amp;view=diff" aria-current="page">Diff <span class="count">1</span></a><a data-key="r" href="/files?change=behind&amp;land=COMMIT&amp;view=review">Review <span class="count none">0</span></a></nav>
        <details class="diff" open>
        <summary class="row file" data-row data-cursor><span class="kind added" title="added">A</span><a class="title" href="/diff?change=behind&amp;land=COMMIT&amp;view=diff&amp;path=behind.txt">behind.txt</a><span class="counts"><span class="added">+1</span></span></summary>
        <pre class="hunk" data-row><b>@@ -1,0 +1,1 @@</b><ins>+behind</ins></pre>
        </details>
        <menu hidden><button data-says data-key="^">behind.txt is the first file</button><button data-says data-key="$">behind.txt is the last file</button></menu>
        <menu hidden><a class="button" data-key="!n" data-over href="/create">Create change</a></menu>
    "#]].assert_eq(&page("/diff?change=behind&land=COMMIT&view=diff"));
}
