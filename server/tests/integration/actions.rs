//! Actions: the forms pages offer, posted as a browser posts them.

use std::collections::BTreeSet;

use cabaret_lib::{DiffView, Reviewing, Route, safeguard::SafeguardKind};
use cabaret_server::{
    action::{Action, Submission},
    app::{App, Provenance},
    view::View,
};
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
    let button = format!(">{label}</button></form>");
    let end = html.find(&button).unwrap_or_else(|| panic!("no form says {label:?} in:\n{html}"));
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
            unescape(field.split_once('>').unwrap().1)
        } else if field.starts_with("select") {
            let (_, chosen) = form.split_once("<option selected>").unwrap();
            unescape(chosen.split_once('<').unwrap().0)
        } else {
            attribute("value").unwrap()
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
    fixture.cabaret.review_files(&id("feature"), &[]).unwrap().iter().map(|file| file.path().to_string()).collect()
}

#[test]
fn marking_a_file_from_the_review_list_returns_to_what_is_left() {
    let fixture = feature();
    let app = app(&fixture);
    let files = get(&app, "/files?change=feature&view=review").into_body();
    expect![[r#"action=mark&change=feature&tip=TIP&path=one.txt&back=%2Ffiles%3Fchange%3Dfeature%26view%3Dreview"#]]
        .assert_eq(&form(&files, "mark reviewed", &[]).replace(&fixture.tip("feature").to_string(), "TIP"));
    expect!["303 /files?change=feature&view=review"].assert_eq(&submit(
        &app,
        "/files?change=feature&view=review",
        "mark reviewed",
        &[],
    ));
    assert_eq!(left_to_review(&fixture), ["src/two.txt"]);
    // The other views only read, so offer nothing to mark.
    assert!(!get(&app, "/files?change=feature&view=diff").body().contains("<form"));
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
        "mark reviewed",
        &[],
    ));
    fixture.commit("feature", &[("src/two.txt", "two, again\n")]);
    expect!["303 /diff?change=feature&view=review&path=src%2Ftwo.txt"].assert_eq(&submit(
        &app,
        &diff("one.txt"),
        "mark reviewed",
        &[],
    ));
    expect!["303 /files?change=feature&view=review"].assert_eq(&submit(
        &app,
        &diff("src%2Ftwo.txt"),
        "mark reviewed",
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
    assert_eq!(post(&app, &form(&shown, "mark reviewed", &[])).status(), 303);
    assert_eq!(left_to_review(&fixture), ["one.txt", "src/two.txt"]);
    expect![[r#"
        <summary class="line" data-cursor><a href="/diff?change=feature&amp;view=review&amp;path=one.txt"><span class="modified">one.txt</span><span class="added"> +1</span><span class="deleted"> -1</span></a>FORM</summary>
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
    let (_, shown) = refused.body().split_once("<main class=\"page\">\n").unwrap();
    expect![[r#"
        <div class="line" data-cursor><span class="muted">Refused:</span></div>
        <div class="line">  files left to review by: alice@example.com</div>
        </main>
        <section class="actions"><form method="post" action="/act"><input type="hidden" name="action" value="endorse"><input type="hidden" name="change" value="feature"><input type="hidden" name="allow" value="unreviewed"><input type="hidden" name="back" value="/change?id=feature"><button>Proceed anyway</button></form><a href="/change?id=feature">Cancel</a></section>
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
fn change_page_offers_its_actions() {
    let fixture = feature();
    let body = get(&app(&fixture), "/change?id=feature").into_body();
    expect![[r#"
        <section class="actions">
        <form method="post" action="/act"><input type="hidden" name="action" value="endorse"><input type="hidden" name="change" value="feature"><input type="hidden" name="back" value="/change?id=feature"><button data-key="!e">Endorse</button></form><form method="post" action="/act"><input type="hidden" name="action" value="widen-reviewing"><input type="hidden" name="change" value="feature"><input type="hidden" name="back" value="/change?id=feature"><button data-key="!v">Request review by owners</button></form>
        </section>
        </body>
        </html>
    "#]].assert_eq(body.split_once("</main>\n").unwrap().1);
}

#[test]
fn reviewing_widens_a_step_at_a_time() {
    let fixture = feature();
    let app = app(&fixture);
    expect!["303 /change?id=feature"].assert_eq(&submit(&app, "/change?id=feature", "Request review by owners", &[]));
    expect!["303 /change?id=feature"].assert_eq(&submit(&app, "/change?id=feature", "Request review by all", &[]));
    expect!["all"].assert_eq(&fixture.snapshot("feature").reviewing.to_string());
    assert!(!get(&app, "/change?id=feature").body().contains("Request review"));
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
        <div class="line" data-cursor><span class="heading">bottom</span><a class="edit" data-key="!t" href="/edit?change=bottom&amp;field=title">edit</a></div>
        <div class="line"><span class="label">Status:</span> open<a class="edit" data-key="!s" href="/edit?change=bottom&amp;field=status">edit</a></div>
        <div class="line"><span class="label">Owners:</span> alice@example.com, bob@example.com<a class="edit" data-key="!o" href="/edit?change=bottom&amp;field=owners">edit</a></div>
        <div class="line"><span class="label">Reviewing:</span> owners<a class="edit" href="/edit?change=bottom&amp;field=reviewing">edit</a></div>
        <div class="line"><span class="label">Parents:</span> <a class="change-id" href="/change?id=main">main</a><a class="edit" data-key="!p" href="/edit?change=bottom&amp;field=parents">edit</a></div>
        <div class="line prose">Says &lt;more&gt;.<a class="edit" data-key="!d" href="/edit?change=bottom&amp;field=description">edit</a></div>
    "#]].assert_eq(&editing(&app, "/change?id=bottom"));
    expect![[r#"
        <div class="line" data-cursor><span class="heading">bottom</span><a class="edit" data-key="!t" href="/edit?change=bottom&amp;field=title">edit</a></div>
        <div class="line"><span class="label">Status:</span> open<a class="edit" data-key="!s" href="/edit?change=bottom&amp;field=status">edit</a></div>
        <div class="line"><span class="label">Owners:</span> alice@example.com, bob@example.com<a class="edit" data-key="!o" href="/edit?change=bottom&amp;field=owners">edit</a></div>
        <div class="line"><span class="label">Reviewing:</span> owners<a class="edit" href="/edit?change=bottom&amp;field=reviewing">edit</a></div>
        <div class="line"><span class="label">Parents:</span> <a class="change-id" href="/change?id=main">main</a><a class="edit" data-key="!p" href="/edit?change=bottom&amp;field=parents">edit</a></div>
        <div class="editing"><form method="post" action="/act"><input type="hidden" name="action" value="set-description"><input type="hidden" name="change" value="bottom"><textarea name="description" rows="8" cols="100" autofocus>Says &lt;more&gt;.</textarea><input type="hidden" name="back" value="/change?id=bottom"><button>Save</button></form> <a href="/change?id=bottom">Cancel</a></div>
    "#]].assert_eq(&editing(&app, "/edit?change=bottom&field=description"));
    expect![[r#"
        <div class="editing"><form method="post" action="/act"><input type="hidden" name="action" value="set-title"><input type="hidden" name="change" value="bottom"><input name="title" value="bottom" size="80" autofocus><input type="hidden" name="back" value="/change?id=bottom"><button>Save</button></form> <a href="/change?id=bottom">Cancel</a></div>
        <div class="line"><span class="label">Status:</span> open<a class="edit" data-key="!s" href="/edit?change=bottom&amp;field=status">edit</a></div>
        <div class="line"><span class="label">Owners:</span> alice@example.com, bob@example.com<a class="edit" data-key="!o" href="/edit?change=bottom&amp;field=owners">edit</a></div>
        <div class="line"><span class="label">Reviewing:</span> owners<a class="edit" href="/edit?change=bottom&amp;field=reviewing">edit</a></div>
        <div class="line"><span class="label">Parents:</span> <a class="change-id" href="/change?id=main">main</a><a class="edit" data-key="!p" href="/edit?change=bottom&amp;field=parents">edit</a></div>
        <div class="line prose">Says &lt;more&gt;.<a class="edit" data-key="!d" href="/edit?change=bottom&amp;field=description">edit</a></div>
    "#]].assert_eq(&editing(&app, "/edit?change=bottom&field=title"));
}

#[test]
fn status_reviewing_and_parents_are_changed_from_their_own_lines() {
    let fixture = stack();
    let app = app(&fixture);
    let edit = |field: &str| format!("/edit?change=top&field={field}");
    let forms = |field: &str| {
        let lines = editing(&app, &edit(field));
        let form = lines.lines().find(|line| line.contains("class=\"editing\"")).unwrap().to_owned();
        let shown = form.replace("<button", "\n<button").replace("<select", "\n<select").replace("<a ", "\n<a ");
        shown
            .lines()
            .filter(|line| !line.starts_with("<div"))
            .map(|line| line.split("</").next().unwrap())
            .collect::<Vec<_>>()
            .join("\n")
    };
    expect![[r#"
        <button>Archive
        <button>Make permanent
        <a href="/change?id=top">Cancel"#]]
    .assert_eq(&forms("status"));
    expect![[r#"
        <select name="reviewing" autofocus><option selected>none
        <button>Save
        <a href="/change?id=top">Cancel"#]]
    .assert_eq(&forms("reviewing"));
    expect![[r#"
        <button>Remove bottom
        <select name="parent" autofocus><option selected>behind
        <button>Add parent
        <a href="/change?id=top">Cancel"#]]
    .assert_eq(&forms("parents"));
    // What a press comes to, pressed again past any safeguard that refuses it.
    let done = |field: &str, label: &str, typed: &[(&str, &str)]| {
        let mut response = post(&app, &form(get(&app, &edit(field)).body(), label, typed));
        let refused = response.status() == 409;
        if refused {
            response = post(&app, &form(response.body(), "Proceed anyway", &[]));
        }
        let notice = response.headers()[SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
        format!("{}{} {notice}", if refused { "refused, then " } else { "" }, response.status().as_u16())
    };
    expect!["303 cabaret_notice=top+reviewing%3A+owners"].assert_eq(&done(
        "reviewing",
        "Save",
        &[("reviewing", "owners")],
    ));
    expect!["refused, then 303 cabaret_notice=added+behind+as+a+parent+of+top"].assert_eq(&done(
        "parents",
        "Add parent",
        &[],
    ));
    expect!["303 cabaret_notice=removed+bottom+as+a+parent+of+top"].assert_eq(&done("parents", "Remove bottom", &[]));
    expect!["refused, then 303 cabaret_notice=top+is+now+permanent"].assert_eq(&done("status", "Make permanent", &[]));
    expect!["refused, then 303 cabaret_notice=archived+top"].assert_eq(&done("status", "Archive", &[]));
    expect![[r#"
        <button>Unarchive
        <a href="/change?id=top">Cancel"#]]
    .assert_eq(&forms("status"));
    expect!["303 cabaret_notice=unarchived+top"].assert_eq(&done("status", "Unarchive", &[]));
}

#[test]
fn title_and_description_are_set_and_cleared() {
    let fixture = feature();
    let app = app(&fixture);
    submit(&app, "/edit?change=feature&field=title", "Save", &[("title", "A <better> title")]);
    submit(&app, "/edit?change=feature&field=description", "Save", &[("description", "Two\r\nlines & more.")]);
    let snapshot = fixture.snapshot("feature");
    expect![[r#"(Some("A <better> title"), Some("Two\nlines & more."))"#]]
        .assert_eq(&format!("{:?}", (snapshot.title, snapshot.description)));
    // What was set is what the forms then hold, so saving one untouched changes nothing.
    let head = fixture.log_head("feature");
    submit(&app, "/edit?change=feature&field=title", "Save", &[]);
    submit(&app, "/edit?change=feature&field=description", "Save", &[]);
    assert_eq!(fixture.log_head("feature"), head);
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
    let typed = [("owners", "alice@example.com, bob@example.com github:carol")];
    expect!["303 /change?id=feature"].assert_eq(&submit(&app, "/edit?change=feature&field=owners", "Save", &typed));
    expect!["alice@example.com bob@example.com github:carol"].assert_eq(&owners());
    let refused = post(
        &app,
        &form(get(&app, "/edit?change=feature&field=owners").body(), "Save", &[("owners", "alice@example.com")]),
    );
    assert_eq!(refused.status(), 409);
    assert!(refused.body().contains("bob@example.com, github:carol would no longer own it"), "{}", refused.body());
    assert_eq!(post(&app, &form(refused.body(), "Proceed anyway", &[])).status(), 303);
    expect!["alice@example.com"].assert_eq(&owners());
}

#[test]
fn only_this_sites_own_forms_are_taken() {
    let fixture = feature();
    let app = app(&fixture);
    let body = form(get(&app, "/change?id=feature").body(), "Request review by owners", &[]);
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
    let (change, back) = (id("team/feature"), View::Page(Route::Files { view: DiffView::Review, change: id("x") }));
    let tip = "1234567890123456789012345678901234567890".parse().unwrap();
    let actions = [
        Action::Mark {
            change: change.clone(),
            tip,
            paths: nebts!["a b.rs".parse().unwrap(), "c&d.rs".parse().unwrap()],
        },
        Action::Endorse { change: change.clone() },
        Action::Unendorse { change: change.clone() },
        Action::WidenReviewing { change: change.clone() },
        Action::Rebase { change: change.clone() },
        Action::Land { change: change.clone() },
        Action::SetReviewing { change: change.clone(), reviewing: Reviewing::All },
        Action::Archive { change: change.clone() },
        Action::Unarchive { change: change.clone() },
        Action::SetPermanent { change: change.clone(), permanent: true },
        Action::AddParent { change: change.clone(), parent: id("main") },
        Action::RemoveParent { change: change.clone(), parent: id("main") },
        Action::SetOwners { change: change.clone(), owners: BTreeSet::from([alice(), bob()]) },
        Action::SetOwners { change: change.clone(), owners: BTreeSet::new() },
        Action::SetTitle { change: change.clone(), title: Some("Title".into()) },
        Action::SetTitle { change: change.clone(), title: None },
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
    let rebased = post(&app, &form(get(&app, "/change?id=behind").body(), "Rebase onto bottom", &[]));
    expect![[r#"
        (
            303,
            "/change?id=behind",
            "cabaret_notice=rebased+behind+onto+bottom; Path=/; Max-Age=60; HttpOnly; SameSite=Lax",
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
                "cabaret_notice=landed+solo+into+main; Path=/; Max-Age=60; HttpOnly; SameSite=Lax",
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
    let done = post(&app, &form(get(&app, "/files?change=feature&view=review").body(), "mark reviewed", &[]));
    let left = done.headers()[SET_COOKIE].to_str().unwrap().split_once(';').unwrap().0.to_owned();
    expect!["cabaret_notice=marked+one.txt+of+feature+reviewed"].assert_eq(&left);
    let back = app.respond(&request(Method::GET, location(&done)).header(COOKIE, &left).body(String::new()).unwrap());
    let said: Vec<&str> = back.body().lines().filter(|line| line.contains("class=\"notice\"")).collect();
    expect![[r#"
        [
            "<p class=\"notice\" role=\"status\">marked one.txt of feature reviewed</p>",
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
    submit(&app, "/change?id=feature", "Request review by owners", &[]);
    assert!(woken.try_recv().is_ok());
}
