//! What the server serves around the calls: the UI's one document, and its files.

use std::{fs, sync::Arc};

use cabaret_lib::Audience;
use cabaret_server::{app::App, auth::Auth, sync::Schedule, ui::Ui};
use expect_test::expect;
use http::{
    Method, Request, Response,
    header::{CACHE_CONTROL, CONTENT_TYPE, HOST},
};

use super::fixture::{Fixture, alice, bob, id, open_cabaret};

/// A UI that is only what the server tells it.
fn ui() -> Ui {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("assets")).unwrap();
    for (name, text) in
        [("index.html", "<div id=\"root\"></div>"), ("ui.js", "ui"), ("ui.css", "style"), ("assets/more.js", "more")]
    {
        fs::write(dir.path().join(name), text).unwrap();
    }
    Ui::read(dir.path()).unwrap()
}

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
        ui: ui(),
    }
}

/// A request as a browser on the server's own device makes it.
pub fn request(method: Method, url: &str) -> http::request::Builder {
    Request::builder().method(method).uri(url).header(HOST, "localhost")
}

pub fn get(app: &App, url: &str) -> Response<String> {
    app.respond(&request(Method::GET, url).body(String::new()).unwrap())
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
fn every_page_is_the_uis_document_and_nothing_else_is() {
    let app = app(&stack());
    let served = |url: &str| {
        let response = get(&app, url);
        let header = |name| response.headers().get(name).map_or("", |value| value.to_str().unwrap());
        let (content_type, caching) = (header(CONTENT_TYPE), header(CACHE_CONTROL));
        format!("{url}: {} {content_type} {caching} {}", response.status().as_u16(), response.body().trim_end())
    };
    let served = ["/", "/changes/bottom/diff", "/ui.js", "/ui.css", "/assets/more.js", "/assets/none.js", "/nowhere"]
        .map(served);
    expect![[r#"
        /: 200 text/html; charset=utf-8  <div id="root"></div>
        /changes/bottom/diff: 200 text/html; charset=utf-8  <div id="root"></div>
        /ui.js: 200 text/javascript; charset=utf-8  ui
        /ui.css: 200 text/css; charset=utf-8  style
        /assets/more.js: 200 text/javascript; charset=utf-8 max-age=31536000, immutable more
        /assets/none.js: 404 text/plain; charset=utf-8  no such page
        /nowhere: 404 text/plain; charset=utf-8  no such page"#]]
    .assert_eq(&served.join("\n"));
}
