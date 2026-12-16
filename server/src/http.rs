//! Requests as they arrive over HTTP, handed to the [`App`].

use std::panic::{AssertUnwindSafe, catch_unwind};

use http::{Request, Response, StatusCode};
use tiny_http::{Header, Server};

use crate::app::{App, response};

const PLAIN: &str = "text/plain; charset=utf-8";

fn respond(app: &App, request: &tiny_http::Request) -> Response<String> {
    let Ok(parsed) = Request::builder().method(request.method().as_str()).uri(request.url()).body(()) else {
        return response(StatusCode::BAD_REQUEST, PLAIN, "malformed request\n".to_owned());
    };
    // A bug met while answering one request is that request's alone; the hook has already logged it.
    catch_unwind(AssertUnwindSafe(|| app.respond(&parsed)))
        .unwrap_or_else(|_| response(StatusCode::INTERNAL_SERVER_ERROR, PLAIN, "internal error\n".to_owned()))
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
        let (head, body) = respond(app, &request).into_parts();
        let mut response = tiny_http::Response::from_string(body).with_status_code(head.status.as_u16());
        for (name, value) in &head.headers {
            response.add_header(
                Header::from_bytes(name.as_str(), value.as_bytes()).expect("headers written here are ASCII"),
            );
        }
        // The client having gone away is no one's problem.
        let _ = request.respond(response);
    }
}
