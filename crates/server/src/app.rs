//! What the server answers a request with, apart from how requests reach it.

use std::{sync::Arc, time::Duration};

use cabaret_api::{Answer, Failure};
use cabaret_html::{
    KEYS, STYLE,
    action::{self, Submission},
    ask,
    command::Host,
    markup, render,
    sequence::{self, End, Ran, Sequence},
    view::View,
};
use cabaret_lib::{Actor, Cabaret, Error, HomeSection, Result, Route, safeguard::SafeguardKind};
use http::{
    HeaderMap, HeaderName, HeaderValue, Method, Request, Response, StatusCode,
    header::{CACHE_CONTROL, CONTENT_TYPE, COOKIE, HOST, LOCATION, ORIGIN, SET_COOKIE},
};

use crate::{
    auth::{self, Auth, Sessions, Visitor},
    document,
    exports::{self, Exports},
    sync::Schedule,
    ui::{self, Ui},
    viewing, welcome,
};

/// What every call is posted under, by name.
const API: &str = "/api/";

const HTML: &str = "text/html; charset=utf-8";

const SEC_FETCH_SITE: HeaderName = HeaderName::from_static("sec-fetch-site");

/// Where a request was made from, as the browser says. A form posted from another site would
/// act as whoever it tricked into posting it, so only this site's own are taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provenance {
    /// This site's own pages, or something that is no browser.
    Here,
    Elsewhere,
}

impl Provenance {
    /// From the `Sec-Fetch-Site`, `Origin` and `Host` headers. Browsers send the first with every
    /// request, and those too old to send the second with any form posted across sites.
    pub fn of(headers: &HeaderMap) -> Self {
        // One that is not text reads as empty, which is nowhere here.
        let header = |name: HeaderName| headers.get(name).map(|value| value.to_str().unwrap_or_default());
        let here = match (header(SEC_FETCH_SITE), header(ORIGIN)) {
            (Some(site), _) => site == "same-origin",
            (None, Some(origin)) => origin.split_once("://").map(|(_, authority)| authority) == header(HOST),
            (None, None) => true,
        };
        if here { Self::Here } else { Self::Elsewhere }
    }
}

pub fn response(status: StatusCode, content_type: &'static str, body: String) -> Response<String> {
    let mut response = Response::new(body);
    *response.status_mut() = status;
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    response
}

fn header(value: &str) -> HeaderValue { HeaderValue::try_from(value).expect("headers written here are ASCII") }

fn home() -> View { View::Page(Route::Home { section: HomeSection::Inbox }) }

/// To `location`, fetched with a GET whatever was asked.
fn redirect(location: &str) -> Response<String> {
    let mut response = response(StatusCode::SEE_OTHER, HTML, String::new());
    response.headers_mut().insert(LOCATION, header(location));
    response
}

/// `response`, also giving the browser the `Set-Cookie` header `cookie`.
fn with_cookie(mut response: Response<String>, cookie: &str) -> Response<String> {
    response.headers_mut().append(SET_COOKIE, header(cookie));
    response
}

/// The `Cookie` header of `request`, empty without one.
fn cookies(request: &Request<String>) -> &str {
    request.headers().get(COOKIE).and_then(|cookies| cookies.to_str().ok()).unwrap_or_default()
}

/// The cookie telling the next page what the action that led to it did.
const NOTICE: &str = "cabaret_notice";

/// How long a notice waits for the page it is to show on.
const NOTICE_LIFETIME: Duration = Duration::from_mins(1);

/// A `Set-Cookie` header leaving `text` for the next page to show.
fn leave_notice(text: &str) -> String {
    let value: String = form_urlencoded::byte_serialize(text.as_bytes()).collect();
    auth::set_cookie(NOTICE, &value, NOTICE_LIFETIME)
}

/// The notice left for the page `request` asks for.
fn notice(request: &Request<String>) -> Option<String> {
    let value = auth::cookie(cookies(request), NOTICE)?;
    let (text, _) = form_urlencoded::parse(value.as_bytes()).next()?;
    Some(text.into_owned())
}

