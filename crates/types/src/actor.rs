use crate::identity::Identity;

/// Who a repository's writes are attributed to and authored by, and whom its pages are rendered
/// for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Actor {
    /// Git's committer as the repository's config names them: someone at their own clone.
    #[default]
    Committer,
    /// Someone a host serving many people from one clone has authenticated.
    Authenticated(Identity),
}
