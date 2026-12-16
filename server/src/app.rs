//! What the server answers a request with, apart from how requests reach it.

use std::{collections::BTreeSet, sync::Arc};

use cabaret_lib::{
    Cabaret, ChangeIdRef, ChangeSnapshot, DiffView, Error, Identity, Page, Result, Route, Target,
    safeguard::SafeguardKind,
};
use http::{
    HeaderMap, HeaderName, HeaderValue, Method, Request, Response, StatusCode,
    header::{CONTENT_TYPE, HOST, LOCATION, ORIGIN},
};
use nonempty_collections::NEBTreeSet;

use crate::{
    action::{self, Action, Submission},
    html,
    sync::Schedule,
    view::View,
};

const STYLE: &str = include_str!("style.css");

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

/// To `location`, fetched with a GET whatever was asked.
fn redirect(location: &str) -> Response<String> {
    let mut response = response(StatusCode::SEE_OTHER, HTML, String::new());
    let location = HeaderValue::try_from(location).expect("URLs written here are ASCII");
    response.headers_mut().insert(LOCATION, location);
    response
}

pub struct App {
    pub cabaret: Cabaret,
    pub schedule: Arc<Schedule>,
}

impl App {
    /// Answer `request`, whose body is a posted form, still encoded.
    pub fn respond(&self, request: &Request<String>) -> Response<String> {
        let (path, query) = (request.uri().path(), request.uri().query().unwrap_or_default());
        match (request.method(), path) {
            (&Method::GET, "/style.css") => response(StatusCode::OK, "text/css; charset=utf-8", STYLE.to_owned()),
            (&Method::GET, _) => match View::parse(path, query) {
                Some(view) => match self.view(&view) {
                    Ok(body) => response(StatusCode::OK, HTML, body),
                    Err(error) => self.message(StatusCode::INTERNAL_SERVER_ERROR, &format!("{error:?}")),
                },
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

    /// Carry out `submission` and return to where it came from, having asked for a sync so that
    /// others soon see what it wrote. Refused, it is offered again with what refused it allowed.
    fn act(&self, submission: &Submission) -> Response<String> {
        let Submission { action, allow, back } = submission;
        match action.perform(&self.cabaret, allow) {
            Ok(()) => {
                self.schedule.hasten();
                redirect(&back.href())
            }
            Err(Error::Refused(refused)) => {
                let mut page = Page::message("Refused:");
                page.lines.extend(refused.iter().map(|safeguard| cabaret_lib::Line::plain(format!("  {safeguard}"))));
                let allow = allow.iter().copied().chain(refused.iter().map(SafeguardKind::from)).collect();
                let again = Submission { action: action.clone(), allow, back: back.clone() };
                let body = format!(
                    "{}<section class=\"actions\">{}<a href=\"{}\">Cancel</a></section>\n",
                    html::page(&page, &|_| String::new()),
                    html::button(&again, "Proceed anyway"),
                    html::escape(&back.href()),
                );
                let body = self.document("Refused", &body).unwrap_or(body);
                response(StatusCode::CONFLICT, HTML, body)
            }
            Err(error) => self.message(StatusCode::INTERNAL_SERVER_ERROR, &format!("{error:?}")),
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
        let controls = |target: &Target| mark(target).map_or_default(|mark| html::button(&mark, "mark reviewed"));
        let mut body = html::page(&page, &controls);
        if let View::Page(Route::Show { change }) = view {
            body.push_str(&self.change_actions(change, view)?);
        }
        self.document(&view.title(), &body)
    }

    /// What can be done to `change` as a whole, each returning to `back`.
    fn change_actions(&self, change: &ChangeIdRef, back: &View) -> Result<String> {
        let ChangeSnapshot { title, description, owners, endorsers, reviewing, .. } = self.cabaret.snapshot(change)?;
        let viewer = self.viewer()?;
        let submission = |action| Submission { action, allow: BTreeSet::new(), back: back.clone() };
        let change = || change.to_owned();
        let mut out = String::from("<section class=\"actions\">\n");
        out.push_str(&match endorsers.contains(&viewer) {
            true => html::button(&submission(Action::Unendorse { change: change() }), "Withdraw endorsement"),
            false => html::button(&submission(Action::Endorse { change: change() }), "Endorse"),
        });
        if let Some(wider) = reviewing.widened() {
            let widen = submission(Action::WidenReviewing { change: change() });
            out.push_str(&html::button(&widen, &format!("Request review by {wider}")));
        }
        out.push_str("\n<details><summary>Edit</summary>\n");
        let title = submission(Action::SetTitle { change: change(), title });
        out.push_str(&html::editor(&title, "title", false, "Set title"));
        let description = submission(Action::SetDescription { change: change(), description });
        out.push_str(&html::editor(&description, "description", true, "Set description"));
        let owners = submission(Action::SetOwners { change: change(), owners });
        out.push_str(&html::editor(&owners, "owners", false, "Set owners"));
        out.push_str("\n</details>\n</section>\n");
        Ok(out)
    }

    fn viewer(&self) -> Result<Identity> { self.cabaret.identity() }

    fn document(&self, title: &str, body: &str) -> Result<String> {
        Ok(html::document(title, &self.viewer()?, &self.schedule.status(), body))
    }

    /// A page saying only `text`, which falls back to a bare one where even the viewer is unknown.
    fn message(&self, status: StatusCode, text: &str) -> Response<String> {
        let body = html::page(&Page::message(text), &|_| String::new());
        let body = self.document(status.as_str(), &body).unwrap_or(body);
        response(status, HTML, body)
    }
}
