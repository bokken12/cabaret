//! What the server answers a request with, apart from how requests reach it.

use std::{collections::BTreeSet, sync::Arc, time::Duration};

use cabaret_lib::{
    Actor, Cabaret, ChangeIdRef, ChangeSnapshot, DiffView, Error, Identity, Page, Result, Route, Target,
    safeguard::SafeguardKind,
};
use nonempty_collections::NEBTreeSet;

use crate::{
    action::{self, Action, Submission},
    auth::{self, Auth, Sessions, Visitor},
    html,
    sync::Schedule,
    view::View,
};

const STYLE: &str = include_str!("style.css");
const KEYS: &str = include_str!("keys.js");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

pub struct Request<'a> {
    pub method: Method,
    pub path: &'a str,
    /// What follows the `?`, still encoded.
    pub query: &'a str,
    /// A posted form, still encoded.
    pub body: &'a str,
    pub from: Provenance,
    /// The `Host` and `Cookie` headers, each empty without one.
    pub host: &'a str,
    pub cookies: &'a str,
}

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
    pub fn new(fetch_site: Option<&str>, origin: Option<&str>, host: Option<&str>) -> Self {
        let here = match (fetch_site, origin) {
            (Some(site), _) => site == "same-origin",
            (None, Some(origin)) => origin.split_once("://").map(|(_, authority)| authority) == host,
            (None, None) => true,
        };
        if here { Self::Here } else { Self::Elsewhere }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    /// Where a redirect leads.
    pub location: Option<String>,
    /// `Set-Cookie` headers.
    pub cookies: Vec<String>,
    pub body: String,
}

impl Response {
    fn html(status: u16, body: String) -> Self {
        Self { status, content_type: "text/html; charset=utf-8", location: None, cookies: Vec::new(), body }
    }

    /// To `location`, fetched with a GET whatever was asked.
    fn redirect(location: String) -> Self { Self { location: Some(location), ..Self::html(303, String::new()) } }

    fn with_cookie(mut self, cookie: String) -> Self {
        self.cookies.push(cookie);
        self
    }
}

/// Where GitHub sends back whoever signed in there: the callback URL its OAuth app is given.
pub const SIGN_IN: &str = "/sign-in";
const SIGN_OUT: &str = "/sign-out";

/// How long someone may take to sign in with GitHub.
const SIGNING_IN: Duration = Duration::from_mins(10);

pub struct App {
    pub cabaret: Cabaret,
    pub schedule: Arc<Schedule>,
    pub auth: Auth,
}

impl App {
    pub fn respond(&self, request: &Request<'_>) -> Response {
        let asset = |content_type, body: &str| Response { content_type, ..Response::html(200, body.to_owned()) };
        match (request.method, request.path) {
            (Method::Get, "/style.css") => return asset("text/css; charset=utf-8", STYLE),
            (Method::Get, "/keys.js") => return asset("text/javascript; charset=utf-8", KEYS),
            _ => {}
        }
        let stranger = |status, text: &str| {
            let body = html::page(&Page::message(text), &|_| String::new());
            Response::html(status, html::document(&status.to_string(), None, None, &self.schedule.status(), &body))
        };
        match (self.auth.visitor(request.host, request.cookies), request.method, request.path) {
            (Visitor::Impostor, ..) => {
                stranger(403, "without sign-in, Cabaret answers only to localhost or an address")
            }
            (Visitor::Stranger(sessions) | Visitor::SignedIn(sessions, _), Method::Get, SIGN_IN) => {
                Self::sign_in(sessions, request).unwrap_or_else(|error| stranger(400, &format!("{error:?}")))
            }
            (Visitor::SignedIn(sessions, _), Method::Post, SIGN_OUT) => match request.from {
                Provenance::Here => Response::redirect("/".to_owned()).with_cookie(sessions.sign_out(request.cookies)),
                Provenance::Elsewhere => stranger(403, "that form was posted from another site"),
            },
            (Visitor::Stranger(sessions), Method::Get, path) => match View::parse(path, request.query) {
                Some(view) => {
                    let state = auth::secret();
                    Response::redirect(sessions.app.authorize_url(&state)).with_cookie(auth::set_cookie(
                        &auth::signing_in(&state),
                        &view.href(),
                        SIGNING_IN,
                    ))
                }
                None => stranger(404, "no such page"),
            },
            (Visitor::Stranger(_), Method::Post, _) => stranger(401, "sign in first"),
            (Visitor::Local, ..) => self.visit(Actor::Committer, false).respond(request),
            (Visitor::SignedIn(_, identity), ..) => self.visit(Actor::Authenticated(identity), true).respond(request),
        }
    }

