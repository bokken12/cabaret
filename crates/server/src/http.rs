//! Requests as they arrive over HTTP, handed to the [`App`].

use std::{
    io::Read,
    panic::{AssertUnwindSafe, catch_unwind},
};

use http::{Request, Response, StatusCode};
use tiny_http::{Header, Server};

use crate::{
    app::{App, response},
    log::log,
};

/// A posted form is a few fields; anything longer is not one of ours.
const BODY_LIMIT: u64 = 1 << 20;

fn respond(app: &App, request: &mut tiny_http::Request) -> Response<String> {
    let plain = |status, body: &str| response(status, "text/plain; charset=utf-8", body.to_owned());
    let mut body = String::new();
    if request.as_reader().take(BODY_LIMIT + 1).read_to_string(&mut body).is_err() {
        return plain(StatusCode::BAD_REQUEST, "the request's body is not text\n");
    }
    if body.len() as u64 > BODY_LIMIT {
        return plain(StatusCode::PAYLOAD_TOO_LARGE, "the request's body is too long\n");
    }
    let head = Request::builder().method(request.method().as_str()).uri(request.url());
    let head = request
        .headers()
        .iter()
        .fold(head, |head, header| head.header(header.field.as_str().as_str(), header.value.as_str()));
    let Ok(request) = head.body(body) else {
        return plain(StatusCode::BAD_REQUEST, "malformed request\n");
    };
    // A bug met while answering one request is that request's alone; the hook has already logged it.
    catch_unwind(AssertUnwindSafe(|| app.respond(&request)))
        .unwrap_or_else(|_| plain(StatusCode::INTERNAL_SERVER_ERROR, "internal error\n"))
}

/// Answer `server`'s requests, one at a time, forever; run on several threads to answer several at once.
pub fn serve(server: &Server, app: &App) -> ! {
    loop {
        let mut request = match server.recv() {
            Ok(request) => request,
            Err(error) => {
                log(format_args!("receiving a request failed: {error}"));
                continue;
            }
        };
        let (head, body) = respond(app, &mut request).into_parts();
        let header =
            |name: &str, value: &[u8]| Header::from_bytes(name, value).expect("headers written here are ASCII");
        let mut response = tiny_http::Response::from_string(body)
            .with_status_code(head.status.as_u16())
            // Framed by another site's page, a button here could be clicked unseen.
            .with_header(header("Content-Security-Policy", b"frame-ancestors 'none'"));
        for (name, value) in &head.headers {
            response.add_header(header(name.as_str(), value.as_bytes()));
        }
        // The client having gone away is no one's problem.
        let _ = request.respond(response);
    }
}
