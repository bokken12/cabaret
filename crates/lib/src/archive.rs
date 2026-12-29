//! Moving the logs of quiet changes into origin's archive, and letting go of what this device kept
//! of changes whose logs are there.
//!
//! Any device does it as it syncs. Only what origin holds is archived, and one push takes the logs
//! in and deletes their refs, each only as this device last saw it, so of devices racing one moves
//! them and the others change nothing.

use std::{collections::BTreeSet, process::Command};

use cabaret_types::{ChangeId, ChangeIdRef, DeleteAfterDays, Result, RevisionId};
use gix::{ObjectId, refs::transaction::PreviousValue};

use crate::{
    cabaret::Cabaret,
    transaction::{Transaction, archive, changes_under, days_ago},
};

/// The most logs one push takes in, as each takes a few of the arguments a command can have. The
/// next sync goes on with the rest.
const MOVED_AT_ONCE: usize = 100;

/// A log to take into the archive, and what of its change origin is then to delete.
struct Move {
    change: ChangeId,
    /// The log's head on origin.
    on_origin: ObjectId,
    /// Its head here, which holds all of that.
    head: ObjectId,
    /// The change's branch on origin.
    branch: Option<RevisionId>,
}

impl Cabaret {
    /// Bring each log here level with origin's archive, dropping those the archive holds all of,
    /// and then the branches of the changes whose logs only it has. A log with writes the archive
    /// lacks stays, and pushing it gives it its ref back on origin.
    pub(crate) fn drop_archived(&self) -> Result<()> {
        let repo = self.store.repo.to_thread_local();
        if archive::latest(&repo)?.is_none() {
            return Ok(());
        }
        for change_id in changes_under(&repo, ChangeIdRef::LOG_REF_PREFIX)? {
            self.store.merge_archived_log(&change_id)?;
        }
        for change_id in changes_under(&repo, "refs/heads/")? {
            if repo.try_find_reference(&change_id.log_ref())?.is_none() && archive::head(&repo, &change_id)?.is_some() {
                self.store.drop_archived_branch(&change_id)?;
            }
        }
        Ok(())
    }

    /// Move the log of every quiet change into origin's archive, deleting its ref and the change's
    /// branch on origin, and then here. A change is quiet when, for as long as the config at
    /// its own tip says, it has been archived, its log and its branch have stayed as they are, and
    /// nothing has happened to its forge changes; by default, none ever is. Losing a race to
    /// another device leaves everything as it was, for the next sync to find done.
    pub(crate) fn archive_quiet_logs(&self) -> Result<()> {
        let repo = self.store.repo.to_thread_local();
        let previous = archive::latest(&repo)?;
        let Some((moves, archived)) = self.store.query(|txn| {
            let moves = quiet_logs(txn)?;
            if moves.is_empty() {
                return Ok(None);
            }
            let taken = moves.iter().map(|moved| (moved.change.clone(), (moved.head, moved.branch))).collect();
            let archived = archive::take_in(txn, &taken)?;
            Ok(Some((moves, archived)))
        })?
        else {
            return Ok(());
        };
        let whole = push(&repo, previous, archived, &moves, true)?;
        // Origin may protect a branch from deletion, which is no reason to keep any log.
        if !whole && !push(&repo, previous, archived, &moves, false)? {
            return Ok(());
        }
        repo.reference(archive::ORIGIN_REF, archived.0, PreviousValue::Any, "cabaret: archive")?;
        for Move { change, .. } in &moves {
            for (name, gone) in [(change.origin_log_ref(), true), (change.origin_branch_ref(), whole)] {
                if gone && let Some(tracking) = repo.try_find_reference(&name)? {
                    tracking.delete()?;
                }
            }
        }
        self.drop_archived()
    }
}

/// The logs to archive: of each archived change that nothing has been written to since it went
/// quiet, that no open change is on, and whose branch on origin is just where archiving left it.
/// One that has moved at all, even to what its parent holds, is in use. Also those archived already
/// that a device yet to know of it pushed back.
fn quiet_logs<'txn>(txn: &'txn Transaction<'txn>) -> Result<Vec<Move>> {
    let mut candidates: BTreeSet<ChangeId> = txn.logs()?.into_iter().collect();
    candidates.extend(changes_under(&txn.repo, ChangeIdRef::ORIGIN_LOG_REF_PREFIX)?);
    let mut archived = Vec::new();
    for change_id in candidates {
        if txn.logged(&change_id)?.archived && !txn.reopened_on_origin(&change_id)? {
            archived.push(change_id);
        }
    }
    if archived.is_empty() {
        return Ok(Vec::new());
    }
    let mut under_open = BTreeSet::new();
    for change_id in txn.changes()? {
        let logged = txn.logged(&change_id)?;
        if !logged.archived {
            under_open.extend(logged.parents.iter().cloned());
        }
    }
    let mut moves = Vec::new();
    for change in archived.into_iter().filter(|change| !under_open.contains(change)) {
        let logged = txn.logged(&change)?;
        let head = logged.head().expect("an archived change has a log");
        let branch = txn.origin_branch(&change)?;
        let left = logged.archive_tip.is_some_and(|tip| branch.is_none_or(|branch| branch == tip));
        if !left {
            continue;
        }
        // One whose config cannot be read stays, lest an archived change stop every sync.
        let Ok(config) = txn.change(&change)?.config() else { continue };
        let DeleteAfterDays::Days(days) = config.delete_archived_after_days else { continue };
        if txn.repo.find_commit(head)?.time()?.seconds > days_ago(days) {
            continue;
        }
        // One with a ref here was just pushed, so is on origin as it is here.
        let on_origin = match txn.pointed(&change.log_ref())? {
            Some(own) => own,
            None => txn.pointed(&change.origin_log_ref())?.expect("listed as origin's"),
        };
        moves.push(Move { change, on_origin: on_origin.0, head, branch });
        if moves.len() == MOVED_AT_ONCE {
            break;
        }
    }
    Ok(moves)
}

/// Push `archived` over `previous` as origin's archive, deleting the ref of each log of `moves`
/// and, with `branches`, its change's branch: all of it, or nothing where origin refuses any, as it
/// does where another device got to one first. Returns whether it was done.
fn push(
    repo: &gix::Repository,
    previous: Option<RevisionId>,
    archived: RevisionId,
    moves: &[Move],
    branches: bool,
) -> Result<bool> {
    // Without a value, origin is to have no such ref.
    let previous = previous.map_or_else(String::new, |previous| previous.to_string());
    let mut leases = vec![format!("--force-with-lease={}:{previous}", archive::REF)];
    let mut refspecs = vec![format!("{archived}:{}", archive::REF)];
    for Move { change, on_origin, branch, .. } in moves {
        let branch = branch.filter(|_| branches).map(|branch| (change.branch_ref(), branch.0));
        for (name, at) in [(change.log_ref(), *on_origin)].into_iter().chain(branch) {
            leases.push(format!("--force-with-lease={name}:{at}"));
            refspecs.push(format!(":{name}"));
        }
    }
    let pushed = Command::new("git")
        .arg("--git-dir")
        .arg(repo.common_dir())
        .args(["push", "--porcelain", "--atomic"])
        .args(leases)
        .arg("origin")
        .args(refspecs)
        .output()?;
    let refused = String::from_utf8_lossy(&pushed.stdout).lines().any(|line| line.starts_with("!\t"));
    if !pushed.status.success() && !refused {
        Err(format!("archiving logs on origin failed: {}", String::from_utf8_lossy(&pushed.stderr).trim_end()))?;
    }
    Ok(pushed.status.success())
}
