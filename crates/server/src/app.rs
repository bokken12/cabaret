//! What the server answers a request with, apart from how requests reach it.

use std::{sync::Arc, time::Duration};

use cabaret_api::{Answer, Failure};
use cabaret_lib::{Actor, Cabaret, Identity, Result};
use http::{
    HeaderMap, HeaderName, HeaderValue, Method, Request, Response, StatusCode,
    header::{CACHE_CONTROL, CONTENT_TYPE, COOKIE, HOST, LOCATION, ORIGIN, SET_COOKIE},
};

use crate::{
    auth::{self, Auth, Sessions, Visitor},
    exports::{self, Exports},
    sync::Schedule,
    ui::{self, Signing, Ui},
};

/// What every call is posted under, by name.
const API: &str = "/api/";

/// Whom a call is to be answered as, percent-encoded, where that is not who makes it.
const VIEWER: HeaderName = HeaderName::from_static("cabaret-viewer");

/// Which build of the UI is served, said with every answer to a call.
const BUILD: HeaderName = HeaderName::from_static("cabaret-build");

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

/// What the server says for itself, rather than the UI.
fn plain(status: StatusCode, text: &str) -> Response<String> {
    response(status, "text/plain; charset=utf-8", text.to_owned())
}

/// To `location`, fetched with a GET whatever was asked.
fn redirect(location: &str) -> Response<String> {
    let mut response = plain(StatusCode::SEE_OTHER, "");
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

/// The one value `encoded` holds, percent-encoded so that a header can.
fn decode(encoded: &str) -> Option<String> {
    let (value, _) = form_urlencoded::parse(encoded.as_bytes()).next()?;
    Some(value.into_owned())
}

fn encode(value: &str) -> String { form_urlencoded::byte_serialize(value.as_bytes()).collect() }

/// Where a stranger posts to be sent to GitHub, and where GitHub sends them back signed in: the
/// callback URL its OAuth app is given.
pub const SIGN_IN: &str = "/sign-in";
const SIGN_OUT: &str = "/sign-out";

/// How long someone may take to sign in with GitHub.
const SIGNING_IN: Duration = Duration::from_mins(10);

/// Somewhere on this site, and so safe to send a browser to.
struct Here(String);

impl Here {
    fn parse(place: &str) -> Option<Self> {
        // Browsers take `//` and `/\` to start the name of another site.
        let here = place.starts_with('/') && !place.starts_with("//") && !place.contains('\\');
        (here && place.bytes().all(|byte| byte.is_ascii_graphic())).then(|| Self(place.to_owned()))
    }

    /// Where the form posted as `body` to sign in is to end up.
    fn posted(body: &str) -> Option<Self> {
        let mut fields = form_urlencoded::parse(body.as_bytes());
        match (fields.next(), fields.next()) {
            (Some((name, back)), None) if name == "back" => Self::parse(&back),
            _ => None,
        }
    }
}

pub struct App {
    pub cabaret: Cabaret,
    pub schedule: Arc<Schedule>,
    pub exports: Arc<Exports>,
    pub auth: Auth,
    pub ui: Ui,
}

impl App {
    /// Answer `request`, whose body is a call's or a posted form.
    pub fn respond(&self, request: &Request<String>) -> Response<String> {
        let path = request.uri().path();
        if request.method() == Method::GET
            && let Some((content_type, body)) = self.ui.asset(path)
        {
            let mut response = response(StatusCode::OK, content_type, body.to_owned());
            if path.starts_with(ui::SPLIT_OFF) {
                let forever = HeaderValue::from_static("max-age=31536000, immutable");
                response.headers_mut().insert(CACHE_CONTROL, forever);
            }
            return response;
        }
        if request.method() == Method::POST && Provenance::of(request.headers()) == Provenance::Elsewhere {
            return plain(StatusCode::FORBIDDEN, "that was posted from another site");
        }
        let host = request.headers().get(HOST).and_then(|host| host.to_str().ok()).unwrap_or_default();
        match (self.auth.visitor(host, cookies(request)), request.method(), path) {
            (Visitor::Impostor, ..) => {
                plain(StatusCode::FORBIDDEN, "without sign-in, Cabaret answers only to localhost or an address")
            }
            (Visitor::Stranger(sessions) | Visitor::SignedIn(sessions, _), &Method::GET, SIGN_IN) => {
                Self::sign_in(sessions, request)
                    .unwrap_or_else(|error| plain(StatusCode::BAD_REQUEST, &format!("{error:?}")))
            }
            // A page opened before signing in elsewhere in the browser still has the button.
            (Visitor::Stranger(sessions) | Visitor::SignedIn(sessions, _), &Method::POST, SIGN_IN) => {
                match Here::posted(request.body()) {
                    None => plain(StatusCode::BAD_REQUEST, "no form here posts that"),
                    Some(Here(back)) => {
                        let state = auth::secret();
                        let signing_in = auth::set_cookie(&auth::signing_in(&state), &encode(&back), SIGNING_IN);
                        with_cookie(redirect(&sessions.app.authorize_url(&state)), &signing_in)
                    }
                }
            }
            (Visitor::SignedIn(sessions, _), &Method::POST, SIGN_OUT) => {
                with_cookie(redirect("/"), &sessions.sign_out(cookies(request)))
            }
            (Visitor::Stranger(_), &Method::GET, _) if path == exports::PATH || Ui::has_page(path) => {
                response(StatusCode::OK, HTML, self.ui.document(Some(Signing::In)))
            }
            (Visitor::Stranger(_), &Method::GET, _) => plain(StatusCode::NOT_FOUND, "no such page"),
            (Visitor::Stranger(_), ..) => plain(StatusCode::UNAUTHORIZED, "sign in first"),
            (Visitor::Local, ..) => self.visit(Actor::Committer, None, request),
            (Visitor::SignedIn(_, identity), ..) => {
                self.visit(Actor::Authenticated(identity), Some(Signing::Out), request)
            }
        }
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
        let Here(back) = decode(back).and_then(|back| Here::parse(&back)).unwrap_or_else(|| Here("/".to_owned()));
        Ok(with_cookie(with_cookie(redirect(&back), &session), &auth::set_cookie(&signing_in, "", Duration::ZERO)))
    }

    /// Answer `request` as made by `visitor`, who can do `signing`.
    fn visit(&self, visitor: Actor, signing: Option<Signing>, request: &Request<String>) -> Response<String> {
        let path = request.uri().path();
        if let Some(name) = path.strip_prefix(API) {
            let mut response = self.call(name, visitor, request);
            response.headers_mut().insert(BUILD, header(&self.ui.build));
            return response;
        }
        match (request.method(), path) {
            (&Method::GET, exports::PATH) => match self.cabaret.forge_exports() {
                Ok(pending) => plain(StatusCode::OK, &self.exports.page(&self.schedule.status(), &pending)),
                Err(error) => plain(StatusCode::INTERNAL_SERVER_ERROR, &format!("{error:?}")),
            },
            (&Method::GET, _) if Ui::has_page(path) => response(StatusCode::OK, HTML, self.ui.document(signing)),
            (&Method::GET, _) => plain(StatusCode::NOT_FOUND, "no such page"),
            (method, _) => plain(StatusCode::METHOD_NOT_ALLOWED, &format!("nothing here takes a {method}")),
        }
    }

    /// Answer the call `name`, having asked for a sync if it wrote, so that others soon see what.
    fn call(&self, name: &str, visitor: Actor, request: &Request<String>) -> Response<String> {
        if request.method() != Method::POST {
            return plain(StatusCode::METHOD_NOT_ALLOWED, "calls are posted");
        }
        let actor = match request.headers().get(VIEWER) {
            None => visitor,
            Some(viewer) => {
                match viewer.to_str().ok().and_then(decode).and_then(|viewer| viewer.parse::<Identity>().ok()) {
                    Some(viewer) => Actor::Viewer(viewer),
                    None => return plain(StatusCode::BAD_REQUEST, "nobody goes by that to view as"),
                }
            }
        };
        match cabaret_api::answer(&self.cabaret.acting_as(actor), name, request.body()) {
            Ok(Answer { json, wrote }) => {
                if wrote {
                    self.schedule.hasten();
                }
                response(StatusCode::OK, "application/json", json)
            }
            Err(Failure::Malformed(why)) => plain(StatusCode::BAD_REQUEST, &why),
            Err(Failure::Failed(error)) => plain(StatusCode::INTERNAL_SERVER_ERROR, &format!("{error:?}")),
        }
    }
}
