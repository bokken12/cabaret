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
    fn request(&mut self, app: &App, method: Method, url: &str) -> Response<String> {
        let cookies = self.0.iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>().join("; ");
        let response = app.respond(&request(method, url).header(COOKIE, cookies).body(String::new()).unwrap());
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

    fn get(&mut self, app: &App, url: &str) -> Response<String> { self.request(app, Method::GET, url) }

    /// Open `url` and sign in as `login` when sent to, returning where that leads back to.
    fn sign_in(&mut self, app: &App, url: &str, login: &str) -> String {
        let sent = self.get(app, url);
        assert_eq!(sent.status(), 303);
        let (_, state) = location(&sent).unwrap().split_once("&state=").unwrap();
        let back = self.get(app, &format!("/sign-in?code=code-of-{login}&state={state}"));
        assert_eq!(back.status(), 303, "{}", back.body());
        location(&back).unwrap().to_owned()
    }

    fn viewer(&mut self, app: &App, url: &str) -> String {
        let body = self.get(app, url).into_body();
        body.lines().find(|line| line.starts_with("<header>")).unwrap().to_owned()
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
fn stranger_is_sent_to_github_and_back_to_where_they_were_headed() {
    let fixture = two_owners();
    let app = signing_in(&fixture);
    let mut browser = Browser::default();
    let sent = browser.get(&app, "/change?id=danas");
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
    expect![[r#"<header><a href="/">Cabaret</a> <span class="muted">github:dana</span> <form method="post" action="/sign-out"><button>Sign out</button></form></header>"#]]
        .assert_eq(&browser.viewer(&app, "/"));
}

#[test]
fn each_viewer_sees_their_own_home_and_writes_as_themselves() {
    let fixture = two_owners();
    let app = signing_in(&fixture);
    let (mut dana, mut erin) = (Browser::default(), Browser::default());
    assert_eq!(dana.sign_in(&app, "/home?section=owned", "dana"), "/home?section=owned");
    assert_eq!(erin.sign_in(&app, "/", "erin"), "/");
    let owned = |browser: &mut Browser| {
        let body = browser.get(&app, "/home?section=owned").into_body();
        body.lines().filter(|line| line.contains("href=\"/change")).map(str::to_owned).collect::<Vec<_>>().join("\n")
    };
    expect![[r#"<div class="line"><a href="/change?id=danas">○   <span class="change-id">danas</span>  <span class="accent">add code</span></a></div>"#]]
        .assert_eq(&owned(&mut dana));
    expect![""].assert_eq(&owned(&mut erin));

    let cookies = format!("cabaret_session={}", erin.0[0].1);
    let post = |body: &str| {
        let request = Request::post("/act").header(HOST, "cabaret.example").header(COOKIE, &cookies);
        app.respond(&request.body(body.to_owned()).unwrap())
    };
    let refused = post("action=widen-reviewing&change=danas&back=%2F");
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
<<<<<<< server-keys
    let failure = |response: Response| {
        let line = response.body.lines().find(|line| line.starts_with("<div class=\"line\"")).unwrap().to_owned();
        format!("{} {line}", response.status)
||||||| base
    let failure = |response: Response| {
        let line = response.body.lines().find(|line| line.starts_with("<div class=\"line\">")).unwrap().to_owned();
        format!("{} {line}", response.status)
=======
    let failure = |response: Response<String>| {
        let line = response.body().lines().find(|line| line.starts_with("<div class=\"line\">")).unwrap();
        format!("{} {line}", response.status().as_u16())
>>>>>>> server-auth
    };
    expect![[r#"400 <div class="line" data-cursor><span class="muted">that sign-in did not start in this browser; open Cabaret again to start one</span></div>"#]]
        .assert_eq(&failure(browser.get(&app, "/sign-in?code=code-of-dana&state=guessed")));
<<<<<<< server-keys
    let sent = browser.get(&app, "/").location.unwrap();
    let (_, state) = sent.split_once("&state=").unwrap();
    expect![[r#"400 <div class="line" data-cursor><span class="muted">that sign-in did not start in this browser; open Cabaret again to start one</span></div>"#]]
||||||| base
    let sent = browser.get(&app, "/").location.unwrap();
    let (_, state) = sent.split_once("&state=").unwrap();
    expect![[r#"400 <div class="line"><span class="muted">that sign-in did not start in this browser; open Cabaret again to start one</span></div>"#]]
=======
    let sent = browser.get(&app, "/");
    let (_, state) = location(&sent).unwrap().split_once("&state=").unwrap();
    expect![[r#"400 <div class="line"><span class="muted">that sign-in did not start in this browser; open Cabaret again to start one</span></div>"#]]
>>>>>>> server-auth
        .assert_eq(&failure(Browser::default().get(&app, &format!("/sign-in?code=code-of-dana&state={state}"))));
    expect![[r#"400 <div class="line" data-cursor><span class="muted">GitHub refused the sign-in: The code is wrong.</span></div>"#]]
    .assert_eq(&failure(browser.get(&app, &format!("/sign-in?code=wrong&state={state}"))));
    assert_eq!(browser.get(&app, "/sign-in?code=code-of-dana").status(), 400);
    assert_eq!(browser.get(&app, "/favicon.ico").status(), 404);
    // Still a stranger, to pages and to actions.
    assert_eq!(browser.get(&app, "/").status(), 303);
    assert_eq!(browser.request(&app, Method::POST, "/act").status(), 401);
    let guessing = Request::get("/").header(HOST, "cabaret.example").header(COOKIE, "cabaret_session=guessed");
    assert!(location(&app.respond(&guessing.body(String::new()).unwrap())).is_some());
}

#[test]
fn sign_ins_started_side_by_side_each_end_where_they_were_headed() {
    let fixture = two_owners();
    let app = signing_in(&fixture);
    let mut browser = Browser::default();
    let state = |sent: Response<String>| location(&sent).unwrap().split_once("&state=").unwrap().1.to_owned();
    let (home, change) = (state(browser.get(&app, "/")), state(browser.get(&app, "/change?id=danas")));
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
    let out = browser.request(&app, Method::POST, "/sign-out");
    assert_eq!((out.status().as_u16(), location(&out)), (303, Some("/")));
    assert_eq!(browser.0, []);
    // The key it held is no longer one, whoever still holds it.
    browser.0 = held;
    assert!(location(&browser.get(&app, "/")).unwrap().contains("/login/oauth/authorize"));
}

#[test]
fn local_mode_needs_no_sign_in_and_offers_no_sign_out() {
    let fixture = two_owners();
    let app = app(&fixture);
    expect![[r#"<header><a href="/">Cabaret</a> <span class="muted">alice@example.com</span></header>"#]]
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
