//! The page a stranger is met with, which says where they are and has them sign in from it.

use cabaret_html::{markup::escape, view::View};

use crate::app::SIGN_IN;

/// The page itself, whose button posts to [`SIGN_IN`] to end up at `back`.
pub fn page(back: &View) -> String {
    format!(
        "<main class=\"page welcome\">\n<h1>Cabaret</h1>\n\
         <p>Code review that keeps track of what you have read, and of what is waiting on you.</p>\n\
         <form class=\"primary\" method=\"post\" action=\"{SIGN_IN}\">\
         <input type=\"hidden\" name=\"back\" value=\"{}\"><button>Sign in with GitHub</button></form>\n</main>\n",
        escape(&back.href()),
    )
}

/// Where the form posted as `body` is to end up, if it is this page's.
pub fn parse(body: &str) -> Option<View> {
    let mut fields = form_urlencoded::parse(body.as_bytes());
    match (fields.next(), fields.next()) {
        (Some((name, back)), None) if name == "back" => View::from_href(&back),
        _ => None,
    }
}
