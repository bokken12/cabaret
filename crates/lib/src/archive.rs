//! Moving the logs of quiet changes into origin's archive, and letting go of what this device kept
//! of changes whose logs are there.
//!
//! Any device does it as it syncs. Only what origin holds is archived, and one push takes the logs
//! in and deletes their refs, each only as this device last saw it, so of devices racing one moves
//! them and the others change nothing.

use std::{collections::BTreeSet, process::Command};

use cabaret_types::{ChangeId, ChangeIdRef, Result, RevisionId, log::LogAction};
use gix::{ObjectId, refs::transaction::PreviousValue};

use crate::{
    cabaret::Cabaret,
    transaction::{Change, Transaction, archive, changes_under, logs_under},
};

/// The most logs one push takes in, as each takes a few of the arguments a command can have. The
/// next sync goes on with the rest.
const MOVED_AT_ONCE: usize = 100;

/// A log to take into the archive, and what of its change origin is then to delete.
struct Move {
    change: ChangeId,
    /// The log's head on origin.
    on_origin: ObjectId,
    /// The head to archive, which holds all of that.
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
        for change_id in logs_under(&repo, ChangeIdRef::LOG_REF_PREFIX)? {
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
    /// branch on origin, and then here. Losing a race to another device leaves everything as it
    /// was, for the next sync to find done.
    pub(crate) fn archive_quiet_logs(&self) -> Result<()> {
        let repo = self.store.repo.to_thread_local();
        let previous = archive::latest(&repo)?;
        let Some((moves, archived)) = self.store.query(|txn| {
            let moves = quiet_logs(txn)?;
            if moves.is_empty() {
                return Ok(None);
            }
            let heads = moves.iter().map(|moved| (moved.change.clone(), moved.head)).collect();
            let archived = archive::take_in(txn, &heads)?;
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
/// quiet, that no open change is on, and whose branch on origin was not pushed past where archiving
/// left it. Also those archived already that a device yet to know of it pushed back.
fn quiet_logs<'txn>(txn: &'txn Transaction<'txn>) -> Result<Vec<Move>> {
    let mut candidates: BTreeSet<ChangeId> = txn.logs()?.into_iter().collect();
    candidates.extend(logs_under(&txn.repo, ChangeIdRef::ORIGIN_LOG_REF_PREFIX)?);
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
    let quiet = txn.quiet_since()?;
    let mut moves = Vec::new();
    for change in archived.into_iter().filter(|change| !under_open.contains(change)) {
        let head = txn.logged(&change)?.head().expect("an archived change has a log");
        // One with a ref here was just pushed, so is on origin as it is here.
        let (on_origin, head) = match txn.pointed(&change.log_ref())? {
            Some(own) if txn.repo.find_commit(head)?.time()?.seconds <= quiet => match with_tip(txn, &change, head)? {
                Some(head) => (own.0, head),
                None => continue,
            },
            Some(_) => continue,
            None => (txn.pointed(&change.origin_log_ref())?.expect("listed as origin's").0, head),
        };
        let branch = txn.pointed(&change.origin_branch_ref())?;
        moves.push(Move { change, on_origin, head, branch });
        if moves.len() == MOVED_AT_ONCE {
            break;
        }
    }
    Ok(moves)
}

/// The head to archive of `change_id`'s log, now ending at `head`: one that says where archiving
/// left the change, and so keeps that once no branch does. An archive that did not say left it
/// where its branch is, or without one where it landed. `None` where its branches here and on
/// origin disagree, so that either could be work the other lacks.
fn with_tip<'txn>(txn: &'txn Transaction<'txn>, change_id: &ChangeIdRef, head: ObjectId) -> Result<Option<ObjectId>> {
    let logged = txn.logged(change_id)?;
    if logged.archive_tip.is_some() {
        return Ok(Some(head));
    }
    let tip = match (txn.branch(change_id)?, txn.pointed(&change_id.origin_branch_ref())?) {
        (Some(here), Some(there)) if txn.is_predecessor(there, here)? => here,
        (Some(here), Some(there)) if txn.is_predecessor(here, there)? => there,
        (Some(_), Some(_)) => return Ok(None),
        (Some(tip), None) | (None, Some(tip)) => tip,
        (None, None) => match logged.landed().filter(|landed| txn.repo.has_object(landed.revision.0)) {
            Some(landed) => landed.revision,
            // Nothing is left to keep.
            None => return Ok(Some(head)),
        },
    };
    let mut change = Change::fold(txn, change_id, tip)?;
    change.record(LogAction::Archive { tip: Some(tip) });
    Ok(Some(change.commit_log()?.0))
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