    fn visit(&self, actor: Actor, signs_out: bool) -> Visit<'_> {
        Visit { cabaret: self.cabaret.acting_as(actor), schedule: &self.schedule, signs_out }
    }

    /// GitHub sending someone back signed in: `state` must be what their browser was told to
    /// bring, or else the sign-in is one somebody else started and sent them the end of.
    fn sign_in(sessions: &Sessions, request: &Request<'_>) -> Result<Response> {
        let params: Vec<(String, String)> = form_urlencoded::parse(request.query.as_bytes()).into_owned().collect();
        let param = |name: &str| params.iter().find(|(param, _)| param == name).map(|(_, value)| value.as_str());
        let signing_in = auth::signing_in(param("state").unwrap_or_default());
        let Some(back) = auth::cookie(request.cookies, &signing_in) else {
            Err("that sign-in did not start in this browser; open Cabaret again to start one")?
        };
        let session = sessions.sign_in(param("code").ok_or("GitHub sent back no code")?)?;
        let (path, query) = back.split_once('?').unwrap_or((back, ""));
        let back = View::parse(path, query).map_or_else(|| "/".to_owned(), |view| view.href());
        Ok(Response::redirect(back).with_cookie(session).with_cookie(auth::set_cookie(&signing_in, "", Duration::ZERO)))
    }
}

/// One request, as whoever made it.
struct Visit<'a> {
    /// Acting as them.
    cabaret: Cabaret,
    schedule: &'a Schedule,
    /// Whether they signed in, and so can sign out.
    signs_out: bool,
}

