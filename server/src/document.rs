//! The document every page the server answers with sits in.

use cabaret_html::markup::escape;
use cabaret_lib::{Identity, ago};

use crate::sync::Status;

/// A warning for the foot of every page while syncing fails, since all they show is then going
/// stale. When it last went through is the home page's to say, as everywhere Cabaret runs.
fn warning(Status { synced, failing }: &Status) -> String {
    let Some(why) = failing else { return String::new() };
    let synced = match synced {
        Some(at) => format!("last synced with origin {}", ago(at.elapsed())),
        None => "not yet synced with origin".to_owned(),
    };
    format!("<footer class=\"blocked\">sync failing: {} · {synced}</footer>\n", escape(why))
}

/// A whole document holding `body`, which is HTML already. Its head names the `viewer` it is for,
/// if there is one yet, followed by HTML of what they can do about being them.
pub fn document(title: &str, viewer: Option<(&Identity, &str)>, syncing: &Status, body: &str) -> String {
    let viewer =
        viewer.map_or_default(|(viewer, controls)| format!("<span>{}</span>{controls}", escape(viewer.as_ref())));
    format!(
        "<!DOCTYPE html>
<html lang=\"en\">
<head>
<meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">
<title>{title} · Cabaret</title>
<link rel=\"stylesheet\" href=\"/style.css\">
<script src=\"/keys.js\" defer></script>
</head>
<body>
<header class=\"frame\"><a href=\"/\">Cabaret</a>{viewer}</header>
{body}{warning}</body>
</html>
",
        title = escape(title),
        warning = warning(syncing),
    )
}
