//! Actions: the forms pages offer, posted as a browser posts them.

use std::collections::BTreeSet;

use cabaret_html::{
    action::{Action, Submission},
    sequence::{Each, Sequence},
    view::View,
};
use cabaret_lib::{ChangeId, DiffView, HomeSection, RepoPaths, Reviewing, Route, safeguard::SafeguardKind};
use cabaret_server::app::{App, Provenance};
use expect_test::expect;
use http::{
    HeaderMap, HeaderName, Method, Response,
    header::{COOKIE, HOST, LOCATION, ORIGIN, SET_COOKIE},
};
use nonempty_collections::nebts;

use super::{
    fixture::{Fixture, alice, bob, id},
    pages::{app, get, request, stack},
};

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&")
}

/// The body a browser posts for the first form in `html` whose button says `label`, its fields
/// as the page filled them in but for those in `typed`.
fn form(html: &str, label: &str, typed: &[(&str, &str)]) -> String {
    // A button says its label, or is named by it where it shows only a mark.
    let (said, named) = (format!(">{label}</button></form>"), format!(" aria-label=\"{label}\">"));
    let end =
        html.find(&said).or_else(|| html.find(&named)).unwrap_or_else(|| panic!("no form says {label:?} in:\n{html}"));
    let form = &html[html[..end].rfind("<form").unwrap()..end];
    let mut body = form_urlencoded::Serializer::new(String::new());
    let entries = ["input", "textarea", "select"];
    for field in form.split('<').filter(|tag| entries.iter().any(|entry| tag.starts_with(entry))) {
        let attribute = |name: &str| {
            let (_, rest) = field.split_once(&format!("{name}=\""))?;
            Some(unescape(rest.split_once('"').unwrap().0))
        };
        let name = attribute("name").unwrap();
        let value = if field.starts_with("textarea") {
            // Opening with a line break that is not part of it.
            unescape(field.split_once(">\n").unwrap().1)
        } else if field.starts_with("select") {
            // A choice starts out unmade.
            String::new()
        } else {
            attribute("value").unwrap_or_default()
        };
        let value = typed.iter().find(|(field, _)| *field == name).map_or(value, |(_, typed)| (*typed).to_owned());
        body.append_pair(&name, &value);
    }
    body.finish()
}

fn post(app: &App, body: &str) -> Response<String> {
    app.respond(&request(Method::POST, "/act").body(body.to_owned()).unwrap())
}

/// Where `response` redirects to.
fn location(response: &Response<String>) -> &str { response.headers()[LOCATION].to_str().unwrap() }

/// Submit the form saying `label` on the page at `url`, returning the status and where it leads.
fn submit(app: &App, url: &str, label: &str, typed: &[(&str, &str)]) -> String {
    let response = post(app, &form(get(app, url).body(), label, typed));
    format!("{} {}", response.status().as_u16(), location(&response))
}

/// `feature`, owned by alice and bob, adds two files on `main`.
fn feature() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("feature", "main", &alice());
    fixture.cabaret.add_owner(&id("feature"), &bob()).unwrap();
    fixture.commit("feature", &[("one.txt", "one\n"), ("src/two.txt", "two\n")]);
    fixture
}

fn left_to_review(fixture: &Fixture) -> Vec<String> {
    fixture
        .cabaret
        .view_files(&id("feature"), DiffView::Review, &[])
        .unwrap()
        .iter()
        .map(|file| file.path().to_string())
        .collect()
}

/// The files listed offer it only once selected.
#[test]
fn files_are_marked_from_their_diffs_or_a_selection() {
    let fixture = feature();
    let app = app(&fixture);
    let shown = get(&app, "/diff?change=feature&view=review&path=one.txt").into_body();
    expect!["action=mark&change=feature&tip=TIP&path=one.txt&back=%2Fdiff%3Fchange%3Dfeature%26view%3Dreview%26path%3Dsrc%252Ftwo.txt"].assert_eq(&form(&shown, "Mark reviewed", &[]).replace(&fixture.tip("feature").to_string(), "TIP"));
    let listed = get(&app, "/files?change=feature&view=review").into_body();
    let (files, selection) = listed.split_once("<div class=\"selection actions\" hidden>").unwrap();
    assert!(!files.contains("<form"), "{files}");
    assert_eq!(selection.matches("<form").count(), 1, "{selection}");
    for url in [
        "/files?change=feature&view=diff",
        "/diff?change=feature&view=diff&path=one.txt",
    ] {
        assert!(!get(&app, url).body().contains("<form"), "{url}");
    }
}

#[test]
fn marking_a_files_diff_leads_to_the_next_left_to_review() {
    let fixture = feature();
    let app = app(&fixture);
    let diff = |path: &str| format!("/diff?change=feature&view=review&path={path}");
    // From the last, around to the first still unreviewed; from the only one left, to the list.
    expect!["303 /diff?change=feature&view=review&path=one.txt"].assert_eq(&submit(
        &app,
        &diff("src%2Ftwo.txt"),
        "Mark reviewed",
        &[],
    ));
    fixture.commit("feature", &[("src/two.txt", "two, again\n")]);
    expect!["303 /diff?change=feature&view=review&path=src%2Ftwo.txt"].assert_eq(&submit(
        &app,
        &diff("one.txt"),
        "Mark reviewed",
        &[],
    ));
    expect!["303 /files?change=feature&view=review"].assert_eq(&submit(
        &app,
        &diff("src%2Ftwo.txt"),
        "Mark reviewed",
        &[],
    ));
    assert_eq!(left_to_review(&fixture), [""; 0]);
}