/// Where a stranger posts to be sent to GitHub, and where GitHub sends them back signed in: the
/// callback URL its OAuth app is given.
pub const SIGN_IN: &str = "/sign-in";
const SIGN_OUT: &str = "/sign-out";

/// How long someone may take to sign in with GitHub.
const SIGNING_IN: Duration = Duration::from_mins(10);

pub struct App {
    pub cabaret: Cabaret,
    pub schedule: Arc<Schedule>,
    pub exports: Arc<Exports>,
    pub auth: Auth,
    pub ui: Option<Ui>,
}

impl App {
    /// Answer `request`, whose body is a posted form, still encoded.
    pub fn respond(&self, request: &Request<String>) -> Response<String> {
        let (path, query) = (request.uri().path(), request.uri().query().unwrap_or_default());
        let asset = |content_type, body: &str| response(StatusCode::OK, content_type, body.to_owned());
        match (request.method(), path) {
            (&Method::GET, "/style.css") => return asset("text/css; charset=utf-8", STYLE),
            (&Method::GET, "/keys.js") => return asset("text/javascript; charset=utf-8", KEYS),
            (&Method::GET, _) => {
                if let Some((content_type, body)) = self.ui.as_ref().and_then(|ui| ui.asset(path)) {
                    let mut response = asset(content_type, body);
                    if path.starts_with(ui::SPLIT_OFF) {
                        let forever = HeaderValue::from_static("max-age=31536000, immutable");
                        response.headers_mut().insert(CACHE_CONTROL, forever);
                    }
                    return response;
                }
            }
            _ => {}
        }
        let stranger = |status: StatusCode, text: &str| {
            let body = markup::message(text);
            response(status, HTML, document::document(status.as_str(), None, &self.schedule.status(), &body))
        };
        let host = request.headers().get(HOST).and_then(|host| host.to_str().ok()).unwrap_or_default();
        match (self.auth.visitor(host, cookies(request)), request.method(), path) {
            (Visitor::Impostor, ..) => {
                stranger(StatusCode::FORBIDDEN, "without sign-in, Cabaret answers only to localhost or an address")
            }
            (Visitor::Stranger(sessions) | Visitor::SignedIn(sessions, _), &Method::GET, SIGN_IN) => {
                Self::sign_in(sessions, request)
                    .unwrap_or_else(|error| stranger(StatusCode::BAD_REQUEST, &format!("{error:?}")))
            }
            // A page opened before signing in elsewhere in the browser still has the button.
            (Visitor::Stranger(sessions) | Visitor::SignedIn(sessions, _), &Method::POST, SIGN_IN) => {
                match (Provenance::of(request.headers()), welcome::parse(request.body())) {
                    (Provenance::Elsewhere, _) => {
                        stranger(StatusCode::FORBIDDEN, "that form was posted from another site")
                    }
                    (Provenance::Here, None) => stranger(StatusCode::BAD_REQUEST, "no form here posts that"),
                    (Provenance::Here, Some(back)) => {
                        let state = auth::secret();
                        let signing_in = auth::set_cookie(&auth::signing_in(&state), &back.href(), SIGNING_IN);
                        with_cookie(redirect(&sessions.app.authorize_url(&state)), &signing_in)
                    }
                }
            }
            (Visitor::SignedIn(sessions, _), &Method::POST, SIGN_OUT) => match Provenance::of(request.headers()) {
                Provenance::Here => {
                    let signed_out = with_cookie(redirect("/"), &sessions.sign_out(cookies(request)));
                    with_cookie(signed_out, &viewing::remember(None))
                }
                Provenance::Elsewhere => stranger(StatusCode::FORBIDDEN, "that form was posted from another site"),
            },
            (Visitor::Stranger(_), &Method::GET, _) => {
                let back = View::parse(path, query)
                    .or_else(|| viewing::back(path, query))
                    // No view leads back there.
                    .or_else(|| (path == exports::PATH).then(home))
                    // TODO(joel): lead back to the page itself, once signing in is the UI's.
                    .or_else(|| self.ui.as_ref().and_then(|ui| ui.page(path)).map(|_| home()));
                match back {
                    Some(back) => {
                        let body = welcome::page(&back);
                        let document = document::document("Sign in", None, &self.schedule.status(), &body);
                        response(StatusCode::OK, HTML, document)
                    }
                    None => stranger(StatusCode::NOT_FOUND, "no such page"),
                }
            }
            (Visitor::Stranger(_), ..) => stranger(StatusCode::UNAUTHORIZED, "sign in first"),
            (Visitor::Local, ..) => self.visit(Actor::Committer, false, request).respond(request),
            (Visitor::SignedIn(_, identity), ..) => {
                self.visit(Actor::Authenticated(identity), true, request).respond(request)
            }
        }
    }

