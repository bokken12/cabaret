//! What the server answers a request with, apart from how requests reach it.

use std::sync::Arc;

use cabaret_lib::{Cabaret, Page, Result};

use crate::{html, sync::Schedule, view::View};

const STYLE: &str = include_str!("style.css");

// TODO(joel for claude): I'm a little surprised to see these built up from scratch. Is there no good minimal crate to
// use here?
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
}

#[derive(Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: String,
}

const HTML: &str = "text/html; charset=utf-8";

pub struct App {
    pub cabaret: Cabaret,
    pub schedule: Arc<Schedule>,
}

impl App {
    pub fn respond(&self, request: &Request<'_>) -> Response {
        match (request.method, request.path) {
            (Method::Get, "/style.css") => {
                Response { status: 200, content_type: "text/css; charset=utf-8", body: STYLE.to_owned() }
            }
            (Method::Get, path) => match View::parse(path, request.query) {
                Some(view) => match self.view(&view) {
                    Ok(body) => Response { status: 200, content_type: HTML, body },
                    Err(error) => self.message(500, &format!("{error:?}")),
                },
                None => self.message(404, "no such page"),
            },
            (Method::Post, _) => self.message(405, "nothing here takes a POST"),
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
    fn message(&self, status: u16, text: &str) -> Response {
        let body = html::page(&Page::message(text));
        let body = self.document(&status.to_string(), &body).unwrap_or(body);
        Response { status, content_type: HTML, body }
    }
}
