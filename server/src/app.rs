//! What the server answers a request with, apart from how requests reach it.

use std::sync::Arc;

use cabaret_lib::{Cabaret, Page, Result};
use http::{HeaderValue, Method, Request, Response, StatusCode, header::CONTENT_TYPE};

use crate::{html, sync::Schedule, view::View};

const STYLE: &str = include_str!("style.css");

const HTML: &str = "text/html; charset=utf-8";

pub fn response(status: StatusCode, content_type: &'static str, body: String) -> Response<String> {
    let mut response = Response::new(body);
    *response.status_mut() = status;
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    response
}

pub struct App {
    pub cabaret: Cabaret,
    pub schedule: Arc<Schedule>,
}

impl App {
    pub fn respond(&self, request: &Request<()>) -> Response<String> {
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
            (method, _) => self.message(StatusCode::METHOD_NOT_ALLOWED, &format!("nothing here takes a {method}")),
        }
    }

    fn view(&self, view: &View) -> Result<String> {
        let page = match view {
            View::Page(route) => self.cabaret.page(route)?,
            View::Diff { change, view, paths } => {
                let pathspecs: Vec<_> = paths.iter().map(cabaret_lib::Pathspec::literal).collect();
                self.cabaret.diff_page(change, *view, &pathspecs)?
            }
        };
        self.document(&view.title(), &html::page(&page))
    }

    fn document(&self, title: &str, body: &str) -> Result<String> {
        Ok(html::document(title, &self.cabaret.identity()?, &self.schedule.status(), body))
    }

    /// A page saying only `text`, which falls back to a bare one where even the viewer is unknown.
    fn message(&self, status: StatusCode, text: &str) -> Response<String> {
        let body = html::page(&Page::message(text));
        let body = self.document(status.as_str(), &body).unwrap_or(body);
        response(status, HTML, body)
    }
}