impl Visit<'_> {
    fn respond(&self, request: &Request<'_>) -> Response {
        match (request.method, request.path) {
            (Method::Get, path) => match View::parse(path, request.query) {
                Some(view) => match self.view(&view) {
                    Ok(body) => Response::html(200, body),
                    Err(error) => self.message(500, &format!("{error:?}")),
                },
                None => self.message(404, "no such page"),
            },
            (Method::Post, action::PATH) => match (request.from, Submission::parse(request.body)) {
                (Provenance::Elsewhere, _) => self.message(403, "that form was posted from another site"),
                (Provenance::Here, None) => self.message(400, "no form here posts that"),
                (Provenance::Here, Some(submission)) => self.act(&submission),
            },
            (Method::Post, _) => self.message(405, "nothing here takes a POST"),
        }
    }

    /// Carry out `submission` and return to where it came from, having asked for a sync so that
    /// others soon see what it wrote. Refused, it is offered again with what refused it allowed.
    fn act(&self, submission: &Submission) -> Response {
        let Submission { action, allow, back } = submission;
        match action.perform(&self.cabaret, allow) {
            Ok(()) => {
                self.schedule.hasten();
                Response::redirect(back.href())
            }
            Err(Error::Refused(refused)) => {
                let mut page = Page::message("Refused:");
                page.lines.extend(refused.iter().map(|safeguard| cabaret_lib::Line::plain(format!("  {safeguard}"))));
                let allow = allow.iter().copied().chain(refused.iter().map(SafeguardKind::from)).collect();
                let again = Submission { action: action.clone(), allow, back: back.clone() };
                let body = format!(
                    "{}<section class=\"actions\">{}<a href=\"{}\">Cancel</a></section>\n",
                    html::page(&page, &|_| String::new()),
                    html::button(&again, "Proceed anyway", None),
                    html::escape(&back.href()),
                );
                let body = self.document("Refused", Some(back), &body).unwrap_or(body);
                Response::html(409, body)
            }
            Err(error) => self.message(500, &format!("{error:?}")),
        }
    }

    fn view(&self, view: &View) -> Result<String> {
        // Read before the page, so that what a form marks reviewed is no newer than what was shown.
        let tip = match view {
            View::Page(Route::Home { .. }) => None,
            View::Page(Route::Show { change } | Route::Files { change, .. }) | View::Diff { change, .. } => {
                Some(self.cabaret.snapshot(change)?.tip)
            }
        };
        let page = match view {
            View::Page(route) => self.cabaret.page(route)?,
            View::Diff { change, view, paths } => {
                let pathspecs: Vec<_> = paths.iter().map(cabaret_lib::Pathspec::literal).collect();
                self.cabaret.diff_page(change, *view, &pathspecs)?
            }
        };
        // Marking sends the reader on to what is left to review.
        let mark = |target: &Target| -> Option<Submission> {
            let Target::Diff { view: DiffView::Review, change, files } = target else { return None };
            let paths = NEBTreeSet::try_from_set(files.iter().map(|file| file.path().clone()).collect())?;
            Some(Submission {
                action: Action::Mark { change: change.clone(), tip: tip?, paths },
                allow: BTreeSet::new(),
                back: View::Page(Route::Files { view: DiffView::Review, change: change.clone() }),
            })
        };
        let controls =
            |target: &Target| mark(target).map_or_default(|mark| html::button(&mark, "mark reviewed", Some("!m")));
        let mut body = html::page(&page, &controls);
        if let View::Page(Route::Show { change }) = view {
            body.push_str(&self.change_actions(change, view)?);
        }
        self.document(&view.title(), view.up().as_ref(), &body)
    }

    /// What can be done to `change` as a whole, each returning to `back`.
    fn change_actions(&self, change: &ChangeIdRef, back: &View) -> Result<String> {
        let ChangeSnapshot { title, description, owners, endorsers, reviewing, .. } = self.cabaret.snapshot(change)?;
        let viewer = self.viewer()?;
        let submission = |action| Submission { action, allow: BTreeSet::new(), back: back.clone() };
        let change = || change.to_owned();
        let mut out = String::from("<section class=\"actions\">\n");
        out.push_str(&match endorsers.contains(&viewer) {
            true => {
                html::button(&submission(Action::Unendorse { change: change() }), "Withdraw endorsement", Some("!e"))
            }
            false => html::button(&submission(Action::Endorse { change: change() }), "Endorse", Some("!e")),
        });
        if let Some(wider) = reviewing.widened() {
            let widen = submission(Action::WidenReviewing { change: change() });
            out.push_str(&html::button(&widen, &format!("Request review by {wider}"), Some("!v")));
        }
        out.push_str("\n<details><summary>Edit</summary>\n");
        let title = submission(Action::SetTitle { change: change(), title });
        out.push_str(&html::editor(&title, "title", false, "Set title", "!t"));
        let description = submission(Action::SetDescription { change: change(), description });
        out.push_str(&html::editor(&description, "description", true, "Set description", "!d"));
        let owners = submission(Action::SetOwners { change: change(), owners });
        out.push_str(&html::editor(&owners, "owners", false, "Set owners", "!o"));
        out.push_str("\n</details>\n</section>\n");
        Ok(out)
    }

    fn viewer(&self) -> Result<Identity> { self.cabaret.identity() }

    fn document(&self, title: &str, up: Option<&View>, body: &str) -> Result<String> {
        let viewer = self.viewer()?;
        let sign_out = match self.signs_out {
            true => format!(" <form method=\"post\" action=\"{SIGN_OUT}\"><button>Sign out</button></form>"),
            false => String::new(),
        };
        Ok(html::document(title, Some((&viewer, &sign_out)), up, &self.schedule.status(), body))
    }

    /// A page saying only `text`, which falls back to a bare one where even the viewer is unknown.
    fn message(&self, status: u16, text: &str) -> Response {
        let body = html::page(&Page::message(text), &|_| String::new());
        let body = self.document(&status.to_string(), None, &body).unwrap_or(body);
        Response::html(status, body)
    }
}
