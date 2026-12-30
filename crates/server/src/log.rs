//! What the server tells whoever runs it, on standard error.

use std::fmt::Display;

use jiff::ZonedDateTime;

/// Log `message` with the time, since a server's log is read long after it is written.
pub fn log(message: impl Display) {
    eprintln!("{} {message}", ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S %:z"));
}
