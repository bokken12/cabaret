//! Requests as they arrive over HTTP, handed to the [`App`].

use std::{
    io::Read,
    panic::{AssertUnwindSafe, catch_unwind},
};

use http::{Request, Response, StatusCode};
use tiny_http::{Header, Server};

<<<<<<< server-actions
use crate::app::{App, Method, Provenance, Request, Response};
||||||| base
use crate::app::{App, Method, Request, Response};
=======
use crate::app::{App, response};
>>>>>>> server-pages

<<<<<<< server-actions
/// A posted form is a few fields; anything longer is not one of ours.
const BODY_LIMIT: u64 = 1 << 20;

fn plain(status: u16, body: &str) -> Response {
    Response { status, content_type: "text/plain; charset=utf-8", location: None, body: body.to_owned() }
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
||||||| base
fn respond(app: &App, request: &tiny_http::Request) -> Response {
    let method = match request.method() {
        tiny_http::Method::Get => Method::Get,
        tiny_http::Method::Post => Method::Post,
        _ => return Response { status: 405, content_type: "text/plain; charset=utf-8", body: String::new() },
=======
const PLAIN: &str = "text/plain; charset=utf-8";

fn respond(app: &App, request: &tiny_http::Request) -> Response<String> {
    let Ok(parsed) = Request::builder().method(request.method().as_str()).uri(request.url()).body(()) else {
        return response(StatusCode::BAD_REQUEST, PLAIN, "malformed request\n".to_owned());
>>>>>>> server-pages
    };
<<<<<<< server-actions
    let from = Provenance::new(header("Sec-Fetch-Site"), header("Origin"), header("Host"));
    let (path, query) = request.url().split_once('?').unwrap_or((request.url(), ""));
    let respond = || app.respond(&Request { method, path, query, body: &body, from });
||||||| base
    let (path, query) = request.url().split_once('?').unwrap_or((request.url(), ""));
    let respond = || app.respond(&Request { method, path, query });
=======
>>>>>>> server-pages
    // A bug met while answering one request is that request's alone; the hook has already logged it.
<<<<<<< server-actions
    catch_unwind(AssertUnwindSafe(respond)).unwrap_or_else(|_| plain(500, "internal error\n"))
||||||| base
    catch_unwind(AssertUnwindSafe(respond)).unwrap_or_else(|_| Response {
        status: 500,
        content_type: "text/plain; charset=utf-8",
        body: "internal error\n".to_owned(),
    })
=======
    catch_unwind(AssertUnwindSafe(|| app.respond(&parsed)))
        .unwrap_or_else(|_| response(StatusCode::INTERNAL_SERVER_ERROR, PLAIN, "internal error\n".to_owned()))
>>>>>>> server-pages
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
<<<<<<< server-actions
        let Response { status, content_type, location, body } = respond(app, &mut request);
        let header = |name: &str, value: &str| Header::from_bytes(name, value).expect("headers written here are ASCII");
        let mut response = tiny_http::Response::from_string(body)
            .with_status_code(status)
            .with_header(header("Content-Type", content_type));
        if let Some(location) = location {
            response.add_header(header("Location", &location));
        }
||||||| base
        let Response { status, content_type, body } = respond(app, &request);
        let content_type = Header::from_bytes("Content-Type", content_type).expect("content types are ASCII");
        let response = tiny_http::Response::from_string(body).with_status_code(status).with_header(content_type);
=======
        let (head, body) = respond(app, &request).into_parts();
        let mut response = tiny_http::Response::from_string(body).with_status_code(head.status.as_u16());
        for (name, value) in &head.headers {
            response.add_header(
                Header::from_bytes(name.as_str(), value.as_bytes()).expect("headers written here are ASCII"),
            );
        }
>>>>>>> server-pages
        // The client having gone away is no one's problem.
        let _ = request.respond(response);
    }
}
