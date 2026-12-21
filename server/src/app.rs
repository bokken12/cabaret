//! What the server answers a request with, apart from how requests reach it.

use std::{cell::RefCell, collections::BTreeSet, sync::Arc, time::Duration};

use cabaret_lib::{
    Actor, Cabaret, ChangeAt, ChangeIdRef, ChangeSnapshot, DiffView, Error, Identity, NextStep, Page, Result,
    Reviewing, Route, Target, safeguard::SafeguardKind,
};
use http::{
    HeaderMap, HeaderName, HeaderValue, Method, Request, Response, StatusCode,
    header::{CONTENT_TYPE, COOKIE, HOST, LOCATION, ORIGIN, SET_COOKIE},
};
use nonempty_collections::NEBTreeSet;

use crate::{
    action::{self, Action, Submission},
    auth::{self, Auth, Sessions, Visitor},
    html::{self, Entry},
    sync::Schedule,
    view::{Field, View},
};

const STYLE: &str = include_str!("style.css");
const KEYS: &str = include_str!("keys.js");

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
    /// Answer `request`, whose body is a posted form, still encoded.
    pub fn respond(&self, request: &Request<String>) -> Response<String> {
        let (path, query) = (request.uri().path(), request.uri().query().unwrap_or_default());
        let asset = |content_type, body: &str| response(StatusCode::OK, content_type, body.to_owned());
        match (request.method(), path) {
            (&Method::GET, "/style.css") => return asset("text/css; charset=utf-8", STYLE),
            (&Method::GET, "/keys.js") => return asset("text/javascript; charset=utf-8", KEYS),
            _ => {}
        }
        let stranger = |status: StatusCode, text: &str| {
            let body = html::page(&Page::message(text), &|_| String::new(), &|_| None);
            response(status, HTML, html::document(status.as_str(), None, None, &self.schedule.status(), &body))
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
            (Visitor::SignedIn(sessions, _), &Method::POST, SIGN_OUT) => match Provenance::of(request.headers()) {
                Provenance::Here => with_cookie(redirect("/"), &sessions.sign_out(cookies(request))),
                Provenance::Elsewhere => stranger(StatusCode::FORBIDDEN, "that form was posted from another site"),
            },
            (Visitor::Stranger(sessions), &Method::GET, _) => match View::parse(path, query) {
                Some(view) => {
                    let state = auth::secret();
                    let signing_in = auth::set_cookie(&auth::signing_in(&state), &view.href(), SIGNING_IN);
                    with_cookie(redirect(&sessions.app.authorize_url(&state)), &signing_in)
                }
                None => stranger(StatusCode::NOT_FOUND, "no such page"),
            },
            (Visitor::Stranger(_), ..) => stranger(StatusCode::UNAUTHORIZED, "sign in first"),
            (Visitor::Local, ..) => self.visit(Actor::Committer, false).respond(request),
            (Visitor::SignedIn(_, identity), ..) => self.visit(Actor::Authenticated(identity), true).respond(request),
        }
    }

    fn visit(&self, actor: Actor, signs_out: bool) -> Visit<'_> {
        Visit { cabaret: self.cabaret.acting_as(actor), schedule: &self.schedule, signs_out }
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
        let (path, query) = back.split_once('?').unwrap_or((back, ""));
        let back = View::parse(path, query).map_or_else(|| "/".to_owned(), |view| view.href());
        Ok(with_cookie(with_cookie(redirect(&back), &session), &auth::set_cookie(&signing_in, "", Duration::ZERO)))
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
    fn respond(&self, request: &Request<String>) -> Response<String> {
        let (path, query) = (request.uri().path(), request.uri().query().unwrap_or_default());
        match (request.method(), path) {
            (&Method::GET, _) => match View::parse(path, query) {
                Some(view) => {
                    let notice = notice(request);
                    match (self.view(&view, notice.as_deref()), notice) {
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
            (method, _) => self.message(StatusCode::METHOD_NOT_ALLOWED, &format!("nothing here takes a {method}")),
        }
    }

    /// Carry out `submission` and return to where it came from to say what was done, having
    /// asked for a sync so that others soon see what it wrote. Refused, it is offered again with what refused it
    /// allowed.
    fn act(&self, submission: &Submission) -> Response<String> {
        let Submission { action, allow, back } = submission;
        match action.perform(&self.cabaret, allow) {
            Ok(done) => {
                self.schedule.hasten();
                with_cookie(redirect(&back.href()), &leave_notice(&done))
            }
            Err(Error::Refused(refused)) => {
                let mut page = Page::message("Refused:");
                page.lines.extend(refused.iter().map(|safeguard| cabaret_lib::Line::plain(format!("  {safeguard}"))));
                let allow = allow.iter().copied().chain(refused.iter().map(SafeguardKind::from)).collect();
                let again = Submission { action: action.clone(), allow, back: back.clone() };
                let body = format!(
                    "{}<section class=\"actions\">{}<a href=\"{}\">Cancel</a></section>\n",
                    html::page(&page, &|_| String::new(), &|_| None),
                    html::button(&again, "Proceed anyway", None),
                    html::escape(&back.href()),
                );
                let body = self.document("Refused", Some(back), &body).unwrap_or(body);
                response(StatusCode::CONFLICT, HTML, body)
            }
            Err(error) => self.message(StatusCode::INTERNAL_SERVER_ERROR, &format!("{error:?}")),
        }
    }

    /// The document of `view`, under `notice` of what led to it.
    fn view(&self, view: &View, notice: Option<&str>) -> Result<String> {
        // Read before the page, so that what a form marks reviewed is no newer than what was shown.
        let snapshot = match view {
            View::Page(Route::Home { .. }) => None,
            View::Page(Route::Show { change, land } | Route::Files { change, land, .. })
            | View::Diff { change, land, .. } => Some(self.cabaret.snapshot(ChangeAt { change, land: *land })?),
            View::Edit { change, .. } => Some(self.cabaret.snapshot(change)?),
        };
        let page = match view {
            View::Page(route) => self.cabaret.page(route)?,
            View::Edit { change, .. } => self.cabaret.page(&Route::Show { change: change.clone(), land: None })?,
            View::Diff { change, land, view, paths } => {
                let pathspecs: Vec<_> = paths.iter().map(cabaret_lib::Pathspec::literal).collect();
                self.cabaret.diff_page(ChangeAt { change, land: *land }, *view, &pathspecs)?
            }
        };
        // Marking one file's diff leads on to the next left to review, as the editor does, and
        // any other marking to the list of what is left.
        let review = match view {
            View::Diff { change, land: None, view: DiffView::Review, paths } if !paths.is_empty() => {
                self.cabaret.view_files(change, DiffView::Review, &[])?
            }
            View::Page(_) | View::Edit { .. } | View::Diff { .. } => Vec::new(),
        };
        let mark = |target: &Target| -> Option<Submission> {
            // What a land left unreviewed is only read.
            let Target::Diff { view: DiffView::Review, change, land: None, files } = target else { return None };
            let paths = NEBTreeSet::try_from_set(files.iter().map(|file| file.path().clone()).collect())?;
            let after = review.iter().rposition(|file| files.contains(file)).and_then(|at| review.get(at + 1));
            let next = after.or_else(|| review.iter().find(|file| !files.contains(file)));
            Some(Submission {
                action: Action::Mark { change: change.clone(), tip: snapshot.as_ref()?.tip, paths },
                allow: BTreeSet::new(),
                back: match next {
                    Some(next) => View::of(&Target::Diff {
                        view: DiffView::Review,
                        change: change.clone(),
                        land: None,
                        files: vec![next.clone()],
                    })?,
                    None => View::Page(Route::Files { view: DiffView::Review, change: change.clone(), land: None }),
                },
            })
        };
        // A field is edited from a link beside where it is shown: one for each, on its first line.
        let offered = RefCell::new(Vec::new());
        let edit = |target: &Target| -> Option<String> {
            let (change, field) = Field::of(target)?;
            if offered.borrow().contains(&field) {
                return None;
            }
            offered.borrow_mut().push(field);
            Some(html::edit(&View::Edit { change: change.clone(), field }))
        };
        // A change behind its parents is brought up to date from where its bases say so.
        let rebase = |target: &Target| -> Result<Option<String>> {
            let Target::Bases { change } = target else { return Ok(None) };
            let behind = self.cabaret.behind(change)?;
            if behind.is_empty() {
                return Ok(None);
            }
            let onto = behind.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
            let back = View::Page(Route::Show { change: change.clone(), land: None });
            let rebase = Submission { action: Action::Rebase { change: change.clone() }, allow: BTreeSet::new(), back };
            Ok(Some(html::button(&rebase, &format!("Rebase onto {onto}"), Some("!r"))))
        };
        let mut rebases = Vec::new();
        for target in page.lines.iter().filter_map(|line| line.target.as_ref()) {
            rebases.extend(rebase(target)?.map(|button| (target.clone(), button)));
        }
        let controls = |target: &Target| match (mark(target), rebases.iter().find(|(behind, _)| behind == target)) {
            (Some(mark), _) => html::button(&mark, "mark reviewed", Some("!m")),
            (None, Some((_, rebase))) => rebase.clone(),
            (None, None) => edit(target).unwrap_or_default(),
        };
        // The field being edited is a form where its lines stood: the first of them, the rest gone.
        let editor = match (view, &snapshot) {
            (View::Edit { change, field }, Some(snapshot)) => {
                Some((*field, RefCell::new(Some(Self::editor(change, snapshot, *field)))))
            }
            _ => None,
        };
        // What a change's page shows of it is changed where it stands.
        let metadata = match (view, &snapshot) {
            (View::Page(Route::Show { change, land: None }) | View::Edit { change, .. }, Some(snapshot)) => {
                let viewer = self.viewer()?;
                let back = View::Page(Route::Show { change: change.clone(), land: None });
                let mut lines = Vec::new();
                for target in page.lines.iter().filter_map(|line| line.target.as_ref()) {
                    lines.extend(
                        self.controls(change, snapshot, &viewer, target, &back)?
                            .map(|controls| (target.clone(), controls)),
                    );
                }
                lines
            }
            _ => Vec::new(),
        };
        let replacing = |target: &Target| -> Option<String> {
            if let Some((_, controls)) = metadata.iter().find(|(changed, _)| changed == target) {
                return Some(controls.clone());
            }
            let (editing, form) = editor.as_ref()?;
            let (_, field) = Field::of(target)?;
            (field == *editing).then(|| form.borrow_mut().take().unwrap_or_default())
        };
        let mut body = notice.map_or_default(html::notice);
        body.push_str(&html::page(&page, &controls, &replacing));
        if let View::Page(Route::Show { change, land: None }) = view {
            body.push_str(&self.change_actions(change, view)?);
        }
        self.document(&view.title(), view.up().as_ref(), &body)
    }

    /// A form setting `field` of `change` from what `snapshot` holds, returning to the change's page.
    fn editor(change: &ChangeIdRef, snapshot: &ChangeSnapshot, field: Field) -> String {
        let (title, description) = (snapshot.title.clone(), snapshot.description.clone());
        let change = change.to_owned();
        let (action, entry) = match field {
            Field::Title => (Action::SetTitle { change: change.clone(), title }, Entry::Line),
            Field::Description => (Action::SetDescription { change: change.clone(), description }, Entry::Text),
        };
        let back = View::Page(Route::Show { change, land: None });
        html::editor(&Submission { action, allow: BTreeSet::new(), back }, field.name(), entry)
    }

    /// The line of `change`'s page that `target` leads from, as the controls that change what it
    /// shows, as `snapshot` has it; each returns to `back`.
    fn controls(
        &self,
        change: &ChangeIdRef,
        snapshot: &ChangeSnapshot,
        viewer: &Identity,
        target: &Target,
        back: &View,
    ) -> Result<Option<String>> {
        let ChangeSnapshot { owners, endorsers, reviewing, parents, archived, permanent, .. } = snapshot;
        let change = || change.to_owned();
        let submission = |action| Submission { action, allow: BTreeSet::new(), back: back.clone() };
        let button = |action, label: &str, key| html::button(&submission(action), label, key);
        Ok(Some(match target {
            Target::Status { .. } if *archived => {
                let unarchive = button(Action::Unarchive { change: change() }, "Unarchive", None);
                html::field("Status:", &format!("archived {unarchive}"))
            }
            Target::Status { .. } => {
                let (status, lasting) = match permanent {
                    true => ("permanent", "Make impermanent"),
                    false => ("open", "Make permanent"),
                };
                let archive = button(Action::Archive { change: change() }, "Archive", None);
                let last = button(Action::SetPermanent { change: change(), permanent: !permanent }, lasting, None);
                html::field("Status:", &format!("{status} {archive}{last}"))
            }
            Target::Owners { .. } => {
                let mut controls: String = owners
                    .iter()
                    .map(|owner| {
                        let remove = submission(Action::RemoveOwner { change: change(), owner: owner.clone() });
                        html::chip(&html::escape(owner.as_ref()), Some((&remove, &format!("Remove {owner}"))))
                    })
                    .collect();
                // The form asks who; the viewer stands in until it is filled in.
                let add = submission(Action::AddOwner { change: change(), owner: viewer.clone() });
                let asked = Entry::Asked { prompt: "add an owner", suggestions: &[] };
                controls.push_str(&html::asking(&add, "owner", asked, "Add owner", "!o"));
                html::field("Owners:", &controls)
            }
            Target::Endorsers { .. } => {
                let mut controls: String = endorsers
                    .iter()
                    .map(|endorser| {
                        let withdraw = submission(Action::Unendorse { change: change() });
                        let shown = html::escape(endorser.as_ref());
                        html::chip(&shown, (endorser == viewer).then_some((&withdraw, "Withdraw endorsement")))
                    })
                    .collect();
                if !endorsers.contains(viewer) {
                    controls.push_str(&button(Action::Endorse { change: change() }, "Endorse", Some("!e")));
                }
                html::field("Endorsed by:", &controls)
            }
            Target::Reviewing { .. } => {
                let options = [Reviewing::None, Reviewing::Owners, Reviewing::All].map(|each| {
                    let set = submission(Action::SetReviewing { change: change(), reviewing: each });
                    (each.to_string(), set, (reviewing.widened() == Some(each)).then_some("!v"))
                });
                html::field("Reviewing:", &html::choice(&reviewing.to_string(), &options))
            }
            Target::Parents { .. } => {
                let mut controls: String = parents
                    .iter()
                    .map(|parent| {
                        let remove = submission(Action::RemoveParent { change: change(), parent: parent.clone() });
                        let shown = html::link(
                            &View::Page(Route::Show { change: parent.clone(), land: None }),
                            &parent.to_string(),
                        );
                        html::chip(&shown, Some((&remove, &format!("Remove {parent}"))))
                    })
                    .collect();
                // Those a cycle rules out are left for the core to refuse, with its reason.
                let mut candidates = Vec::new();
                for candidate in self.cabaret.open_changes()? {
                    if candidate != change() && !parents.contains(&candidate) {
                        candidates.push(candidate.to_string());
                    }
                }
                // The form asks which; the change stands in until it is filled in.
                let add = submission(Action::AddParent { change: change(), parent: change() });
                let asked = Entry::Asked { prompt: "add a parent", suggestions: &candidates };
                controls.push_str(&html::asking(&add, "parent", asked, "Add parent", "!p"));
                html::field("Parents:", &controls)
            }
            _ => return Ok(None),
        }))
    }

    /// What can be done to `change` as a whole, each returning to `back`.
    fn change_actions(&self, change: &ChangeIdRef, back: &View) -> Result<String> {
        let submission = |action| Submission { action, allow: BTreeSet::new(), back: back.clone() };
        let change = || change.to_owned();
        let mut out = String::from("<section class=\"actions\">\n");
        match self.cabaret.next_step(&change())? {
            Some(NextStep::Land { into }) => {
                let land = submission(Action::Land { change: change() });
                out.push_str(&html::button(&land, &format!("Land into {into}"), Some("!l")));
            }
            Some(NextStep::LandAgain { into, .. }) => {
                let land = submission(Action::Land { change: change() });
                out.push_str(&html::button(&land, &format!("Land again into {into}"), Some("!l")));
            }
            _ => {}
        }
        out.push_str("\n</section>\n");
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
    fn message(&self, status: StatusCode, text: &str) -> Response<String> {
        let body = html::page(&Page::message(text), &|_| String::new(), &|_| None);
        let body = self.document(status.as_str(), None, &body).unwrap_or(body);
        response(status, HTML, body)
    }
}
