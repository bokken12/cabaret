use crate::identity::Identity;

/// Whom a repository's pages are rendered for, and who its writes, if any, are attributed to and
/// authored by.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Actor {
    /// Git's committer as the repository's config names them: someone at their own clone.
    #[default]
    Committer,
    /// Someone a host serving many people from one clone has authenticated.
    Authenticated(Identity),
    /// Someone whose perspective another only looks from, and so as whom nothing may be written.
    Viewer(Identity),
}
