//! The page of what syncing has written to the forge.

use cabaret_lib::{Error, Exported, ForgeChange, ForgeChangeId, ForgeExport, ForgeExportLimit, Scope};
use cabaret_server::app::App;
use expect_test::expect;

use super::{
    fixture::{Fixture, alice, id},
    pages::{app, get},
};

/// The page, with times dropped as they are of when the test runs.
fn page(app: &App) -> String {
    let body = get(app, "/exports").into_body();
    let (_, rest) = body.split_once("<main class=\"page\">\n").unwrap();
    let page = rest.split_once("</main>").unwrap().0;
    let mut parts = page.split("<time>");
    let first = parts.next().unwrap().to_owned();
    parts.fold(first, |page, part| page + "<time>" + &part[part.find("</time>").unwrap()..])
}

#[test]
fn shows_pending_exports_over_past_ones() {
    let mut fixture = Fixture::new();
    fixture.root("main", &[("greeting.txt", "hello\n")]);
    let app = app(&fixture);
    expect![[r#"
        <h1>Exports</h1>
        <h2>Pending, if exporting</h2>
        <p class="empty">nothing</p>
        <h2>Latest since the server started</h2>
        <p class="empty">none</p>
    "#]]
    .assert_eq(&page(&app));

    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("greeting.txt", "hi\n")]);
    fixture.cabaret.set_description(&id("child"), Some("Greets <less> formally.".into())).unwrap();
    fixture.request_review("child");
    let exports = fixture.cabaret.forge_exports().unwrap();
    let [open] = &exports[..] else { panic!("{exports:?}") };
    fixture.cabaret.set_config(Scope::Local, &ForgeExportLimit(0)).unwrap();
    app.exports.record(&Exported { export: open, outcome: Ok(ForgeChangeId(1)) });
    let edit = ForgeExport {
        forge: Some(ForgeChange {
            number: Some(ForgeChangeId(1)),
            title: Some("Was".into()),
            description: open.description.clone(),
            parents: [id("other")].into(),
        }),
        ..open.clone()
    };
    let refusal = Error::from("GitHub said no");
    app.exports.record(&Exported { export: &edit, outcome: Err(&refusal) });
    expect![[r#"
        <h1>Exports</h1>
        <p class="blocked">exports pending: 1, over the limit of 0 a sync, so none are made; forge-export-limit sets it</p>
        <h2>Pending, if exporting</h2>
        <ul>
        <li><p>open for <a class="id" href="/change?id=child">child</a></p>
        <dl>
        <div class="fact"><dt>title</dt><dd><pre class="added">child</pre></dd></div>
        <div class="fact"><dt>base</dt><dd><pre class="added">main</pre></dd></div>
        <div class="fact"><dt>description</dt><dd><pre class="added">Greets &lt;less&gt; formally.</pre></dd></div>
        </dl></li>
        </ul>
        <h2>Latest since the server started</h2>
        <ul>
        <li><p><time></time> edit #1 for <a class="id" href="/change?id=child">child</a> <span class="blocked">failed: GitHub said no</span></p>
        <dl>
        <div class="fact"><dt>title</dt><dd><pre class="deleted">Was</pre><pre class="added">child</pre></dd></div>
        <div class="fact"><dt>base</dt><dd><pre class="deleted">other</pre><pre class="added">main</pre></dd></div>
        </dl></li>
        <li><p><time></time> open #1 for <a class="id" href="/change?id=child">child</a></p>
        <dl>
        <div class="fact"><dt>title</dt><dd><pre class="added">child</pre></dd></div>
        <div class="fact"><dt>base</dt><dd><pre class="added">main</pre></dd></div>
        <div class="fact"><dt>description</dt><dd><pre class="added">Greets &lt;less&gt; formally.</pre></dd></div>
        </dl></li>
        </ul>
    "#]].assert_eq(&page(&app));
}
