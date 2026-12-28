//! Who a request acts as.

use std::{
    collections::HashMap,
    fmt::Write as _,
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

use cabaret_forge::github::OAuthApp;
use cabaret_lib::{Identity, Result};

/// How the server learns who is asking.
pub enum Auth {
    /// It does not: whoever reaches it acts as the clone's git identity, as on one's own device
    /// or a network where everyone is trusted to be that.
    Local,
    /// By having them sign in with GitHub, to act as `github:<login>`.
    GitHub(Sessions),
}

/// How long a sign-in lasts.
pub const LIFETIME: Duration = Duration::from_hours(7 * 24);

/// The cookie holding a signed-in browser's key.
pub const SESSION: &str = "cabaret_session";

/// The cookie a browser on its way to sign in holds, named for the `state` it was told to bring
/// back and holding where it was headed. One per sign-in, so that several tabs can each finish
/// theirs.
pub fn signing_in(state: &str) -> String { format!("cabaret_signing_in_{state}") }

/// Those signed in, each by a key only their browser holds. Kept in memory alone: a restart
/// signs everyone out.
pub struct Sessions {
    pub app: OAuthApp,
    signed_in: Mutex<HashMap<String, (Identity, Instant)>>,
}

/// 32 random bytes as hex: a key too long to guess.
pub fn secret() -> String {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).expect("the system gives random bytes");
    bytes.iter().fold(String::new(), |mut hex, byte| {
        write!(hex, "{byte:02x}").expect("writing to a string cannot fail");
        hex
    })
}

/// The value of the cookie `name` in a `Cookie` header.
pub fn cookie<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value)
}

/// A `Set-Cookie` header giving the browser `name` as `value` for `lifetime`, out of reach of
/// scripts and of requests other sites make. A zero lifetime takes it back.
pub fn set_cookie(name: &str, value: &str, lifetime: Duration) -> String {
    format!("{name}={value}; Path=/; Max-Age={}; HttpOnly; SameSite=Lax", lifetime.as_secs())
}

impl Sessions {
    pub fn new(app: OAuthApp) -> Self { Self { app, signed_in: Mutex::default() } }

    fn signed_in(&self) -> std::sync::MutexGuard<'_, HashMap<String, (Identity, Instant)>> {
        self.signed_in.lock().expect("no holder panics")
    }

    /// Who the browser sending the `Cookie` header `cookies` is signed in as, if anyone still.
    pub fn identity(&self, cookies: &str) -> Option<Identity> {
        let (identity, since) = self.signed_in().get(cookie(cookies, SESSION)?)?.clone();
        (since.elapsed() < LIFETIME).then_some(identity)
    }

    /// Sign in whoever GitHub granted `code` to, returning the header that tells their browser so.
    pub fn sign_in(&self, code: &str) -> Result<String> {
        let identity = self.app.identity(code)?;
        let key = secret();
        let mut signed_in = self.signed_in();
        signed_in.retain(|_, (_, since)| since.elapsed() < LIFETIME);
        signed_in.insert(key.clone(), (identity, Instant::now()));
        Ok(set_cookie(SESSION, &key, LIFETIME))
    }

    /// Sign out the browser sending `cookies`, returning the header that tells it so.
    pub fn sign_out(&self, cookies: &str) -> String {
        if let Some(key) = cookie(cookies, SESSION) {
            self.signed_in().remove(key);
        }
        set_cookie(SESSION, "", Duration::ZERO)
    }
}

/// Who is asking, as far as a request's cookies say.
pub enum Visitor<'a> {
    /// Nobody in particular; see [`Auth::Local`].
    Local,
    /// A page that reached a server without sign-in by a name of its own, and so may be another
    /// site's, pointed at this device to act as whoever opened it.
    Impostor,
    SignedIn(&'a Sessions, Identity),
    /// Someone yet to sign in.
    Stranger(&'a Sessions),
}

/// Whether the `Host` header `host` names the server by address or as `localhost`, as opposed
/// to by a name someone else could point at it.
fn is_address(host: &str) -> bool {
    let name = host.rsplit_once(':').filter(|(_, port)| port.bytes().all(|byte| byte.is_ascii_digit()));
    let name = name.map_or(host, |(name, _)| name).trim_start_matches('[').trim_end_matches(']');
    name == "localhost" || name.parse::<IpAddr>().is_ok()
}

impl Auth {
    /// Who a request sending the `Host` header `host` and the `Cookie` header `cookies` comes
    /// from.
    pub fn visitor(&self, host: &str, cookies: &str) -> Visitor<'_> {
        match self {
            Self::Local if is_address(host) => Visitor::Local,
            Self::Local => Visitor::Impostor,
            Self::GitHub(sessions) => match sessions.identity(cookies) {
                Some(identity) => Visitor::SignedIn(sessions, identity),
                None => Visitor::Stranger(sessions),
            },
        }
    }
}
