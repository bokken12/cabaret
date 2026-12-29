//! Cabaret's pages as HTML, for any frontend that shows it: what each view shows, the URL that
//! names it, and the forms that act from it. How requests for them arrive is the frontend's.

// Pages are short, and markup reads better whole than written out piece by piece.
#![allow(clippy::format_collect, clippy::format_push_string)]

pub mod action;
pub mod ask;
mod change;
pub mod command;
mod home;
pub mod markup;
pub mod render;
pub mod sequence;
pub mod view;

pub const STYLE: &str = include_str!("style.css");
/// Keyboard navigation over a page.
pub const KEYS: &str = include_str!("keys.js");
