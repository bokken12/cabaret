//! Requests as they arrive over HTTP, handed to the [`App`].

use std::{
    io::Read,
    panic::{AssertUnwindSafe, catch_unwind},
};

use tiny_http::{Header, Server};

use crate::app::{App, Method, Provenance, Request, Response};

/// A posted form is a few fields; anything longer is not one of ours.
const BODY_LIMIT: u64 = 1 << 20;

fn plain(status: u16, body: &str) -> Response {
    Response {
        status,
        content_type: "text/plain; charset=utf-8",
        location: None,
        cookies: Vec::new(),
        body: body.to_owned(),
    }
}

fn respond(app: &App, request: &mut tiny_http::Request) -> Response {
    let method = match request.method() {
        tiny_http::Method::Get => Method::Get,
        tiny_http::Method::Post => Method::Post,
        _ => return plain(405, ""),
    };
    let mut body = String::new();
    if request.as_reader().take(BODY_LIMIT + 1).read_to_string(&mut body).is_err() {
        return plain(400, "the request's body is not text\n");
    }
    if body.len() as u64 > BODY_LIMIT {
        return plain(413, "the request's body is too long\n");
    }
    let header = |name: &'static str| {
        request.headers().iter().find(|header| header.field.equiv(name)).map(|header| header.value.as_str())
    };
    let from = Provenance::new(header("Sec-Fetch-Site"), header("Origin"), header("Host"));
    let (path, query) = request.url().split_once('?').unwrap_or((request.url(), ""));
    let (host, cookies) = (header("Host").unwrap_or(""), header("Cookie").unwrap_or(""));
    let respond = || app.respond(&Request { method, path, query, body: &body, from, host, cookies });
    // A bug met while answering one request is that request's alone; the hook has already logged it.
    catch_unwind(AssertUnwindSafe(respond)).unwrap_or_else(|_| plain(500, "internal error\n"))
}

/// Answer `server`'s requests, one at a time, forever; run on several threads to answer several at once.
pub fn serve(server: &Server, app: &App) -> ! {
    loop {
        let mut request = match server.recv() {
            Ok(request) => request,
            Err(error) => {
                eprintln!("receiving a request failed: {error}");
                continue;
            }
        };
        let Response { status, content_type, location, cookies, body } = respond(app, &mut request);
        let header = |name: &str, value: &str| Header::from_bytes(name, value).expect("headers written here are ASCII");
        let mut response = tiny_http::Response::from_string(body)
            .with_status_code(status)
            .with_header(header("Content-Type", content_type))
            // Framed by another site's page, a button here could be clicked unseen.
            .with_header(header("Content-Security-Policy", "frame-ancestors 'none'"));
        if let Some(location) = location {
            response.add_header(header("Location", &location));
        }
        for cookie in cookies {
            response.add_header(header("Set-Cookie", &cookie));
        }
        // The client having gone away is no one's problem.
        let _ = request.respond(response);
    }
}
