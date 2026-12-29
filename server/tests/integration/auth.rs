//! Signing in with GitHub, against a stand-in for it served here.

use std::{sync::Arc, thread};

use cabaret_forge::github::OAuthApp;
use cabaret_lib::Identity;
use cabaret_server::{
    app::App,
    auth::{Auth, Sessions},
};
use expect_test::expect;
use http::{
    Method, Request, Response,
    header::{COOKIE, HOST, LOCATION, SET_COOKIE},
};

use super::{
    fixture::{Fixture, alice, id},
    pages::{app, request},
};

/// Where `response` redirects to, if anywhere.
fn location(response: &Response<String>) -> Option<&str> {
    response.headers().get(LOCATION).map(|location| location.to_str().unwrap())
}

/// Whether `response` is the page strangers are met with.
fn welcomed(response: &Response<String>) -> bool { response.body().contains("Sign in with GitHub") }

/// A stand-in for GitHub that grants the code `code-of-<login>` to `<login>`, and the server on
/// `fixture` that signs in through it.
fn signing_in(fixture: &Fixture) -> App {
    let github = Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
    let url = format!("http://{}", github.server_addr());
    thread::spawn(move || {
        for mut request in github.incoming_requests() {
            let mut body = String::new();
            request.as_reader().read_to_string(&mut body).unwrap();
            let header = |name: &'static str| {
                request.headers().iter().find(|header| header.field.equiv(name)).map(|header| header.value.to_string())
            };
            let answer = match request.url() {
                "/login/oauth/access_token" => {
                    assert!(
                        body.contains(r#""client_id":"id""#) && body.contains(r#""client_secret":"secret""#),
                        "{body}"
                    );
                    match body.split_once(r#""code":"code-of-"#) {
                        Some((_, rest)) => {
                            format!(r#"{{"access_token":"token-of-{}"}}"#, rest.split_once('"').unwrap().0)
                        }
                        None => {
                            r#"{"error":"bad_verification_code","error_description":"The code is wrong."}"#.to_owned()
                        }
                    }
                }
                "/user" => {
                    let token = header("Authorization").unwrap();
                    format!(r#"{{"login":"{}"}}"#, token.strip_prefix("Bearer token-of-").unwrap())
                }
                other => panic!("GitHub was asked for {other}"),
            };
            request.respond(tiny_http::Response::from_string(answer)).unwrap();
        }
    });
    let github = OAuthApp::at("id".to_owned(), "secret".to_owned(), url.clone(), url);
    App { auth: Auth::GitHub(Sessions::new(github)), ..app(fixture) }
}

/// A browser: the cookies it holds, sent with each request and replaced as answers set them.
#[derive(Default)]
struct Browser(Vec<(String, String)>);

impl Browser {
    fn request(&mut self, app: &App, method: Method, url: &str, body: &str) -> Response<String> {
        let cookies = self.0.iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>().join("; ");
        let response = app.respond(&request(method, url).header(COOKIE, cookies).body(body.to_owned()).unwrap());
        for cookie in response.headers().get_all(SET_COOKIE) {
            let cookie = cookie.to_str().unwrap();
            let (pair, attributes) = cookie.split_once("; ").unwrap();
            assert!(attributes.contains("HttpOnly") && attributes.contains("SameSite=Lax"), "{cookie}");
            let (name, value) = pair.split_once('=').unwrap();
            self.0.retain(|(held, _)| held != name);
            if !attributes.contains("Max-Age=0;") {
                assert!(!value.is_empty(), "{cookie}");
                self.0.push((name.to_owned(), value.to_owned()));
            }
        }
        response
    }

    fn get(&mut self, app: &App, url: &str) -> Response<String> { self.request(app, Method::GET, url, "") }

    fn post(&mut self, app: &App, url: &str, body: &str) -> Response<String> {
        self.request(app, Method::POST, url, body)
    }

    /// Open `url` and press the button there to sign in.
    fn press_sign_in(&mut self, app: &App, url: &str) -> Response<String> {
        let page = self.get(app, url).into_body();
        let (_, back) = page.split_once(r#"name="back" value=""#).unwrap();
        let back = back.split_once('"').unwrap().0.replace("&amp;", "&");
        let body: String = form_urlencoded::Serializer::new(String::new()).append_pair("back", &back).finish();
        self.post(app, "/sign-in", &body)
    }

    /// Open `url` and sign in there as `login`, returning where that leads back to.
    fn sign_in(&mut self, app: &App, url: &str, login: &str) -> String {
        let sent = self.press_sign_in(app, url);
        assert_eq!(sent.status(), 303);
        let (_, state) = location(&sent).unwrap().split_once("&state=").unwrap();
        let back = self.get(app, &format!("/sign-in?code=code-of-{login}&state={state}"));
        assert_eq!(back.status(), 303, "{}", back.body());
        location(&back).unwrap().to_owned()
    }

    fn viewer(&mut self, app: &App, url: &str) -> String {
        let body = self.get(app, url).into_body();
        body.lines().find(|line| line.starts_with("<header class=\"frame\">")).unwrap().to_owned()
    }
}

/// `alices` and `danas`, each owned by whom it is named for.
fn two_owners() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("alices", "main", &alice());
    fixture.create("danas", "main", &Identity("github:dana".into()));
    fixture
}

#[test]
fn stranger_is_welcomed_then_sent_to_github_and_back_to_where_they_were_headed() {
    let fixture = two_owners();
    let app = signing_in(&fixture);
    let mut browser = Browser::default();
    let welcome = browser.get(&app, "/change?id=danas");
    assert_eq!((welcome.status().as_u16(), welcome.headers().get(SET_COOKIE)), (200, None));
    expect![[r#"
         class="page welcome">
        <h1>Cabaret</h1>
        <form class="primary" method="post" action="/sign-in"><input type="hidden" name="back" value="/change?id=danas"><button>Sign in with GitHub</button></form>
    "#]].assert_eq(welcome.body().split_once("<main").unwrap().1.split_once("</main>").unwrap().0);
    let sent = browser.press_sign_in(&app, "/change?id=danas");
    let authorize = location(&sent).unwrap();
    let (url, state) = authorize.split_once("&state=").unwrap();
    assert!(url.ends_with("/login/oauth/authorize?client_id=id"), "{url}");
    assert_eq!(state.len(), 64);
    expect![[r#"
        [
            "cabaret_signing_in_STATE=/change?id=danas; Path=/; Max-Age=600; HttpOnly; SameSite=Lax",
        ]
    "#]]
    .assert_debug_eq(
        &sent
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .map(|cookie| cookie.to_str().unwrap().replace(state, "STATE"))
            .collect::<Vec<_>>(),
    );
    let back = browser.get(&app, &format!("/sign-in?code=code-of-dana&state={state}"));
    assert_eq!((back.status().as_u16(), location(&back)), (303, Some("/change?id=danas")));
    expect![[r#"<header class="frame"><a href="/">Cabaret</a><a class="button" data-key="@" data-over href="/view-as?back=%2F" title="View as someone other than github:dana" aria-label="View as someone other than github:dana">github:dana</a> <form method="post" action="/sign-out"><button>Sign out</button></form></header>"#]]
        .assert_eq(&browser.viewer(&app, "/"));
}

#[test]
fn each_viewer_sees_their_own_home_and_writes_as_themselves() {
    let fixture = two_owners();
    let app = signing_in(&fixture);
    let (mut dana, mut erin) = (Browser::default(), Browser::default());
    assert_eq!(dana.sign_in(&app, "/home?section=outbox", "dana"), "/home?section=outbox");
    assert_eq!(erin.sign_in(&app, "/", "erin"), "/");
    let owned = |browser: &mut Browser| {
        let body = browser.get(&app, "/home?section=outbox").into_body();
        body.lines().filter(|line| line.contains("href=\"/change")).map(str::to_owned).collect::<Vec<_>>().join("\n")
    };
    expect![[r#"
        <li><details open><summary class="row context" data-row><a class="title" href="/change?id=main">main</a></summary>
        <li><div class="row" data-row><a class="title" href="/change?id=danas">danas</a><span class="detail"><span class="step">add code</span></span></div></li>"#]]
        .assert_eq(&owned(&mut dana));
    expect![""].assert_eq(&owned(&mut erin));

    let cookies = format!("cabaret_session={}", erin.0[0].1);
    let post = |body: &str| {
        let request = Request::post("/act").header(HOST, "cabaret.example").header(COOKIE, &cookies);
        app.respond(&request.body(body.to_owned()).unwrap())
    };
    let refused = post("action=set-reviewing&change=danas&reviewing=owners&back=%2F");
    assert_eq!(refused.status(), 409);
    assert!(refused.body().contains("you (github:erin) are not an owner (owners: github:dana)"), "{}", refused.body());
    assert_eq!(post("action=set-title&change=danas&title=Erin%27s+now&back=%2F").status(), 303);
    expect!["github:erin <github:erin>"].assert_eq(&fixture.author(fixture.log_head("danas")));
    assert_eq!(fixture.cabaret.title(&id("danas")).unwrap().as_deref(), Some("Erin's now"));
}

#[test]
fn sign_in_must_end_in_the_browser_that_started_it() {
    let fixture = two_owners();
    let app = signing_in(&fixture);
    let mut browser = Browser::default();
    let failure = |response: Response<String>| {
        let line = response.body().lines().find(|line| line.starts_with("<p class=\"empty\"")).unwrap();
        format!("{} {line}", response.status().as_u16())
    };
    expect![[
        r#"400 <p class="empty">that sign-in did not start in this browser; open Cabaret again to start one</p>"#
    ]]
    .assert_eq(&failure(browser.get(&app, "/sign-in?code=code-of-dana&state=guessed")));
    let sent = browser.press_sign_in(&app, "/");
    let (_, state) = location(&sent).unwrap().split_once("&state=").unwrap();
    expect![[
        r#"400 <p class="empty">that sign-in did not start in this browser; open Cabaret again to start one</p>"#
    ]]
    .assert_eq(&failure(Browser::default().get(&app, &format!("/sign-in?code=code-of-dana&state={state}"))));
    expect![[r#"400 <p class="empty">GitHub refused the sign-in: The code is wrong.</p>"#]]
        .assert_eq(&failure(browser.get(&app, &format!("/sign-in?code=wrong&state={state}"))));
    assert_eq!(browser.get(&app, "/sign-in?code=code-of-dana").status(), 400);
    assert_eq!(browser.get(&app, "/favicon.ico").status(), 404);
    // Still a stranger, to pages and to actions.
    assert!(welcomed(&browser.get(&app, "/")));
    assert!(welcomed(&browser.get(&app, "/exports")));
    assert_eq!(browser.post(&app, "/act", "").status(), 401);
    let guessing = Request::get("/").header(HOST, "cabaret.example").header(COOKIE, "cabaret_session=guessed");
    assert!(welcomed(&app.respond(&guessing.body(String::new()).unwrap())));
}

#[test]
fn only_this_sites_own_button_starts_a_sign_in() {
    let fixture = two_owners();
    let app = signing_in(&fixture);
    let status = |body: &str| Browser::default().post(&app, "/sign-in", body).status().as_u16();
    assert_eq!(status("back=https%3A%2F%2Fexample.com%2F"), 400);
    assert_eq!(status(""), 400);
    let elsewhere = request(Method::POST, "/sign-in").header("Sec-Fetch-Site", "cross-site");
    let elsewhere = app.respond(&elsewhere.body("back=%2F".to_owned()).unwrap());
    assert_eq!((elsewhere.status().as_u16(), elsewhere.headers().get(SET_COOKIE)), (403, None));
}

#[test]
fn sign_ins_started_side_by_side_each_end_where_they_were_headed() {
    let fixture = two_owners();
    let app = signing_in(&fixture);
    let mut browser = Browser::default();
    let state = |sent: Response<String>| location(&sent).unwrap().split_once("&state=").unwrap().1.to_owned();
    let (home, change) =
        (state(browser.press_sign_in(&app, "/")), state(browser.press_sign_in(&app, "/change?id=danas")));
    let mut back = |state: &str| {
        let back = browser.get(&app, &format!("/sign-in?code=code-of-dana&state={state}"));
        location(&back).unwrap().to_owned()
    };
    assert_eq!(back(&home), "/");
    assert_eq!(back(&change), "/change?id=danas");
}

#[test]
fn signing_out_makes_a_stranger_again() {
    let fixture = two_owners();
    let app = signing_in(&fixture);
    let mut browser = Browser::default();
    browser.sign_in(&app, "/", "dana");
    let held = browser.0.clone();
    let out = browser.post(&app, "/sign-out", "");
    assert_eq!((out.status().as_u16(), location(&out)), (303, Some("/")));
    assert_eq!(browser.0, []);
    // The key it held is no longer one, whoever still holds it.
    browser.0 = held;
    assert!(welcomed(&browser.get(&app, "/")));
}

#[test]
fn local_mode_needs_no_sign_in_and_offers_no_sign_out() {
    let fixture = two_owners();
    let app = app(&fixture);
    expect![[r#"<header class="frame"><a href="/">Cabaret</a><a class="button" data-key="@" data-over href="/view-as?back=%2F" title="View as someone other than alice@example.com" aria-label="View as someone other than alice@example.com">alice@example.com</a></header>"#]]
        .assert_eq(&Browser::default().viewer(&app, "/"));
    assert_eq!(Browser::default().get(&app, "/sign-in?code=x&state=y").status(), 404);
    let named =
        |host| app.respond(&Request::get("/").header(HOST, host).body(String::new()).unwrap()).status().as_u16();
    expect![[r#"
        [
            200,
            200,
            200,
            200,
            403,
            403,
        ]
    "#]]
    .assert_debug_eq(
        &["localhost:8137", "127.0.0.1:8137", "[::1]:8137", "10.0.0.7", "evil.example:8137", ""].map(named),
    );
}

#[test]
fn viewing_as_someone_else_shows_their_pages_and_changes_nothing() {
    let fixture = two_owners();
    let app = signing_in(&fixture);
    let mut dana = Browser::default();
    dana.sign_in(&app, "/", "dana");
    let choose = "/view-as?back=%2Fchange%3Fid%3Dalices";
    assert!(dana.viewer(&app, "/change?id=alices").contains(&format!("data-key=\"@\" data-over href=\"{choose}\"")));
    let chosen = dana.get(&app, choose).into_body();
    expect![[r#"
         class="page">
        <h1>View as someone else</h1>
        <p>See pages as they do. Nothing can be changed until you stop.</p>
        <div class="picker">
        <form method="post" action="/view-as"><input name="viewer" placeholder="email or github:login" aria-label="Email or GitHub account" autocomplete="off" required autofocus><input type="hidden" name="back" value="/change?id=alices"><button>View</button></form>
        <form method="post" action="/view-as"><button name="viewer" class="choice" value="alice@example.com">alice@example.com</button><input type="hidden" name="back" value="/change?id=alices"></form>
        </div>
        <a rel="up" href="/change?id=alices">Cancel</a>
    "#]].assert_eq(chosen.split_once("<main").unwrap().1.split_once("</main>").unwrap().0);

    let mut view_as = |viewer: &str| {
        let viewed = dana.post(&app, "/view-as", &format!("viewer={viewer}&back=%2Fchange%3Fid%3Dalices"));
        assert_eq!((viewed.status().as_u16(), location(&viewed)), (303, Some("/change?id=alices")));
        dana.viewer(&app, "/")
    };
    let titled = fixture.cabaret.title(&id("alices")).unwrap();
    let own = view_as("");
    expect![[r#"<header class="frame"><a href="/">Cabaret</a><a class="button blocked" data-key="@" data-over href="/view-as?back=%2F" title="View as someone other than alice@example.com" aria-label="View as someone other than alice@example.com">Viewing as alice@example.com</a><form method="post" action="/view-as"><input type="hidden" name="viewer" value=""><input type="hidden" name="back" value="/"><button>Stop viewing</button></form> <form method="post" action="/sign-out"><button>Sign out</button></form></header>"#]].assert_eq(&view_as("alice%40example.com"));
    // Naming yourself stops, as asking to does.
    assert_eq!(view_as("github%3Adana"), own);
    view_as("alice%40example.com");

    let outbox = dana.get(&app, "/home?section=outbox").into_body();
    assert!(outbox.contains(">alices</a>") && !outbox.contains(">danas</a>"), "{outbox}");
    let refused = dana.post(&app, "/act", "action=set-title&change=alices&title=Dana%27s&back=%2F");
    assert!(refused.body().contains("nothing can be changed while viewing as alice@example.com"), "{}", refused.body());
    assert_eq!(fixture.cabaret.title(&id("alices")).unwrap(), titled);

    // Whoever signs in next in this browser starts out as themselves.
    dana.post(&app, "/sign-out", "");
    assert_eq!(dana.0, []);
}

#[test]
fn only_this_sites_own_choice_of_viewer_is_taken() {
    let fixture = two_owners();
    let app = signing_in(&fixture);
    let mut browser = Browser::default();
    // A stranger signs in on the way to choosing, and ends up where they were.
    assert_eq!(browser.sign_in(&app, "/view-as?back=%2Fchange%3Fid%3Ddanas", "dana"), "/change?id=danas");
    let mut status = |body: &str| browser.post(&app, "/view-as", body).status().as_u16();
    assert_eq!(status("viewer=alice%40example.com&back=https%3A%2F%2Fexample.com%2F"), 400);
    assert_eq!(status("viewer=%3Calice%3E&back=%2F"), 400);
    assert_eq!(browser.get(&app, "/view-as?back=https%3A%2F%2Fexample.com%2F").status(), 404);
    let elsewhere = request(Method::POST, "/view-as")
        .header("Sec-Fetch-Site", "cross-site")
        .header(COOKIE, format!("cabaret_session={}", browser.0[0].1));
    let elsewhere = app.respond(&elsewhere.body("viewer=alice%40example.com&back=%2F".to_owned()).unwrap());
    assert_eq!((elsewhere.status().as_u16(), elsewhere.headers().get(SET_COOKIE)), (403, None));
}
