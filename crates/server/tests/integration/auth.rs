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
    site::{app, request, versionless},
};

/// Where `response` redirects to, if anywhere.
fn location(response: &Response<String>) -> Option<&str> {
    response.headers().get(LOCATION).map(|location| location.to_str().unwrap())
}

/// Whether `response` has the UI offer strangers to sign in.
fn welcomed(response: &Response<String>) -> bool { response.body().contains(r#"data-signing="in""#) }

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
        assert!(welcomed(&self.get(app, url)));
        let body: String = form_urlencoded::Serializer::new(String::new()).append_pair("back", url).finish();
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
    let sent = browser.press_sign_in(&app, "/changes/danas?land=1");
    let authorize = location(&sent).unwrap();
    let (url, state) = authorize.split_once("&state=").unwrap();
    assert!(url.ends_with("/login/oauth/authorize?client_id=id"), "{url}");
    assert_eq!(state.len(), 64);
    expect![[r#"
        [
            "cabaret_signing_in_STATE=%2Fchanges%2Fdanas%3Fland%3D1; Path=/; Max-Age=600; HttpOnly; SameSite=Lax",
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
    assert_eq!((back.status().as_u16(), location(&back)), (303, Some("/changes/danas?land=1")));
    assert!(browser.get(&app, "/").body().contains(r#"data-signing="out""#));
}

#[test]
fn everyone_asks_and_writes_as_themselves() {
    let fixture = two_owners();
    let app = signing_in(&fixture);
    let (mut dana, mut erin) = (Browser::default(), Browser::default());
    assert_eq!(dana.sign_in(&app, "/", "dana"), "/");
    assert_eq!(erin.sign_in(&app, "/", "erin"), "/");
    let concerns = |browser: &mut Browser| {
        let body = versionless(browser.post(&app, "/api/concerns", "{}").body());
        body.replace("},{\"change\"", "},\n{\"change\"")
    };
    expect![[r#"
        {"viewer":"github:dana","version":"<version>","trunk":"main","changes":[{"change":"danas","land":null,"title":"danas","archived":false,"owners":["github:dana"],"parents":["main"],"task":{"what":{"kind":"nextStep"},"urgency":"chore"},"shepherding":{"nextStep":{"kind":"addCode"}},"asking":0,"awaited":0,"workspace":null},
        {"change":"main","land":null,"title":null,"archived":false,"owners":[],"parents":[],"task":null,"shepherding":null,"asking":0,"awaited":0,"workspace":null}]}"#]].assert_eq(&concerns(&mut dana));
    expect![[r#"{"viewer":"github:erin","version":"<version>","trunk":"main","changes":[]}"#]]
        .assert_eq(&concerns(&mut erin));

    let mut perform = |action: &str| {
        let response = erin.post(&app, "/api/perform", &format!(r#"{{"action":{action},"allow":[]}}"#));
        format!("{} {}\n", response.status().as_u16(), response.body())
    };
    let done = perform(r#"{"kind":"setReviewing","change":"danas","reviewing":"owners"}"#)
        + &perform(r#"{"kind":"setTitle","change":"danas","title":"Erin's now"}"#);
    expect![[r#"
        200 {"kind":"refused","safeguards":[{"kind":"non-owner","you":"github:erin","owners":["github:dana"]}]}
        200 {"kind":"done","report":"set the title of “danas”","created":null,"complete":true,"idle":null}
    "#]]
    .assert_eq(&done);
    expect!["github:erin <github:erin>"].assert_eq(&fixture.author(fixture.log_head("danas")));
    assert_eq!(fixture.cabaret.title(&id("danas")).unwrap().as_deref(), Some("Erin's now"));
}

#[test]
fn sign_in_must_end_in_the_browser_that_started_it() {
    let fixture = two_owners();
    let app = signing_in(&fixture);
    let mut browser = Browser::default();
    let failure = |response: Response<String>| format!("{} {}", response.status().as_u16(), response.body().trim_end());
    expect!["400 that sign-in did not start in this browser; open Cabaret again to start one"]
        .assert_eq(&failure(browser.get(&app, "/sign-in?code=code-of-dana&state=guessed")));
    let sent = browser.press_sign_in(&app, "/");
    let (_, state) = location(&sent).unwrap().split_once("&state=").unwrap();
    expect!["400 that sign-in did not start in this browser; open Cabaret again to start one"]
        .assert_eq(&failure(Browser::default().get(&app, &format!("/sign-in?code=code-of-dana&state={state}"))));
    expect!["400 GitHub refused the sign-in: The code is wrong."]
        .assert_eq(&failure(browser.get(&app, &format!("/sign-in?code=wrong&state={state}"))));
    assert_eq!(browser.get(&app, "/sign-in?code=code-of-dana").status(), 400);
    assert_eq!(browser.get(&app, "/favicon.ico").status(), 404);
    // Still a stranger, to pages and to actions.
    assert!(welcomed(&browser.get(&app, "/")));
    assert!(welcomed(&browser.get(&app, "/exports")));
    assert_eq!(browser.post(&app, "/api/concerns", "{}").status(), 401);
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
    for elsewhere in ["%2F%2Fexample.com", "%2F%5Cexample.com", "example.com", "%2F%0D%0ASet-Cookie%3A+a"] {
        assert_eq!(status(&format!("back={elsewhere}")), 400, "{elsewhere}");
    }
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
        (state(browser.press_sign_in(&app, "/")), state(browser.press_sign_in(&app, "/changes/danas?land=1")));
    let mut back = |state: &str| {
        let back = browser.get(&app, &format!("/sign-in?code=code-of-dana&state={state}"));
        location(&back).unwrap().to_owned()
    };
    assert_eq!(back(&home), "/");
    assert_eq!(back(&change), "/changes/danas?land=1");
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
    assert!(!Browser::default().get(&app, "/").body().contains("data-signing"));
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