    fn visit(&self, visitor: Actor, signs_out: bool, request: &Request<String>) -> Visit<'_> {
        let viewer = viewing::viewer(cookies(request));
        let viewing = viewer.is_some();
        let cabaret = self.cabaret.acting_as(viewer.map_or_else(|| visitor.clone(), Actor::Viewer));
        Visit { cabaret, visitor, viewing, app: self, signs_out }
    }

    /// GitHub sending someone back signed in: `state` must be what their browser was told to
    /// bring, or else the sign-in is one somebody else started and sent them the end of.
    fn sign_in(sessions: &Sessions, request: &Request<String>) -> Result<Response<String>> {
        let query = request.uri().query().unwrap_or_default();
        let params: Vec<(String, String)> = form_urlencoded::parse(query.as_bytes()).into_owned().collect();
        let param = |name: &str| params.iter().find(|(param, _)| param == name).map(|(_, value)| value.as_str());
        let signing_in = auth::signing_in(param("state").unwrap_or_default());
        let Some(back) = auth::cookie(cookies(request), &signing_in) else {
            Err("that sign-in did not start in this browser; open Cabaret again to start one")?
        };
        let session = sessions.sign_in(param("code").ok_or("GitHub sent back no code")?)?;
        let back = View::from_href(back).map_or_else(|| "/".to_owned(), |view| view.href());
        Ok(with_cookie(with_cookie(redirect(&back), &session), &auth::set_cookie(&signing_in, "", Duration::ZERO)))
    }
}

/// One request, as whoever made it.
struct Visit<'a> {
    /// Acting as them, or as whom they view as.
    cabaret: Cabaret,
    visitor: Actor,
    /// Whether they view as someone else.
    viewing: bool,
    app: &'a App,
    /// Whether they signed in, and so can sign out.
    signs_out: bool,
}