#[test]
fn marking_reaches_only_what_the_reader_was_shown() {
    let fixture = feature();
    let app = app(&fixture);
    let shown = get(&app, "/diff?change=feature&view=review&path=one.txt").into_body();
    fixture.commit("feature", &[("one.txt", "one, again\n")]);
    assert_eq!(post(&app, &form(&shown, "Mark reviewed", &[])).status(), 303);
    assert_eq!(left_to_review(&fixture), ["one.txt", "src/two.txt"]);
    expect![[r#"
        <summary class="row file" data-row data-cursor><span class="kind modified" title="modified">M</span><a class="title" href="/diff?change=feature&amp;view=review&amp;path=one.txt">one.txt</a><span class="counts"><span class="added">+1</span><span class="deleted">-1</span></span>FORM</summary>
    "#]]
    .assert_eq(&{
        let again = get(&app, "/diff?change=feature&view=review&path=one.txt").into_body();
        let row = again.lines().find(|line| line.starts_with("<summary")).unwrap();
        format!("{}FORM{}\n", row.split_once("<form").unwrap().0, row.rsplit_once("</form>").unwrap().1)
    });
}

#[test]
fn refused_action_shows_why_and_offers_to_proceed() {
    let fixture = feature();
    let app = app(&fixture);
    let refused = post(&app, &form(get(&app, "/change?id=feature").body(), "Endorse", &[]));
    assert_eq!(refused.status(), 409);
    // Over the page it was asked from.
    let page = get(&app, "/change?id=feature").into_body();
    let (page, _) = page.split_once("</main>").unwrap();
    let shown = refused.body().strip_prefix(page).unwrap();
    expect![[r#"
        </main>
        <dialog class="over refusal" aria-labelledby="refusal" open>
        <div>
        <h1 id="refusal">Endorse “feature” anyway?</h1>
        <ul>
        <li>files left to review by: alice@example.com</li>
        </ul>
        <div class="actions"><span class="primary"><form method="post" action="/act"><input type="hidden" name="action" value="endorse"><input type="hidden" name="change" value="feature"><input type="hidden" name="allow" value="unreviewed"><input type="hidden" name="back" value="/change?id=feature"><button>Proceed anyway</button></form></span><a class="button" rel="up" href="/change?id=feature">Cancel</a></div>
        </div>
        </dialog>
        </body>
        </html>
    "#]]
    .assert_eq(shown);
    assert!(fixture.snapshot("feature").endorsers.is_empty());
    let proceeded = post(&app, &form(refused.body(), "Proceed anyway", &[]));
    assert_eq!((proceeded.status().as_u16(), location(&proceeded)), (303, "/change?id=feature"));
    assert_eq!(fixture.snapshot("feature").endorsers, BTreeSet::from([alice()]));
    expect!["303 /change?id=feature"].assert_eq(&submit(&app, "/change?id=feature", "Withdraw endorsement", &[]));
    assert!(fixture.snapshot("feature").endorsers.is_empty());
}

#[test]
fn reviewing_widens_a_step_at_a_time() {
    let fixture = feature();
    let app = app(&fixture);
    expect!["303 /change?id=feature"].assert_eq(&submit(&app, "/change?id=feature", "owners", &[]));
    expect!["303 /change?id=feature"].assert_eq(&submit(&app, "/change?id=feature", "all", &[]));
    expect!["all"].assert_eq(&fixture.snapshot("feature").reviewing.to_string());
    assert!(get(&app, "/change?id=feature").body().contains("<b aria-current=\"true\">all</b>"));
}

#[test]
fn requesting_review_widens_it_to_whoever_is_next() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("feature", "main", &alice());
    fixture.commit(
        "feature",
        &[(".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**\"]\nblock = \"bob@example.com\"\n")],
    );
    let app = app(&fixture);
    let request = || {
        submit(&app, "/change?id=feature", "Request review", &[]);
        fixture.snapshot("feature").reviewing.to_string()
    };
    expect!["owners"].assert_eq(&request());
    fixture.mark_all("feature");
    expect!["all"].assert_eq(&request());
}

/// The lines of the page at `url` that edit something or lead to editing it.
fn editing(app: &App, url: &str) -> String {
    let body = get(app, url).into_body();
    body.lines().filter(|line| line.contains("class=\"edit")).flat_map(|line| [line, "\n"]).collect()
}

#[test]
fn a_field_is_edited_where_it_is_shown() {
    let fixture = stack();
    let app = app(&fixture);
    expect![[r#"
        <h1 data-row data-cursor>bottom<a class="edit" data-key="!t" href="/edit?change=bottom&amp;field=title" title="Edit title" aria-label="Edit title">✎</a></h1>
        <h2>Description<a class="edit" data-key="!d" href="/edit?change=bottom&amp;field=description" title="Edit description" aria-label="Edit description">✎</a></h2>
    "#]].assert_eq(&editing(&app, "/change?id=bottom"));
    expect![[r#"
        <h1 data-row data-cursor>bottom<a class="edit" data-key="!t" href="/edit?change=bottom&amp;field=title" title="Edit title" aria-label="Edit title">✎</a></h1>
        <div class="editing"><form method="post" action="/act"><input type="hidden" name="action" value="set-description"><input type="hidden" name="change" value="bottom"><textarea name="description" rows="8" autofocus>
    "#]].assert_eq(&editing(&app, "/edit?change=bottom&field=description"));
    expect![[r#"
        <div class="editing"><form method="post" action="/act"><input type="hidden" name="action" value="set-title"><input type="hidden" name="change" value="bottom"><input name="title" value="bottom" autofocus><input type="hidden" name="back" value="/change?id=bottom"><button>Save</button></form> <a href="/change?id=bottom">Cancel</a></div>
        <h2>Description<a class="edit" data-key="!d" href="/edit?change=bottom&amp;field=description" title="Edit description" aria-label="Edit description">✎</a></h2>
    "#]].assert_eq(&editing(&app, "/edit?change=bottom&field=title"));
}

/// The lines of the page at `url` that hold controls, a control to a line.
fn controls(app: &App, url: &str) -> String {
    let body = get(app, url).into_body();
    let fields = body.lines().filter(|line| line.contains("class=\"fact\"") || line.contains("class=\"actions\""));
    let shown = fields.map(|line| {
        let hidden =
            line.split("<input type=\"hidden\"").map(|part| part.split_once('>').map_or(part, |(_, rest)| rest));
        let line: String =
            std::iter::once(line.split("<input type=\"hidden\"").next().unwrap()).chain(hidden.skip(1)).collect();
        line.replace("<form method=\"post\" action=\"/act\">", "\n  ").replace("</form>", "") + "\n"
    });
    shown.collect()
}

#[test]
fn what_a_change_page_shows_is_changed_where_it_stands() {
    let fixture = stack();
    let app = app(&fixture);
    let change = "/change?id=top";
    expect![[r#"
        <div class="actions"><div class="split"><a class="button" data-key="!c" data-over href="/create-child?of=top">Create child</a><button popovertarget="others" title="Other ways to create" aria-label="Other ways to create">▾</button><div id="others" popover><a class="button" data-key="!pc" data-over href="/create-parent?of=top">Create parent</a></div></div></div>
        <div class="actions">
          <button data-key="!e">Endorse</button>
          <button data-key="!r">Rebase onto “bottom”</button></div>
        <div class="fact" data-row><dt>Status</dt><dd><span class="badge">open</span>
          <button data-key="!a">Archive</button>
          <button>Make permanent</button></dd></div>
        <div class="fact" data-row><dt>Reviewing</dt><dd><span class="choice"><b aria-current="true">none</b>
          <button data-key="!v">owners</button>
          <button>all</button></span></dd></div>
        <div class="fact" data-row><dt>Owners</dt><dd><span class="chip">alice@example.com
          <button title="Remove alice@example.com" aria-label="Remove alice@example.com">×</button></span><details class="ask"><summary title="Add owner" aria-label="Add owner">+</summary>
          <input name="owner" data-key="!oa" placeholder="email or github:login" size="24" required><button>Add owner</button></details></dd></div>
        <div class="fact" data-row><dt>Endorsed by</dt><dd><span class="empty">none</span></dd></div>
        <div class="fact" data-row><dt>Parents</dt><dd><span class="chip"><a href="/change?id=bottom">bottom</a>
          <button title="Remove “bottom”" aria-label="Remove “bottom”">×</button></span><a class="add" data-key="!pa" href="/edit?change=top&amp;field=parent" title="Add parent" aria-label="Add parent">+</a></dd></div>
        <div class="fact" data-row><dt>Tip</dt><dd><code title="6c7c3bfcbf6562b70911cba025cac8f993a37616">6c7c3bfcbf65</code></dd></div>
        <div class="fact" data-row><dt>Bases</dt><dd><code title="6c7c3bfcbf6562b70911cba025cac8f993a37616">6c7c3bfcbf65</code> <span class="badge blocked">behind “bottom”</span></dd></div>
    "#]].assert_eq(&controls(&app, change));
    // What a press comes to, pressed again past any safeguard that refuses it.
    let done = |label: &str, typed: &[(&str, &str)]| {
        let from = if label == "Add parent" { "/edit?change=top&field=parent" } else { change };
        let mut response = post(&app, &form(get(&app, from).body(), label, typed));
        let refused = response.status() == 409;
        if refused {
            response = post(&app, &form(response.body(), "Proceed anyway", &[]));
        }
        let notice = response.headers()[SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
        format!("{}{} {notice}", if refused { "refused, then " } else { "" }, response.status().as_u16())
    };
    let keyed = |key: &str| {
        let page = get(&app, change).into_body();
        let marked = format!("<button data-key=\"{key}\"");
        let pressed = page.split(&marked).skip(1).map(|rest| rest.split_once("</button>").unwrap().0);
        pressed.collect::<Vec<_>>().join("\n")
    };
    expect!["303 cabaret_notice=%E2%80%9Ctop%E2%80%9D+reviewing%3A+owners"].assert_eq(&done("owners", &[]));
    expect!["refused, then 303 cabaret_notice=added+%E2%80%9Cbehind%E2%80%9D+as+a+parent+of+%E2%80%9Ctop%E2%80%9D"]
        .assert_eq(&done("Add parent", &[("parent", "behind")]));
    expect!["303 cabaret_notice=removed+%E2%80%9Cbottom%E2%80%9D+as+a+parent+of+%E2%80%9Ctop%E2%80%9D"]
        .assert_eq(&done("Remove “bottom”", &[]));
    expect!["303 cabaret_notice=endorsed+%E2%80%9Ctop%E2%80%9D"].assert_eq(&done("Endorse", &[]));
    // The key that endorses then withdraws.
    expect![[r#" title="Withdraw endorsement" aria-label="Withdraw endorsement">×"#]].assert_eq(&keyed("!e"));
    expect!["303 cabaret_notice=withdrew+endorsement+of+%E2%80%9Ctop%E2%80%9D"]
        .assert_eq(&done("Withdraw endorsement", &[]));
    expect!["refused, then 303 cabaret_notice=%E2%80%9Ctop%E2%80%9D+is+now+permanent"]
        .assert_eq(&done("Make permanent", &[]));
    expect!["refused, then 303 cabaret_notice=archived+%E2%80%9Ctop%E2%80%9D"].assert_eq(&done("Archive", &[]));
    expect![[r#"
        <div class="actions"><div class="split"><a class="button" data-key="!c" data-over href="/create-child?of=top">Create child</a><button popovertarget="others" title="Other ways to create" aria-label="Other ways to create">▾</button><div id="others" popover><a class="button" data-key="!pc" data-over href="/create-parent?of=top">Create parent</a></div></div></div>
        <div class="actions"></div>
        <div class="fact" data-row><dt>Status</dt><dd><span class="badge">archived</span>
          <button data-key="!a">Unarchive</button></dd></div>
        <div class="fact" data-row><dt>Reviewing</dt><dd><span class="choice">
          <button>none</button>
          <button>owners</button><b aria-current="true">all</b></span></dd></div>
        <div class="fact" data-row><dt>Owners</dt><dd><span class="chip">alice@example.com
          <button title="Remove alice@example.com" aria-label="Remove alice@example.com">×</button></span><details class="ask"><summary title="Add owner" aria-label="Add owner">+</summary>
          <input name="owner" data-key="!oa" placeholder="email or github:login" size="24" required><button>Add owner</button></details></dd></div>
        <div class="fact" data-row><dt>Endorsed by</dt><dd><span class="empty">none</span></dd></div>
        <div class="fact" data-row><dt>Parents</dt><dd><span class="chip"><a href="/change?id=behind">behind</a>
          <button title="Remove “behind”" aria-label="Remove “behind”">×</button></span><a class="add" data-key="!pa" href="/edit?change=top&amp;field=parent" title="Add parent" aria-label="Add parent">+</a></dd></div>
        <div class="fact" data-row><dt>Tip</dt><dd><code title="6c7c3bfcbf6562b70911cba025cac8f993a37616">6c7c3bfcbf65</code></dd></div>
        <div class="fact" data-row><dt>Bases</dt><dd><code title="6c7c3bfcbf6562b70911cba025cac8f993a37616">6c7c3bfcbf65</code></dd></div>
    "#]].assert_eq(&controls(&app, change));
    expect!["303 cabaret_notice=unarchived+%E2%80%9Ctop%E2%80%9D"].assert_eq(&done("Unarchive", &[]));
}

/// Created changes are shown, whatever page they were asked for on.
#[test]
fn changes_are_created_off_trunk_and_around_another() {
    let fixture = stack();
    let app = app(&fixture);
    let created = |url: &str, title: &str| {
        let response = post(&app, &form(get(&app, url).body(), "Create", &[("title", title)]));
        let shown = location(&response).strip_prefix("/change?id=").unwrap();
        let id = id(shown);
        let titled = |ids: BTreeSet<ChangeId>| {
            ids.iter().map(|id| app.cabaret.name(id).unwrap()).collect::<Vec<_>>().join(", ")
        };
        format!(
            "{} on [{}] under [{}]",
            app.cabaret.name(&id).unwrap(),
            titled(fixture.snapshot(shown).parents),
            titled(app.cabaret.children(&id).unwrap())
        )
    };
    expect!["Off trunk on [main] under []"].assert_eq(&created("/create", "Off trunk"));
    expect!["Over top on [top] under []"].assert_eq(&created("/create-child?of=top", "Over top"));
    expect!["Under top on [bottom] under [top]"].assert_eq(&created("/create-parent?of=top", "Under top"));
}

#[test]
fn which_owner_or_parent_to_remove_is_picked() {
    let fixture = stack();
    let app = app(&fixture);
    let asked = |url: &str| {
        let body = get(&app, url).into_body();
        body.split_once("<main class=\"page\">\n").unwrap().1.split_once("</main>").unwrap().0.to_owned()
    };
    expect![[r#"
        <h1>Remove owner of “bottom”</h1>
        <div class="picker">
        <input placeholder="filter" aria-label="Filter" autocomplete="off" autofocus>
        <form method="post" action="/act"><input type="hidden" name="action" value="remove-owner"><input type="hidden" name="change" value="bottom"><input type="hidden" name="back" value="/change?id=bottom"><button name="owner" class="choice picked" value="alice@example.com">alice@example.com</button><button name="owner" class="choice" value="bob@example.com">bob@example.com</button></form>
        </div>
        <a rel="up" href="/change?id=bottom">Cancel</a>
    "#]].assert_eq(&asked("/remove-owner?of=bottom"));
    expect![[r#"
        <h1>Remove parent of “top”</h1>
        <div class="picker">
        <input placeholder="filter" aria-label="Filter" autocomplete="off" autofocus>
        <form method="post" action="/act"><input type="hidden" name="action" value="remove-parent"><input type="hidden" name="change" value="top"><input type="hidden" name="back" value="/change?id=top"><button name="parent" class="choice picked" value="bottom">bottom</button></form>
        </div>
        <a rel="up" href="/change?id=top">Cancel</a>
    "#]].assert_eq(&asked("/remove-parent?of=top"));
    let allow = BTreeSet::from([SafeguardKind::BaseMoves, SafeguardKind::Parentless]);
    fixture.cabaret.remove_parent(&id("top"), &id("bottom"), &allow).unwrap();
    expect![[r#"
        <h1>Remove parent of “top”</h1>
        <p class="empty">no parents</p>
        <a rel="up" href="/change?id=top">Cancel</a>
    "#]].assert_eq(&asked("/remove-parent?of=top"));
}

/// Fixing is offered only while there is something to fix.
#[test]
fn a_change_on_an_archived_parent_offers_to_fix_it() {
    let fixture = stack();
    let app = app(&fixture);
    // What a press on `change`'s page leads to, past any safeguard that refuses it.
    let press = |change: &str, label: &str| {
        let response = post(&app, &form(get(&app, change).body(), label, &[]));
        match response.status().as_u16() {
            409 => post(&app, &form(response.body(), "Proceed anyway", &[])),
            _ => response,
        }
    };
    let offered = || get(&app, "/change?id=top").body().contains("data-key=\"!pf\"");
    assert!(!offered());
    press("/change?id=bottom", "Archive");
    assert!(offered());
    assert_eq!(location(&press("/change?id=top", "Fix parents")), "/change?id=top");
    assert_eq!(fixture.snapshot("top").parents, BTreeSet::from([id("main")]));
    assert!(!offered());
}

/// What came of posting `body` as a sequence, and the form going on from a refusal.
fn run(app: &App, body: &str) -> (String, Option<String>) {
    let response = app.respond(&request(Method::POST, "/act-each").body(body.to_owned()).unwrap());
    if response.status() == 409 {
        let body = response.body();
        let notice = body.lines().find(|line| line.starts_with("<p class=\"notice\"")).unwrap_or_default();
        let dialog = body.split_once("<dialog").unwrap().1.split_once("<form").unwrap().0;
        return (format!("{notice}\n<dialog{dialog}"), Some(form(body, "Proceed anyway", &[])));
    }
    let notice = response.headers().get(SET_COOKIE).map(|cookie| cookie.to_str().unwrap().split(';').next().unwrap());
    (format!("{} {}", response.status().as_u16(), notice.unwrap_or(response.body())), None)
}

/// Archiving goes children first, so that none is left open on an archived parent.
#[test]
fn several_changes_are_archived_and_unarchived_together() {
    let fixture = stack();
    let app = app(&fixture);
    let body = "each=toggle-archived&change=bottom&change=top&change=behind&back=%2F";
    expect!["303 cabaret_notice=archived+%E2%80%9Ctop%E2%80%9D%3B+archived+%E2%80%9Cbehind%E2%80%9D%3B+archived+%E2%80%9Cbottom%E2%80%9D"].assert_eq(&run(&app, body).0);
    for change in ["bottom", "top", "behind"] {
        assert!(fixture.snapshot(change).archived, "{change}");
    }
    expect!["303 cabaret_notice=unarchived+%E2%80%9Cbottom%E2%80%9D%3B+unarchived+%E2%80%9Cbehind%E2%80%9D%3B+unarchived+%E2%80%9Ctop%E2%80%9D"].assert_eq(&run(&app, body).0);
}

/// Proceeding past what refused one change goes on from it, and allows nothing of the next.
#[test]
fn a_sequence_goes_on_from_the_change_refused() {
    let fixture = Fixture::new();
    fixture.root("main", &[("greeting.txt", "hello\n")]);
    for change in ["one", "two"] {
        fixture.create(change, "main", &alice());
        fixture.commit(change, &[(&format!("{change}.txt"), "new\n")]);
        fixture.request_review(change);
    }
    let app = app(&fixture);
    let (refused, again) = run(&app, "each=toggle-endorsed&change=one&change=two&back=%2F");
    expect![[r#"

        <dialog class="over refusal" aria-labelledby="refusal" open>
        <div>
        <h1 id="refusal">Endorse “one” anyway?</h1>
        <ul>
        <li>files left to review by: alice@example.com</li>
        </ul>
        <div class="actions"><span class="primary">"#]].assert_eq(&refused);
    let (refused, again) = run(&app, &again.unwrap());
    expect![[r#"
        <p class="notice" role="status">endorsed “one”</p>
        <dialog class="over refusal" aria-labelledby="refusal" open>
        <div>
        <h1 id="refusal">Endorse “two” anyway?</h1>
        <ul>
        <li>files left to review by: alice@example.com</li>
        </ul>
        <div class="actions"><span class="primary">"#]].assert_eq(&refused);
    expect!["303 cabaret_notice=endorsed+%E2%80%9Ctwo%E2%80%9D"].assert_eq(&run(&app, &again.unwrap()).0);
}

/// Conflicts are to be resolved before what is stacked on them moves.
#[test]
fn a_sequence_stops_at_conflicts() {
    let fixture = Fixture::new();
    fixture.root("main", &[("greeting.txt", "hello\n")]);
    fixture.create("lower", "main", &alice());
    fixture.commit("lower", &[("greeting.txt", "hi\n")]);
    fixture.create("upper", "lower", &alice());
    fixture.commit("main", &[("greeting.txt", "hey\n")]);
    let app = app(&fixture);
    expect!["303 cabaret_notice=rebased+%E2%80%9Clower%E2%80%9D+onto+main%3B+conflicts+in+greeting.txt%2C+to+resolve+in+a+workspace%3B+stopped+before+%E2%80%9Cupper%E2%80%9D"].assert_eq(&run(&app, "each=rebase&change=lower&change=upper&back=%2F").0);
}

#[test]
fn every_sequence_parses_back_from_its_fields() {
    let changes = nebts![id("a&b"), id("c")];
    let back = View::Page(Route::Home { section: HomeSection::Outbox });
    let allow = Some((id("c"), nebts![SafeguardKind::BaseMoves, SafeguardKind::Parentless]));
    for each in [Each::Rebase, Each::Land, Each::ToggleArchived, Each::ToggleEndorsed, Each::WidenReviewing] {
        for allow in [None, allow.clone()] {
            let sequence = Sequence { each, changes: changes.clone(), allow, back: back.clone() };
            let body = form_urlencoded::Serializer::new(String::new()).extend_pairs(sequence.fields()).finish();
            assert_eq!(Sequence::parse(&body), Some(sequence), "{body}");
        }
    }
    assert_eq!(Sequence::parse("each=land&back=%2F"), None);
}

#[test]
fn title_and_description_are_set_and_cleared() {
    let fixture = feature();
    let app = app(&fixture);
    submit(&app, "/edit?change=feature&field=title", "Save", &[("title", "A <better> title")]);
    submit(&app, "/edit?change=feature&field=description", "Save", &[("description", "Two\r\nlines & more.")]);
    let snapshot = fixture.snapshot("feature");
    expect![[r#"(Some("A <better> title"), Some("Two\nlines & more."))"#]]
        .assert_eq(&format!("{:?}", (&snapshot.title, &snapshot.description)));
    // What was set is what the forms then hold, so saving one untouched changes nothing.
    submit(&app, "/edit?change=feature&field=title", "Save", &[]);
    submit(&app, "/edit?change=feature&field=description", "Save", &[]);
    let saved = fixture.snapshot("feature");
    assert_eq!((saved.title, saved.description), (snapshot.title, snapshot.description));
    submit(&app, "/edit?change=feature&field=title", "Save", &[("title", " ")]);
    submit(&app, "/edit?change=feature&field=description", "Save", &[("description", "")]);
    let snapshot = fixture.snapshot("feature");
    assert_eq!((snapshot.title, snapshot.description), (None, None));
}

#[test]
fn owners_are_added_freely_and_removed_past_a_safeguard() {
    let fixture = feature();
    let app = app(&fixture);
    let owners = || fixture.snapshot("feature").owners.iter().map(ToString::to_string).collect::<Vec<_>>().join(" ");
    let change = "/change?id=feature";
    expect!["303 /change?id=feature"].assert_eq(&submit(&app, change, "Add owner", &[("owner", " github:carol ")]));
    expect!["alice@example.com bob@example.com github:carol"].assert_eq(&owners());
    let refused = post(&app, &form(get(&app, change).body(), "Remove github:carol", &[]));
    assert_eq!(refused.status(), 409);
    assert!(refused.body().contains("github:carol would no longer own it"), "{}", refused.body());
    assert_eq!(post(&app, &form(refused.body(), "Proceed anyway", &[])).status(), 303);
    expect!["alice@example.com bob@example.com"].assert_eq(&owners());
}

#[test]
fn only_this_sites_own_forms_are_taken() {
    let fixture = feature();
    let app = app(&fixture);
    let body = form(get(&app, "/change?id=feature").body(), "owners", &[]);
    let status = |body: &str| post(&app, body).status();
    let elsewhere = request(Method::POST, "/act").header("Sec-Fetch-Site", "cross-site").body(body.clone()).unwrap();
    assert_eq!(app.respond(&elsewhere).status(), 403);
    assert_eq!(status("action=destroy&change=feature&back=%2F"), 400);
    assert_eq!(status(&format!("{body}&extra=1")), 400);
    // A form may only lead back to one of this site's own pages.
    let away = body.replace("back=%2Fchange%3Fid%3Dfeature", "back=https%3A%2F%2Fexample.com%2F");
    assert_eq!(status(&away), 400);
    expect!["none"].assert_eq(&fixture.snapshot("feature").reviewing.to_string());

    let here = |fetch_site: Option<&'static str>, origin: Option<&'static str>| {
        let mut headers = HeaderMap::new();
        headers.insert(HOST, "cabaret.example:8137".parse().unwrap());
        headers.extend(fetch_site.map(|site| (HeaderName::from_static("sec-fetch-site"), site.parse().unwrap())));
        headers.extend(origin.map(|origin| (ORIGIN, origin.parse().unwrap())));
        Provenance::of(&headers)
    };
    assert_eq!(here(Some("same-origin"), None), Provenance::Here);
    assert_eq!(here(Some("cross-site"), Some("http://cabaret.example:8137")), Provenance::Elsewhere);
    assert_eq!(here(Some("same-site"), None), Provenance::Elsewhere);
    assert_eq!(here(None, Some("http://cabaret.example:8137")), Provenance::Here);
    assert_eq!(here(None, Some("https://example.com")), Provenance::Elsewhere);
    assert_eq!(here(None, None), Provenance::Here);
}

#[test]
fn every_submission_parses_back_from_its_fields() {
    let (change, back) =
        (id("team/feature"), View::Page(Route::Files { view: DiffView::Review, change: id("x"), land: None }));
    let tip = "1234567890123456789012345678901234567890".parse().unwrap();
    let actions = [
        Action::Mark {
            change: change.clone(),
            land: None,
            tip,
            paths: RepoPaths(nebts!["a b.rs".parse().unwrap(), "c&d.rs".parse().unwrap()]),
        },
        Action::Mark { change: change.clone(), land: Some(tip), tip, paths: RepoPaths(nebts!["a".parse().unwrap()]) },
        Action::Endorse { change: change.clone() },
        Action::Unendorse { change: change.clone() },
        Action::Rebase { change: change.clone() },
        Action::Land { change: change.clone() },
        Action::SetReviewing { change: change.clone(), reviewing: Reviewing::All },
        Action::Archive { change: change.clone() },
        Action::Unarchive { change: change.clone() },
        Action::SetPermanent { change: change.clone(), permanent: true },
        Action::AddParent { change: change.clone(), parent: id("main") },
        Action::RemoveParent { change: change.clone(), parent: id("main") },
        Action::FixParents { change: change.clone() },
        Action::AddOwner { change: change.clone(), owner: bob() },
        Action::RemoveOwner { change: change.clone(), owner: bob() },
        Action::SetTitle { change: change.clone(), title: Some("Title".into()) },
        Action::SetTitle { change: change.clone(), title: None },
        Action::CreateChild { change: change.clone(), title: "A & B".into() },
        Action::CreateParent { change: change.clone(), title: "A & B".into() },
        Action::SetDescription { change: change.clone(), description: Some("Described.\n".into()) },
        Action::SetDescription { change, description: None },
    ];
    for action in actions {
        let allow = BTreeSet::from([SafeguardKind::Unreviewed, SafeguardKind::RemovesOthers]);
        let submission = Submission { action, allow, back: back.clone() };
        let mut body = form_urlencoded::Serializer::new(String::new());
        body.extend_pairs(submission.fields());
        let body = body.finish();
        assert_eq!(Submission::parse(&body), Some(submission), "{body}");
    }
}

#[test]
fn a_change_behind_its_parent_offers_to_rebase() {
    let fixture = stack();
    let app = app(&fixture);
    assert!(!get(&app, "/change?id=bottom").body().contains("Rebase"));
    let behind = get(&app, "/change?id=behind").into_body();
    let actions = behind.lines().find(|line| line.starts_with("<div class=\"actions\"><span")).unwrap();
    expect![[r#"
        <div class="actions"><span class="primary">
        <form method="post" action="/act"><input type="hidden" name="action" value="rebase"><input type="hidden" name="change" value="behind"><input type="hidden" name="back" value="/change?id=behind"><button data-key="!r">Rebase onto “bottom”</button></form></span></div>"#]].assert_eq(&actions.replace("<form", "\n<form"));
    let rebased = post(&app, &form(get(&app, "/change?id=behind").body(), "Rebase onto “bottom”", &[]));
    expect![[r#"
        (
            303,
            "/change?id=behind",
            "cabaret_notice=rebased+%E2%80%9Cbehind%E2%80%9D+onto+%E2%80%9Cbottom%E2%80%9D; Path=/; Max-Age=60; HttpOnly; SameSite=Lax",
        )
    "#]]
    .assert_debug_eq(&(rebased.status().as_u16(), location(&rebased), &rebased.headers()[SET_COOKIE]));
    assert_eq!(fixture.snapshot("behind").bases, [fixture.tip("bottom")].into());
    assert!(!get(&app, "/change?id=behind").body().contains("Rebase"));
}

#[test]
fn a_change_ready_to_land_offers_to() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("solo", "main", &alice());
    fixture.commit("solo", &[("one.txt", "one\n")]);
    fixture.mark_all("solo");
    fixture.endorse("solo");
    fixture.review_by_all("solo");
    let app = app(&fixture);
    let change = get(&app, "/change?id=solo").into_body();
    let landed = post(&app, &form(&change, "Land into main", &[]));
    expect![[r#"
        (
            303,
            Some(
                "cabaret_notice=landed+%E2%80%9Csolo%E2%80%9D+into+main; Path=/; Max-Age=60; HttpOnly; SameSite=Lax",
            ),
        )
    "#]]
    .assert_debug_eq(&(landed.status().as_u16(), &landed.headers().get(SET_COOKIE)));
    assert!(fixture.snapshot("solo").archived);
    assert!(!get(&app, "/change?id=solo").body().contains("Land into"));
}

/// The page an action returns to says what it did, once.
#[test]
fn the_page_after_an_action_says_what_it_did() {
    let fixture = feature();
    let app = app(&fixture);
    let done =
        post(&app, &form(get(&app, "/diff?change=feature&view=review&path=one.txt").body(), "Mark reviewed", &[]));
    let left = done.headers()[SET_COOKIE].to_str().unwrap().split_once(';').unwrap().0.to_owned();
    expect!["cabaret_notice=marked+one.txt+of+%E2%80%9Cfeature%E2%80%9D+reviewed"].assert_eq(&left);
    let back = app.respond(&request(Method::GET, location(&done)).header(COOKIE, &left).body(String::new()).unwrap());
    let said: Vec<&str> = back.body().lines().filter(|line| line.contains("class=\"notice\"")).collect();
    expect![[r#"
        [
            "<p class=\"notice\" role=\"status\">marked one.txt of “feature” reviewed</p>",
        ]
    "#]]
    .assert_debug_eq(&said);
    expect![[r#"
        "cabaret_notice=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax"
    "#]]
    .assert_debug_eq(&back.headers()[SET_COOKIE]);
    assert!(!get(&app, "/files?change=feature&view=review").body().contains("class=\"notice\""));
}

/// So that what was written reaches others without waiting out the interval.
#[test]
fn an_action_asks_for_a_sync() {
    let fixture = feature();
    let (schedule, woken) = cabaret_server::sync::Schedule::new();
    let app = App { schedule: std::sync::Arc::new(schedule), ..app(&fixture) };
    assert!(woken.try_recv().is_err());
    submit(&app, "/change?id=feature", "owners", &[]);
    assert!(woken.try_recv().is_ok());
}

/// A landed version the change has moved on from is listed on home and the change's page until its
/// files are marked from their diffs there.
#[test]
fn a_landed_version_is_reviewed_from_where_it_is_listed() {
    let fixture = feature();
    let allow = BTreeSet::from([SafeguardKind::Unreviewed, SafeguardKind::Unendorsed]);
    fixture.cabaret.land(&id("feature"), &allow).unwrap();
    let commit = fixture.tip("main").to_string();
    fixture.cabaret.unarchive(&id("feature"), &BTreeSet::new()).unwrap();
    let app = app(&fixture);
    // The land's commit is made when the test runs.
    let listed = |url: &str| -> String {
        let page = get(&app, url).into_body().replace(&commit, "COMMIT");
        page.split_inclusive('\n').filter(|line| line.contains("land=COMMIT")).collect()
    };
    expect![[r#"
        <li><div class="row archived" data-row><a class="title" href="/change?id=feature&amp;land=COMMIT">feature</a><span class="badge">as landed</span><span class="detail"><span class="badge">review 2 files</span></span></div></li>
    "#]].assert_eq(&listed("/"));
    expect![[r#"
        <li><div class="row" data-row><a class="title" href="/change?id=feature&amp;land=COMMIT">feature</a><span class="detail"><span class="badge">review 2 files</span></span></div></li>
    "#]].assert_eq(&listed("/change?id=feature"));

    let review = format!("/files?change=feature&land={commit}&view=review");
    let diff = |path: &str| format!("/diff?change=feature&land={commit}&view=review&path={path}");
    let next = submit(&app, &diff("one.txt"), "Mark reviewed", &[]);
    assert_eq!(next, format!("303 {}", diff("src%2Ftwo.txt")));
    assert_eq!(submit(&app, &diff("src%2Ftwo.txt"), "Mark reviewed", &[]), format!("303 {review}"));
    expect![[""]].assert_eq(&listed("/"));
    expect![[""]].assert_eq(&listed("/change?id=feature"));
}

#[test]
fn a_refusal_names_changes_by_title() {
    let fixture = stack();
    fixture.cabaret.set_title(&id("behind"), Some("Follow up".into()), &BTreeSet::new()).unwrap();
    fixture.cabaret.set_title(&id("top"), Some("Top it off".into()), &BTreeSet::new()).unwrap();
    let app = app(&fixture);
    let refused = post(&app, &form(get(&app, "/change?id=bottom").body(), "Archive", &[]));
    let (_, dialog) = refused.body().split_once("<dialog").unwrap();
    let why = dialog.lines().find(|line| line.starts_with("<li>")).unwrap();
    expect!["<li>children still landing into it: “Follow up”, “Top it off”</li>"].assert_eq(why);
}
