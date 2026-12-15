//! Requests as they arrive over HTTP, handed to the [`App`].

use std::panic::{AssertUnwindSafe, catch_unwind};

use tiny_http::{Header, Server};

use crate::app::{App, Method, Request, Response};

fn respond(app: &App, request: &tiny_http::Request) -> Response {
    let method = match request.method() {
        tiny_http::Method::Get => Method::Get,
        tiny_http::Method::Post => Method::Post,
        _ => return Response { status: 405, content_type: "text/plain; charset=utf-8", body: String::new() },
    };
    let (path, query) = request.url().split_once('?').unwrap_or((request.url(), ""));
    let respond = || app.respond(&Request { method, path, query });
    // A bug met while answering one request is that request's alone; the hook has already logged it.
    catch_unwind(AssertUnwindSafe(respond)).unwrap_or_else(|_| Response {
        status: 500,
        content_type: "text/plain; charset=utf-8",
        body: "internal error\n".to_owned(),
    })
}

/// Answer `server`'s requests, one at a time, forever; run on several threads to answer several at once.
pub fn serve(server: &Server, app: &App) -> ! {
    loop {
        let request = match server.recv() {
            Ok(request) => request,
            Err(error) => {
                eprintln!("receiving a request failed: {error}");
                continue;
            }
        };
        let Response { status, content_type, body } = respond(app, &request);
        let content_type = Header::from_bytes("Content-Type", content_type).expect("content types are ASCII");
        let response = tiny_http::Response::from_string(body).with_status_code(status).with_header(content_type);
        // The client having gone away is no one's problem.
        let _ = request.respond(response);
    }
}
