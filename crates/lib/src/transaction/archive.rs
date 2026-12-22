//! Origin's archive: one ref holding the logs of changes long archived, so that each need not
//! keep a ref of its own there, which every fetch would list. Its commits are written on one
//! another and on the head of every log they take in, which keeps those logs, and all that reading
//! them takes, for as long as the archive is. A commit's tree finds a change's log head by its id.

use std::collections::BTreeMap;

use cabaret_types::{ChangeId, ChangeIdRef, Result, RevisionId, TreeId};
use gix::{
    ObjectId, Repository,
    objs::tree::{Entry, EntryKind},
};

use super::Transaction;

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

/// The archive's latest commit as last fetched; `None` where origin has yet to have one.
pub(crate) fn latest(repo: &Repository) -> Result<Option<RevisionId>> {
    let Some(archive) = repo.try_find_reference(ORIGIN_REF)? else { return Ok(None) };
    Ok(Some(RevisionId(archive.into_fully_peeled_id()?.detach())))
}

/// The head of `id`'s log as the archive holds it; `None` for one it does not.
pub(crate) fn head(repo: &Repository, id: &ChangeIdRef) -> Result<Option<ObjectId>> {
    let Some(archive) = latest(repo)? else { return Ok(None) };
    let tree = repo.find_commit(archive.0)?.tree()?;
    Ok(tree.lookup_entry(path(id)?)?.map(|entry| entry.object_id()))
}

/// A commit of the archive as last fetched with each of `heads` taken in, in place of whatever
/// earlier head of that log it held.
pub(crate) fn take_in(txn: &Transaction<'_>, heads: &BTreeMap<ChangeId, ObjectId>) -> Result<RevisionId> {
    let repo = &txn.repo;
    let latest = latest(repo)?;
    let mut root = match latest {
        Some(latest) => entries(repo, repo.find_commit(latest.0)?.tree_id()?.detach())?,
        None => BTreeMap::new(),
    };
    let mut spread: BTreeMap<String, BTreeMap<String, ObjectId>> = BTreeMap::new();
    for (id, head) in heads {
        let [directory, name] = path(id)?;
        spread.entry(directory).or_default().insert(name, *head);
    }
    for (directory, heads) in spread {
        let mut held = match root.get(&directory) {
            Some(tree) => entries(repo, *tree)?,
            None => BTreeMap::new(),
        };
        held.extend(heads);
        root.insert(directory, write(repo, EntryKind::Commit, held)?);
    }
    let tree = TreeId(write(repo, EntryKind::Tree, root)?);
    let parents = latest.into_iter().chain(heads.values().copied().map(RevisionId)).collect();
    txn.commit(tree, parents, "archive\n")
}

fn entries(repo: &Repository, tree: ObjectId) -> Result<BTreeMap<String, ObjectId>> {
    let tree = repo.find_tree(tree)?;
    let entries = tree.iter().map(|entry| {
        let entry = entry?;
        Ok((entry.filename().to_string(), entry.object_id()))
    });
    entries.collect()
}

/// Written as they are, since a tree editor refuses names that some systems could not check out,
/// such as `aux`, and this tree never is.
fn write(repo: &Repository, kind: EntryKind, entries: BTreeMap<String, ObjectId>) -> Result<ObjectId> {
    let mut entries: Vec<Entry> =
        entries.into_iter().map(|(name, oid)| Entry { mode: kind.into(), filename: name.into(), oid }).collect();
    entries.sort();
    Ok(repo.write_object(&gix::objs::Tree { entries })?.detach())
}