impl Visit<'_> {
    fn respond(&self, request: &Request<String>) -> Response<String> {
        let (path, query) = (request.uri().path(), request.uri().query().unwrap_or_default());
        if let Some(page) = self.app.ui.as_ref().and_then(|ui| ui.page(path))
            && request.method() == Method::GET
        {
            return response(StatusCode::OK, HTML, page.to_owned());
        }
        if let Some(name) = path.strip_prefix(API) {
            return self.call(name, request);
        }
        match (request.method(), path) {
            (&Method::GET, viewing::PATH) => match viewing::back(path, query) {
                Some(back) => match self.choose_viewer(&back) {
                    Ok(body) => response(StatusCode::OK, HTML, body),
                    Err(error) => self.message(StatusCode::INTERNAL_SERVER_ERROR, &format!("{error:?}")),
                },
                None => self.message(StatusCode::NOT_FOUND, "no such page"),
            },
            (&Method::GET, exports::PATH) => match self.exports() {
                Ok(body) => response(StatusCode::OK, HTML, body),
                Err(error) => self.message(StatusCode::INTERNAL_SERVER_ERROR, &format!("{error:?}")),
            },
            (&Method::POST, viewing::PATH) => {
                match (Provenance::of(request.headers()), viewing::Choice::parse(request.body())) {
                    (Provenance::Elsewhere, _) => {
                        self.message(StatusCode::FORBIDDEN, "that form was posted from another site")
                    }
                    (Provenance::Here, None) => self.message(StatusCode::BAD_REQUEST, "no form here posts that"),
                    (Provenance::Here, Some(choice)) => self.view_as(choice),
                }
            }
            (&Method::GET, _) => match View::parse(path, query) {
                Some(View::Ask(ask)) if let Ok(Some(settled)) = ask::settled(&self.cabaret, &ask) => {
                    redirect(&settled.href())
                }
                Some(view) => {
                    let notice = notice(request);
                    match (self.view(&view, notice.as_deref(), ""), notice) {
                        // Shown once: the page having it, the browser is told to forget it.
                        (Ok(body), Some(_)) => with_cookie(
                            response(StatusCode::OK, HTML, body),
                            &auth::set_cookie(NOTICE, "", Duration::ZERO),
                        ),
                        (Ok(body), None) => response(StatusCode::OK, HTML, body),
                        (Err(error), _) => self.message(StatusCode::INTERNAL_SERVER_ERROR, &format!("{error:?}")),
                    }
                }
                None => self.message(StatusCode::NOT_FOUND, "no such page"),
            },
            (&Method::POST, action::PATH) => {
                match (Provenance::of(request.headers()), Submission::parse(request.body())) {
                    (Provenance::Elsewhere, _) => {
                        self.message(StatusCode::FORBIDDEN, "that form was posted from another site")
                    }
                    (Provenance::Here, None) => self.message(StatusCode::BAD_REQUEST, "no form here posts that"),
                    (Provenance::Here, Some(submission)) => self.act(&submission),
                }
            }
            (&Method::POST, sequence::PATH) => {
                match (Provenance::of(request.headers()), Sequence::parse(request.body())) {
                    (Provenance::Elsewhere, _) => {
                        self.message(StatusCode::FORBIDDEN, "that form was posted from another site")
                    }
                    (Provenance::Here, None) => self.message(StatusCode::BAD_REQUEST, "no form here posts that"),
                    (Provenance::Here, Some(sequence)) => self.act_on_each(&sequence),
                }
            }
            (method, _) => self.message(StatusCode::METHOD_NOT_ALLOWED, &format!("nothing here takes a {method}")),
        }
    }

    /// Answer the call `name`, having asked for a sync if it wrote, so that others soon see what.
    fn call(&self, name: &str, request: &Request<String>) -> Response<String> {
        let plain = |status, text: String| response(status, "text/plain; charset=utf-8", text);
        if request.method() != Method::POST {
            return plain(StatusCode::METHOD_NOT_ALLOWED, "calls are posted".to_owned());
        }
        if Provenance::of(request.headers()) == Provenance::Elsewhere {
            return plain(StatusCode::FORBIDDEN, "that call was made from another site".to_owned());
        }
        match cabaret_api::answer(&self.cabaret, name, request.body()) {
            Ok(Answer { json, wrote }) => {
                if wrote {
                    self.app.schedule.hasten();
                }
                response(StatusCode::OK, "application/json", json)
            }
            Err(Failure::Malformed(why)) => plain(StatusCode::BAD_REQUEST, why),
            Err(Failure::Failed(error)) => plain(StatusCode::INTERNAL_SERVER_ERROR, format!("{error:?}")),
        }
    }

    /// The document of what syncing has exported, and has yet to.
    fn exports(&self) -> Result<String> {
        let App { cabaret, exports, .. } = self.app;
        self.document("Exports", &exports.page(&cabaret.forge_exports()?), &home())
    }

    /// The document to choose on whom to view as, leading back to `back`.
    fn choose_viewer(&self, back: &View) -> Result<String> {
        let mut people = self.cabaret.people()?;
        people.remove(&self.cabaret.identity()?);
        self.document("View as", &viewing::page(&people, back), back)
    }

    /// View as whom `choice` names from now on, which is nobody else when it names the visitor.
    fn view_as(&self, viewing::Choice { viewer, back }: viewing::Choice) -> Response<String> {
        let visitor = self.cabaret.acting_as(self.visitor.clone()).identity();
        let viewer = viewer.filter(|viewer| !visitor.is_ok_and(|visitor| visitor == *viewer));
        with_cookie(redirect(&back.href()), &viewing::remember(viewer.as_ref()))
    }

    /// Carry out `submission` and return to where it came from to say what was done, having
    /// asked for a sync so that others soon see what it wrote. Refused, it is offered again with what refused it
    /// allowed.
    fn act(&self, submission: &Submission) -> Response<String> {
        let Submission { action, allow, back } = submission;
        match action.perform(&self.cabaret, allow) {
            Ok(done) => {
                self.app.schedule.hasten();
                with_cookie(redirect(&action::next(&done, back).href()), &leave_notice(&done.report))
            }
            Err(Error::Refused(refused)) => {
                let allow = allow.iter().copied().chain(refused.iter().map(SafeguardKind::from)).collect();
                let again = Submission { action: action.clone(), allow, back: back.clone() };
                let why: Vec<String> = refused.iter().map(ToString::to_string).collect();
                match markup::refused(&self.cabaret, &why, &again).and_then(|asks| self.view(back, None, &asks)) {
                    Ok(body) => response(StatusCode::CONFLICT, HTML, body),
                    Err(error) => self.message(StatusCode::INTERNAL_SERVER_ERROR, &format!("{error:?}")),
                }
            }
            Err(error) => self.message(StatusCode::INTERNAL_SERVER_ERROR, &format!("{error:?}")),
        }
    }

    /// Carry out `sequence`, as [`Self::act`] does an action, saying how far it got.
    fn act_on_each(&self, sequence: &Sequence) -> Response<String> {
        let Ran { reports, end } = sequence.run(&self.cabaret);
        if !reports.is_empty() {
            self.app.schedule.hasten();
        }
        // A cookie holds only so much.
        let mut done = match &reports[..] {
            [first, second, third, _, rest @ ..] => format!("{first}; {second}; {third}; and {} more", rest.len() + 1),
            few => few.join("; "),
        };
        let ended = match end {
            End::Complete => Ok(None),
            End::Stopped { left } => {
                let left = left.iter().map(|change| self.cabaret.called(change)).collect::<Result<Vec<_>>>();
                left.map(|left| {
                    if !left.is_empty() {
                        done =
                            format!("{}; stopped before {}", reports.last().expect("one stopped it"), left.join(", "));
                    }
                    None
                })
            }
            End::Refused { action, why, again } => {
                let notice = Some(&*done).filter(|done| !done.is_empty());
                markup::refused_among(&self.cabaret, &action, &why, &again)
                    .and_then(|asks| self.view(&sequence.back, notice, &asks))
                    .map(Some)
            }
            End::Failed(error) => Err(error),
        };
        match ended {
            Ok(None) => with_cookie(redirect(&sequence.back.href()), &leave_notice(&done)),
            Ok(Some(refused)) => response(StatusCode::CONFLICT, HTML, refused),
            Err(error) => {
                let done = if done.is_empty() { done } else { format!("{done}; then ") };
                self.message(StatusCode::INTERNAL_SERVER_ERROR, &format!("{done}{error:?}"))
            }
        }
    }

    /// The document of `view`, under `notice` of what led to it and any dialog `over` it.
    fn view(&self, view: &View, notice: Option<&str>, over: &str) -> Result<String> {
        let mut body = notice.map_or_default(markup::notice);
        body.push_str(&render::page(&self.cabaret, view, Host::Browser)?);
        body.push_str(over);
        self.document(&view.title(&self.cabaret)?, &body, view)
    }

    /// A document whose controls lead back to `back`.
    fn document(&self, title: &str, body: &str, back: &View) -> Result<String> {
        let sign_out = match self.signs_out {
            true => format!(" <form method=\"post\" action=\"{SIGN_OUT}\"><button>Sign out</button></form>"),
            false => String::new(),
        };
        let viewer = viewing::viewed_by(&self.cabaret.identity()?, self.viewing, back) + &sign_out;
        Ok(document::document(title, Some(&viewer), &self.app.schedule.status(), body))
    }

    /// A page saying only `text`, which falls back to a bare one where even the viewer is unknown.
    fn message(&self, status: StatusCode, text: &str) -> Response<String> {
        let body = markup::message(text);
        let body = self.document(status.as_str(), &body, &home()).unwrap_or(body);
        response(status, HTML, body)
    }
}
