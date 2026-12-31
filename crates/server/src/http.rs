//! Requests as they arrive over HTTP, handed to the [`App`].

use std::sync::Arc;

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::State,
};
use http::{HeaderValue, Request, Response, StatusCode, header::CONTENT_SECURITY_POLICY};
use tokio::{net::TcpListener, runtime, task::spawn_blocking};

use crate::app::{App, response};

/// A posted form is a few fields; anything longer is not one of ours.
const BODY_LIMIT: usize = 1 << 20;

/// Requests answered at once; each waits mostly on the disk.
const WORKERS: usize = 8;

async fn respond(State(app): State<Arc<App>>, request: Request<Body>) -> Response<String> {
    let plain = |status, body: &str| response(status, "text/plain; charset=utf-8", body.to_owned());
    let (head, body) = request.into_parts();
    let mut response = match to_bytes(body, BODY_LIMIT).await.map(|body| String::from_utf8(body.into())) {
        Err(_) => plain(StatusCode::PAYLOAD_TOO_LARGE, "the request's body is cut short or too long\n"),
        Ok(Err(_)) => plain(StatusCode::BAD_REQUEST, "the request's body is not text\n"),
        // A bug met while answering one request is that request's alone; the hook has already logged it.
        Ok(Ok(body)) => spawn_blocking(move || app.respond(&Request::from_parts(head, body)))
            .await
            .unwrap_or_else(|_| plain(StatusCode::INTERNAL_SERVER_ERROR, "internal error\n")),
    };
    // Framed by another site's page, a button here could be clicked unseen.
    let unframed = HeaderValue::from_static("frame-ancestors 'none'");
    response.headers_mut().insert(CONTENT_SECURITY_POLICY, unframed);
    response
}

/// What answers any request as `app` does.
pub fn router(app: App) -> Router { Router::new().fallback(respond).with_state(Arc::new(app)) }

/// Answer the requests made of `listener` with `router`, forever.
pub fn serve(listener: std::net::TcpListener, router: Router) -> std::io::Result<()> {
    listener.set_nonblocking(true)?;
    let runtime = runtime::Builder::new_current_thread().enable_all().max_blocking_threads(WORKERS).build()?;
    runtime.block_on(async { axum::serve(TcpListener::from_std(listener)?, router).await })
}
