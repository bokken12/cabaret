//! Origin's archive: one ref holding the logs of changes long archived, so that each need not
//! keep a ref of its own there, which every fetch would list. Its commits are written on one
//! another and on the head of every log they take in, which keeps those logs, and all that reading
//! them takes, for as long as the archive is. A commit's tree finds a change's log head by its id.

use cabaret_types::{ChangeIdRef, Result};
use gix::{ObjectId, Repository};

/// Where origin keeps it.
pub(crate) const REF: &str = "refs/cabaret/archive";
/// It as last fetched. Only what origin holds is archived, so there is none of this repository's
/// own.
pub(crate) const ORIGIN_REF: &str = "refs/cabaret/remotes/origin/archive";

/// Where in the archive's tree `id`'s log head is: spread over directories by hash, as a flat tree
/// is written whole for each change taken in. A `:`, which no ref's name holds, stands for `/`,
/// lest the change `a` be in the way of `a/b`.
fn path(id: &ChangeIdRef) -> Result<[String; 2]> {
    let name = id.to_string();
    let hash = gix::objs::compute_hash(gix::hash::Kind::Sha1, gix::objs::Kind::Blob, name.as_bytes())?;
    Ok([format!("{:02x}", hash.first_byte()), name.replace('/', ":")])
}

/// The head of `id`'s log as the archive holds it; `None` for one it does not.
pub(crate) fn head(repo: &Repository, id: &ChangeIdRef) -> Result<Option<ObjectId>> {
    let Some(archive) = repo.try_find_reference(ORIGIN_REF)? else { return Ok(None) };
    let tree = archive.into_fully_peeled_id()?.object()?.peel_to_tree()?;
    Ok(tree.lookup_entry(path(id)?)?.map(|entry| entry.object_id()))
}
