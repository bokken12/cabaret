//! The `CR`s changes add. Finding them reads every file a change touches, which is slow for home to
//! do of every change, so those of each are kept on this device until its base or tip moves.

use std::{fs, io::Write, path::PathBuf};

use cabaret_types::{Cr, FileDiff, Result, RevisionId};
use gix::tempfile::{AutoRemove, ContainingDirectory};
use serde::{Deserialize, Serialize};

use crate::{
    cabaret::{diffs, sides},
    transaction::Change,
};

/// Under the repository's own directory for Cabaret. To be renamed when what counts as a `CR`, or
/// how [`Found`] is stored, changes.
const DIRECTORY: &str = "crs-v2";

/// What was found of one change, in a file of its own.
#[derive(Serialize, Deserialize)]
struct Found {
    base: RevisionId,
    tip: RevisionId,
    crs: Vec<Cr>,
}

/// The `CR`s of every kind `change` adds from its base to its tip; see [`find`].
pub fn added(change: &Change<'_>) -> Result<Vec<Cr>> {
    let (base, tip) = (change.base()?, change.tip);
    let path = path(change)?;
    // Whatever cannot be read, as when a crash cut it short, is found again.
    let found = fs::read(&path).ok().and_then(|text| serde_json::from_slice::<Found>(&text).ok());
    if let Some(found) = found
        && (found.base, found.tip) == (base, tip)
    {
        return Ok(found.crs);
    }
    let found = Found { base, tip, crs: find(change, &diffs(change, &[])?)? };
    let directory = path.parent().expect("it is in a directory");
    fs::create_dir_all(directory)?;
    let mut file = gix::tempfile::new(directory, ContainingDirectory::Exists, AutoRemove::Tempfile)?;
    file.write_all(&serde_json::to_vec(&found)?)?;
    file.persist(&path).map_err(|error| error.error)?;
    Ok(found.crs)
}

/// Where what is found of `change` is kept: by a hash, as its id can be longer than a file's name
/// may, or differ from another's only by case.
fn path(change: &Change<'_>) -> Result<PathBuf> {
    let id = change.id().to_string();
    let hash = gix::objs::compute_hash(gix::hash::Kind::Sha1, gix::objs::Kind::Blob, id.as_bytes())?;
    Ok(change.txn().repo.common_dir().join("cabaret").join(DIRECTORY).join(hash.to_string()))
}

/// The `CR`s of every kind `diffs`, of `change`, add, in file then line order. One on a line
/// that is also removed, but for the whitespace around it, only moved, so is not added.
pub fn find(change: &Change<'_>, diffs: &[FileDiff]) -> Result<Vec<Cr>> {
    let txn = change.txn();
    let roles = change.roles()?;
    let changed = |diff: &FileDiff| -> Result<(Vec<String>, Vec<Cr>)> {
        let (before, after) = sides(txn, diff)?;
        Ok(Cr::changed(diff.file.path(), before.as_ref(), after.as_ref(), &roles))
    };
    // Few files hold any, so the side that would is read alone first.
    let mut added = Vec::new();
    for diff in diffs {
        let Some(after) = diff.after else { continue };
        let path = diff.file.path();
        let after = txn.blob(after, path)?.expect("a changed file is on the side it differs on");
        if !Cr::all(path, &after.data, &roles).is_empty() {
            added.extend(changed(diff)?.1);
        }
    }
    if added.is_empty() {
        return Ok(added);
    }
    let mut removed = Vec::new();
    for diff in diffs {
        removed.extend(changed(diff)?.0);
    }
    // Each removed line accounts for one added, so that a copy is still added.
    added.retain(|cr| match removed.iter().position(|text| *text == cr.text) {
        Some(index) => {
            removed.swap_remove(index);
            false
        }
        None => true,
    });
    Ok(added)
}
