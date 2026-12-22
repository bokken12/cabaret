//! Cabaret's pages as HTML, for any frontend that shows it: what each view shows, the URL that
//! names it, and the forms that act from it. How requests for them arrive is the frontend's.

pub mod action;
pub mod markup;
pub mod render;
pub mod view;

pub const STYLE: &str = include_str!("style.css");
/// Keyboard navigation over a page.
pub const KEYS: &str = include_str!("keys.js");
