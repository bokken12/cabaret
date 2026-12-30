//! Looking at pages as someone else sees them, which a cookie remembers until told otherwise.

use std::{collections::BTreeSet, time::Duration};

use cabaret_html::{markup::escape, view::View};
use cabaret_lib::Identity;

use crate::auth;

/// Where whom to view as is chosen, and where the choice is posted.
pub const PATH: &str = "/view-as";

/// The cookie naming whom its browser views as.
const COOKIE: &str = "cabaret_viewing";

/// Whom the browser sending the `Cookie` header `cookies` views as, when that is not its own user.
pub fn viewer(cookies: &str) -> Option<Identity> {
    let (viewer, _) = form_urlencoded::parse(auth::cookie(cookies, COOKIE)?.as_bytes()).next()?;
    viewer.parse().ok()
}

/// A `Set-Cookie` header having the browser view as `viewer`, or as its own user again.
pub fn remember(viewer: Option<&Identity>) -> String {
    match viewer {
        Some(viewer) => {
            let value: String = form_urlencoded::byte_serialize(viewer.as_ref().as_bytes()).collect();
            auth::set_cookie(COOKIE, &value, auth::LIFETIME)
        }
        None => auth::set_cookie(COOKIE, "", Duration::ZERO),
    }
}

/// A choice of whom to view as, posted to [`PATH`].
pub struct Choice {
    /// Nobody else when none.
    pub viewer: Option<Identity>,
    pub back: View,
}

impl Choice {
    /// The choice a form's `body` holds, if it is one.
    pub fn parse(body: &str) -> Option<Self> {
        let fields: Vec<(String, String)> = form_urlencoded::parse(body.as_bytes()).into_owned().collect();
        let [(viewer_name, viewer), (back_name, back)] = <[_; 2]>::try_from(fields).ok()?;
        if (viewer_name.as_str(), back_name.as_str()) != ("viewer", "back") {
            return None;
        }
        let viewer = match viewer.trim() {
            "" => None,
            viewer => Some(viewer.parse().ok()?),
        };
        Some(Self { viewer, back: View::from_href(&back)? })
    }
}

/// The page that choosing from `path` and `query` leads back to, if they are where to choose.
pub fn back(path: &str, query: &str) -> Option<View> {
    let mut params = form_urlencoded::parse(query.as_bytes());
    match (path, params.next(), params.next()) {
        (PATH, Some((name, back)), None) if name == "back" => View::from_href(&back),
        _ => None,
    }
}

/// A form posting a [`Choice`] that leads back to `back`, its viewer from one of `controls`.
fn form(controls: &str, back: &View, submit: &str) -> String {
    let back = escape(&back.href());
    format!(
        "<form method=\"post\" action=\"{PATH}\">{controls}<input type=\"hidden\" name=\"back\" value=\"{back}\">\
         {submit}</form>"
    )
}

/// Whom a page at `back` is for, `identity`, pressed to choose someone else; when that is already
/// someone the visitor is `viewing` as, with a way to stop.
pub fn viewed_by(identity: &Identity, viewing: bool, back: &View) -> String {
    let query = form_urlencoded::Serializer::new(String::new()).append_pair("back", &back.href()).finish();
    let (query, identity) = (escape(&query), escape(identity.as_ref()));
    let (class, says, stop) = match viewing {
        true => {
            let stop =
                form("<input type=\"hidden\" name=\"viewer\" value=\"\">", back, "<button>Stop viewing</button>");
            ("button blocked", "Viewing as ", stop)
        }
        false => ("button", "", String::new()),
    };
    let hint = format!("View as someone other than {identity}");
    format!(
        "<a class=\"{class}\" data-key=\"@\" data-over href=\"{PATH}?{query}\" title=\"{hint}\" aria-label=\"{hint}\">\
         {says}{identity}</a>{stop}"
    )
}

/// The page to choose on: one of `people`, or anyone typed in full.
pub fn page(people: &BTreeSet<Identity>, back: &View) -> String {
    let people: String = people
        .iter()
        .map(|person| escape(person.as_ref()))
        .map(|person| format!("<button name=\"viewer\" class=\"choice\" value=\"{person}\">{person}</button>"))
        .collect();
    let entry =
        "<input name=\"viewer\" placeholder=\"email or github:login\" aria-label=\"Email or GitHub account\" autocomplete=\"off\" required autofocus>";
    format!(
        "<main class=\"page\">\n<h1>View as someone else</h1>\n\
         <p>See pages as they do. Nothing can be changed until you stop.</p>\n\
         <div class=\"picker\">\n{}\n{}\n</div>\n<a rel=\"up\" href=\"{}\">Cancel</a>\n</main>\n",
        form(entry, back, "<button>View</button>"),
        form(&people, back, ""),
        escape(&back.href()),
    )
}
