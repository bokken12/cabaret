use std::{
    collections::{BTreeMap, BTreeSet},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

use cabaret_config::{ForgeCheck, ForgeCursor, ForgeSyncing, Scope, SyncedAt};
use cabaret_forge::github::{CommitStatus, GitHub, Head, Merge, Merged, PullRequest, StatusState, Updated};
use cabaret_transaction::{Status, carry_review};
use cabaret_types::{
    ChangeId, ChangeIdRef, Landing, Result, Reviewing, RevisionId,
    log::ForgeEvent,
    safeguard::{Safeguard, SafeguardKind},
};
use gix::{
    bstr::{BStr, ByteSlice},
    protocol::handshake::Ref,
    refs::FullName,
    remote::Direction,
};

use crate::cabaret::{Cabaret, land_message};

/// A forge change as its change says it should be, where it is not yet so: edited to match where
/// it `exists`, else opened. An untitled change titles it by its id, as forge changes cannot go
/// untitled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeExport {
    pub change: ChangeId,
    pub exists: bool,
    pub title: String,
    pub parent: ChangeId,
    pub description: Option<String>,
}

/// What landing a change that has a forge change asks of the forge: to merge it into `parent`
/// while its head is still `revision`, by a merge commit with `title` over `message`, or through
/// `parent`'s merge queue where it has one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeMerge {
    pub change: ChangeId,
    pub parent: ChangeId,
    pub revision: RevisionId,
    pub title: String,
    pub message: String,
}

/// What a sync leaves to be said.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Synced {
    /// The synced branches left apart from origin's, each with why.
    pub apart: BTreeMap<ChangeId, String>,
    /// The changes this sync learned the forge had landed by a squash or a rebase; see
    /// [`Merge::squashed`](cabaret_forge::github::Merge::squashed).
    // TODO-someday(joel): landing such a change from here is to be a safeguard, once landing
    // asks a repository that allows no merge commits for a squash.
    pub squashed: BTreeSet<ChangeId>,
}

impl Cabaret {
    /// What landing `change_id` would ask of the forge; `None` when it has no forge change, so
    /// lands here. Whatever would keep it from landing here keeps it from landing there.
    pub fn forge_merge(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<Option<ForgeMerge>> {
        if self.store.query(|txn| Ok(txn.change(change_id)?.forge()?.is_none()))? {
            return Ok(None);
        }
        let parent = self.land_dry_run(change_id, allow)?;
        self.store.query(|txn| {
            let message = land_message(change_id, txn.change(change_id)?);
            let (title, message) = message.split_once("\n\n").expect("a land's message has a trailer under its title");
            Ok(Some(ForgeMerge {
                change: change_id.to_owned(),
                parent,
                revision: txn.change(change_id)?.tip(),
                title: title.to_owned(),
                message: message.to_owned(),
            }))
        })
    }

    /// Land a change by having the forge carry out `merge`. Syncing first gives origin the
    /// change as it is here, since the forge merges what origin has; syncing after imports the
    /// merge, which archives the change, records its land, carries review into the parent, and
    /// brings the parent's branch to it. A forge that queues the merge leaves all of that to the
    /// sync that imports what its queue made of it.
    pub fn land_through_forge(&self, merge: &ForgeMerge) -> Result<Landing> {
        let ForgeMerge { change, parent, revision, title, message } = merge;
        let github = github(&self.reloaded()?)?
            .ok_or_else(|| format!("{change} has a forge change, and nothing here reaches the forge to land it"))?;
        if let Some(reason) = self.sync()?.apart.remove(change) {
            Err(format!("{change} is apart from origin, so the forge cannot land it: {reason}"))?;
        }
        self.store.query(|txn| {
            if txn.change(change)?.tip() != *revision {
                Err(format!("syncing brought {change} commits from origin; land it again once they are reviewed"))?;
            }
            Ok(())
        })?;
        let number = github
            .find(&change.to_string(), true)?
            .ok_or_else(|| format!("{change}'s forge change is not open, so the forge cannot land it"))?;
        let commit = match github.merge(number, *revision, title, message)? {
            Merged::Commit(commit) => commit,
            Merged::Queued => {
                // Imports the queueing, so that the change reads as queued at once.
                self.sync()?;
                return Ok(Landing::Queued { into: parent.clone() });
            }
        };
        self.sync()?;
        self.store.query(|txn| {
            if txn.change(change)?.landed.as_ref().is_none_or(|landed| landed.commit != commit) {
                Err(format!("the forge landed {change} as {commit}, which syncing has yet to record; sync again"))?;
            }
            Ok(Landing::Landed { into: parent.clone() })
        })
    }

    pub fn has_origin(&self) -> bool { self.store.repo.to_thread_local().remote_names().contains(b"origin".as_bstr()) }

    /// Exchange logs and branches with origin, so that both end up having seen every write either
    /// has: fetch origin's, merge each of its logs into the local one, import what its forge
    /// changes have seen happen (see [`Self::import_forge`]), bring each synced branch level with
    /// origin's, push every local log and each synced branch origin is behind on, then tell the
    /// forge what your changes say that it does not (see [`Self::export_forge`]) and whether
    /// each forge change's review lets it land (see [`Self::post_review_checks`]), and record
    /// when it began as [`SyncedAt`].
    /// The synced branches are origin's default branch and the local ones of unarchived changes
    /// with a log; any other is fetched only as `refs/remotes/origin/*`, where a change with no
    /// local branch is read. Returns the synced branches left apart from origin's, each with why,
    /// and the changes it found squashed.
    pub fn sync(&self) -> Result<Synced> {
        let repo = self.store.repo.to_thread_local();
        let mut remote = repo.find_remote("origin")?;
        let logs = format!("{}*", ChangeIdRef::LOG_REF_PREFIX);
        let origin_logs = format!("+{logs}:{}*", ChangeIdRef::ORIGIN_LOG_REF_PREFIX);
        remote.replace_refspecs(["+refs/heads/*:refs/remotes/origin/*", origin_logs.as_str()], Direction::Fetch)?;
        let seen = origin_branches(&repo)?;
        let started = SyncedAt(jiff::Timestamp::now().as_second());
        // Only asked for, so that origin advertises which branch it holds as HEAD.
        let head = gix::refspec::parse("HEAD".into(), gix::refspec::parse::Operation::Fetch)?.to_owned();
        let options = gix::remote::ref_map::Options { extra_refspecs: vec![head], ..Default::default() };
        let fetched = remote
            .connect(Direction::Fetch)?
            .prepare_fetch(gix::progress::Discard, options)?
            .receive(gix::progress::Discard, &gix::interrupt::IS_INTERRUPTED)?;
        // A fetch leaves what origin no longer has as it last was, where a change would go on
        // being read at a branch that is gone.
        let found: BTreeSet<&BStr> =
            fetched.ref_map.mappings.iter().filter_map(|mapping| mapping.local.as_ref()).map(AsRef::as_ref).collect();
        for gone in seen.keys().filter(|branch| !found.contains(branch.as_bstr())) {
            repo.find_reference(gone)?.delete()?;
        }

        for change_id in changes_under(&repo, ChangeIdRef::ORIGIN_LOG_REF_PREFIX)? {
            self.store.merge_origin_log(&change_id)?;
        }
        let mut squashed = self.import_forge()?;

        let mut synced = BTreeSet::new();
        for reference in &fetched.ref_map.remote_refs {
            if let Ref::Symbolic { full_ref_name, target, .. } | Ref::Unborn { full_ref_name, target } = reference
                && full_ref_name == "HEAD"
                && let Some(branch) = target.strip_prefix(b"refs/heads/")
            {
                synced.insert(branch.to_str()?.parse::<ChangeId>()?);
            }
        }
        self.store.query(|txn| {
            for change_id in changes_under(&txn.repo, ChangeIdRef::LOG_REF_PREFIX)? {
                // One with no local branch is read at origin's, so has nothing to bring level.
                if let Some(change) = txn.find(&change_id)?
                    && !change.archived
                    && change.local().is_some()
                {
                    synced.insert(change_id);
                }
            }
            Ok(())
        })?;

        let mut refspecs = vec![format!("{logs}:{logs}")];
        let mut apart = BTreeMap::new();
        for change_id in synced {
            match self.sync_branch(&change_id, seen.get(&change_id.origin_branch_ref()).copied()) {
                Ok(true) => refspecs.push(format!("{0}:{0}", change_id.branch_ref())),
                Ok(false) => {}
                Err(error) => {
                    apart.insert(change_id, format!("{error:?}"));
                }
            }
        }

        // gix cannot push yet.
        let pushed = Command::new("git")
            .arg("--git-dir")
            .arg(repo.common_dir())
            .args(["push", "--porcelain", "origin"])
            .args(&refspecs)
            .output()?;
        apart.extend(refused_branches(&pushed)?);
        // A forge change opened just now is known of at once, so that landing goes through it.
        if self.export_forge()? {
            squashed.extend(self.import_forge()?);
        }
        self.post_review_checks()?;
        cabaret_config::set(&repo, Scope::Local, &started)?;
        Ok(Synced { apart, squashed })
    }

    /// What the review check says of `change_id`'s forge change, whose head is `head`: whether
    /// its review lets it land, and what of it does not. `None` when nothing here can say: it is
    /// no change or has no log, or it is not at `head`, so that its review is of other commits.
    pub fn review_check(&self, change_id: &ChangeIdRef, head: RevisionId) -> Result<Option<CommitStatus>> {
        self.store.query(|txn| {
            let Some(change) = txn.find(change_id)? else { return Ok(None) };
            if change.commit().is_none() || change.tip() != head {
                return Ok(None);
            }
            Ok(Some(match txn.review_left(change_id) {
                Ok(left) if left.is_empty() => CommitStatus::new(StatusState::Success, "reviewed and endorsed"),
                Ok(left) => {
                    // Broken obligations are a fault in the change; anything else waits on people.
                    let broken = left.iter().any(|safeguard| matches!(safeguard, Safeguard::BrokenObligations { .. }));
                    let state = match broken {
                        true => StatusState::Failure,
                        false => StatusState::Pending,
                    };
                    let left: Vec<String> = left.iter().map(ToString::to_string).collect();
                    CommitStatus::new(state, &left.join("; "))
                }
                // Said where the change's people will see it, rather than failing every other's check.
                Err(error) => CommitStatus::new(StatusState::Error, &format!("{error:?}")),
            }))
        })
    }

    /// Post the review check on the head of each of origin's open pull requests where it does not
    /// already say what [`Self::review_check`] does, so that nothing is kept of what was posted.
    /// Only where the repository has asked for it, as [`ForgeCheck`].
    // TODO-someday(joel): a merge queue's candidates need the check of their pull request too.
    fn post_review_checks(&self) -> Result<()> {
        let repo = self.reloaded()?;
        if cabaret_config::get::<ForgeCheck>(&repo)?.unwrap_or_default() == ForgeCheck::Unposted {
            return Ok(());
        }
        let Some(github) = github(&repo)? else { return Ok(()) };
        for Head { head_ref_name, is_cross_repository, commit, status } in github.heads()? {
            // A fork's head branch is no change here.
            if is_cross_repository {
                continue;
            }
            let check = self.review_check(&head_ref_name.parse::<ChangeId>()?, commit)?;
            if let Some(check) = check
                && status.as_ref() != Some(&check)
            {
                github.post_review_check(commit, &check)?;
            }
        }
        Ok(())
    }

    // TODO-someday(joel): say which device imports in the repository's shared config, rather
    // than in each device's own.
    /// Import the history of each of origin's pull requests that has changed since the last
    /// import, or of each open one the first time. Does nothing unless the repository has asked
    /// for it, origin is on a forge Cabaret knows, and something here authenticates to it: one
    /// device imports for everyone, through the logs. Returns the changes it learned were squashed.
    fn import_forge(&self) -> Result<BTreeSet<ChangeId>> {
        let repo = self.reloaded()?;
        if forge_syncing(&repo)? == ForgeSyncing::Off {
            return Ok(BTreeSet::new());
        }
        let Some(github) = github(&repo)? else { return Ok(BTreeSet::new()) };
        let cursor = cabaret_config::get::<ForgeCursor>(&repo)?;
        let updated = github.updated(cursor.map(|cursor| cursor.0))?;
        // Asked of what listing says, which spares fetching a history only to skip it.
        let mut importing = Vec::new();
        // Least recently changed first, so that review is carried across each merge in turn.
        for pull_request in updated.iter().rev() {
            if self.imports(pull_request)? {
                importing.push(pull_request.number);
            }
        }
        let fetched = concurrently(&importing, |&number| {
            let pull_request = github.pull_request(number)?;
            let merge_base = match pull_request.merge()? {
                Some(merge) => Some((merge, github.merge_base(merge.onto, merge.revision)?)),
                None => None,
            };
            Ok((pull_request, merge_base))
        })?;
        let mut histories = Vec::new();
        for (pull_request, merge_base) in &fetched {
            // An archive records the head as the change's tip, which origin's branches no longer
            // lead to once the head branch is deleted.
            // TODO(joel): a head origin no longer has fails the whole sync.
            fetch_revision(&repo, pull_request.head_ref_oid)?;
            if let Some((merge, _)) = merge_base {
                fetch_revision(&repo, merge.commit)?;
                // A squash leaves the head out of what the commit brings.
                fetch_revision(&repo, merge.revision)?;
            }
            histories.push((pull_request, merge_base.map(|(_, merge_base)| merge_base)));
        }
        let squashed = self.import_pull_requests(&histories)?;
        // At or after rather than after: a pull request can change again within the second.
        if let Some(latest) = updated.iter().map(|pull_request| pull_request.at).max() {
            cabaret_config::set(&repo, Scope::Local, &ForgeCursor(latest))?;
        }
        Ok(squashed)
    }

    /// Tell origin's forge what your changes say that their forge changes do not; see
    /// [`Self::forge_exports`]. Runs after pushing, since a forge change needs its branch on
    /// origin, and only where the repository has asked for it: unlike importing, it writes where
    /// people who have never heard of Cabaret will see. Returns whether it opened a forge change.
    fn export_forge(&self) -> Result<bool> {
        let repo = self.reloaded()?;
        match forge_syncing(&repo)? {
            ForgeSyncing::Off | ForgeSyncing::Import => return Ok(false),
            ForgeSyncing::ImportExport => {}
        }
        let Some(github) = github(&repo)? else { return Ok(false) };
        let mut opened = false;
        for ForgeExport { change, exists, title, parent, description } in self.forge_exports()? {
            let (head, base) = (change.to_string(), parent.to_string());
            match exists {
                // Another device may have opened it since the last import.
                false => {
                    if github.find(&head, true)?.is_none() {
                        github.open(&head, &base, &title, description.as_deref())?;
                        opened = true;
                    }
                }
                true => {
                    let number = github
                        .find(&head, false)?
                        .ok_or_else(|| format!("{change} has a forge change that GitHub does not list"))?;
                    github.edit(number, &title, &base, description.as_deref().unwrap_or(""))?;
                }
            }
        }
        Ok(opened)
    }

    /// The repository as it now is on disk: config is otherwise read as of opening, and an
    /// earlier sync may have written it since.
    pub(crate) fn reloaded(&self) -> Result<gix::Repository> {
        let mut repo = self.store.repo.to_thread_local();
        repo.reload()?;
        Ok(repo)
    }

    /// Whether `pull_request` is imported, into the change named for its head branch. One from a
    /// fork is not, and nor is one no longer open unless its change already has a log: a pull
    /// request closed before anything here knew of it is not worth a change of its own.
    pub fn imports(&self, pull_request: &Updated) -> Result<bool> {
        // TODO-someday(joel): a fork's head branch is not on origin, so has no change to be the log of.
        if pull_request.is_cross_repository {
            return Ok(false);
        }
        let change_id: ChangeId = pull_request.head_ref_name.parse()?;
        let known = self.store.repo.to_thread_local().try_find_reference(&change_id.log_ref())?.is_some();
        Ok(pull_request.open || known)
    }

    /// [`Self::import_pull_requests`] of one, returning whether it learned that its merge squashed
    /// the change.
    pub fn import_pull_request(&self, pull_request: &PullRequest, merge_base: Option<RevisionId>) -> Result<bool> {
        Ok(!self.import_pull_requests(&[(pull_request, merge_base)])?.is_empty())
    }

    /// Record each pull request's history in the log of the change named for its head branch,
    /// given with its merge base as [`PullRequest::events`] takes it. Where this is how a log
    /// learns of its merge, the parent records it and review is carried into the parent, as
    /// landing here does both, which takes the merge's revisions to be here. Every history is
    /// recorded before any parent is told: a parent merged in turn, its branch deleted, is a
    /// change only by the archive its own history records. Returns the changes whose merges so
    /// learned of squashed them.
    // TODO(joel): a parent that is no change even then, as one whose branch was deleted with
    // no forge change of its own closed, is never told, and no review is carried into it; it
    // lacks both should its branch come back.
    pub fn import_pull_requests(
        &self,
        pull_requests: &[(&PullRequest, Option<RevisionId>)],
    ) -> Result<BTreeSet<ChangeId>> {
        let mut merges = Vec::new();
        for (pull_request, merge_base) in pull_requests {
            if let Some(merge) = self.record_pull_request(pull_request, *merge_base)? {
                merges.push((pull_request.change()?, pull_request.base_ref_name.parse::<ChangeId>()?, merge));
            }
        }
        let mut squashed = BTreeSet::new();
        for (change_id, parent_id, merge) in merges {
            if self.store.query(|txn| Ok(txn.find(&parent_id)?.is_some()))? {
                self.receive_forge_merge(&change_id, &parent_id, merge)?;
            }
            if merge.squashed {
                squashed.insert(change_id);
            }
        }
        Ok(squashed)
    }

    /// Record `pull_request`'s history in its change's log, returning its merge where this is how
    /// the log learns of it.
    // TODO-someday(joel): a failure between recording the merge and telling the parent leaves it
    // untold and review uncarried, the log by then knowing of the merge; one write of both
    // would not.
    // TODO-someday(joel): two devices importing a merge before either has the other's log each
    // carry review, from what each then knows its reviewers to have left.
    fn record_pull_request(&self, pull_request: &PullRequest, merge_base: Option<RevisionId>) -> Result<Option<Merge>> {
        let change_id = pull_request.change()?;
        let landed = |cabaret: &Self| {
            // The events may be what make it a change, as a merge whose head branch is gone does.
            cabaret.store.query(|txn| {
                let change = txn.find(&change_id)?;
                Ok(change.and_then(|change| Some(change.landed.as_ref()?.commit)))
            })
        };
        let before = landed(self)?;
        // A commit origin's branches no longer lead to, as after a force push, may be gone from it;
        // one that cannot be had is taken for gone, its review being of what the change no longer is.
        let repo = self.store.repo.to_thread_local();
        let lost =
            pull_request.approved().into_iter().filter(|commit| fetch_revision(&repo, *commit).is_err()).collect();
        self.store.import_forge_events(&change_id, &pull_request.events(merge_base, &lost)?)?;
        let Some(merge) = pull_request.merge()?.filter(|merge| Some(merge.commit) != before) else { return Ok(None) };
        Ok((landed(self)? == Some(merge.commit)).then_some(merge))
    }

    /// Have `parent_id` record the forge's `merge` of `change_id` into it, and carry review
    /// across it into a parent still open; see [`carry_review`].
    fn receive_forge_merge(&self, change_id: &ChangeIdRef, parent_id: &ChangeIdRef, merge: Merge) -> Result<()> {
<<<<<<< record-actions
        self.store.transact(&BTreeSet::new(), &[change_id, parent_id], &[], |_txn, [child, parent], []| {
||||||| base
        let logs = [change_id, parent_id];
        self.store.transact(&BTreeSet::new(), &logs, &[], &[], |txn, [child, parent], [], []| {
=======
        let logs = [change_id, parent_id];
        self.store.transact(&BTreeSet::new(), &logs, &[], |txn, [child, parent], []| {
>>>>>>> origin/record-actions
            parent.received.insert(merge.commit, change_id.to_owned());
            // A root has no review to carry into.
            // TODO(joel): nor is any carried into an archived parent, as one merged in turn
            // before either merge was imported: it is measured as its own land left it, where
            // nothing reads as left of it before this merge, so its reviewers read the child's
            // work again in it.
            if parent.is_root() || parent.archived {
                return Ok(());
            }
            carry_review(child, parent, merge.onto)
        })
    }

    /// What exporting would do: for each open change you own that lands into one parent, open
    /// its forge change once it is up for review, or bring that forge change's title, parent and
    /// description level with it. A forge event folds after every write that did not see it, so a change
    /// differs from its forge change only by writes made knowing what the forge had.
    pub fn forge_exports(&self) -> Result<Vec<ForgeExport>> {
        self.store.query(|txn| {
            let you = txn.identity()?;
            let mut exports = Vec::new();
            for id in changes_under(&txn.repo, ChangeIdRef::LOG_REF_PREFIX)? {
                let Some(change) = txn.find(&id)? else { continue };
                // TODO-someday(joel): a change with several parents has no one branch to be its base.
                let [parent] = change.parents.iter().collect::<Vec<_>>()[..] else { continue };
                if change.archived || !change.owners.contains(&you) {
                    continue;
                }
                // A forge change needs a branch for its base.
                let Some(base) = txn.find(parent)? else { continue };
                let title = change.title.clone().unwrap_or_else(|| id.to_string());
                let forge = change.forge()?;
                let behind = match &forge {
                    None => {
                        change.reviewing != Reviewing::None
                            // A forge change must add something to its parent.
                            && !txn.is_predecessor(change.tip(), base.tip())?
                    }
                    Some(forge) => {
                        forge.title.as_ref() != Some(&title)
                            || forge.parents != change.parents
                            || forge.description != change.description
                    }
                };
                if behind {
                    exports.push(ForgeExport {
                        exists: forge.is_some(),
                        title,
                        parent: parent.clone(),
                        description: change.description.clone(),
                        change: id,
                    });
                }
            }
            Ok(exports)
        })
    }

    /// Record in `change_id`'s log those of `events`, from its forge change's history, that it
    /// does not yet hold.
    pub fn import_forge_events(&self, change_id: &ChangeIdRef, events: &[ForgeEvent]) -> Result<()> {
        self.store.import_forge_events(change_id, events)
    }

    /// Bring `change_id`'s branch level with origin's as last fetched, returning whether origin's
    /// is then behind and so wants pushing. A branch origin is ahead of fast-forwards. One that
    /// both have committed to takes origin's by a merge, committed with any conflicts as a rebase
    /// commits them. One whose history origin rewrote follows it when origin's branch as `seen`
    /// before the fetch held everything the local one does, so that nothing is left behind, and
    /// otherwise fails: that was done with git, and is fixed with git. It also fails, moving
    /// nothing, rather than move a workspace with uncommitted changes, which is left behind
    /// origin until they are committed.
    // TODO-someday(joel): a fetch by another tool between the rewrite and this sync leaves `seen`
    // already rewritten, and the branch is merged with what origin dropped; telling needs a
    // record of our own.
    // TODO-someday(joel): a local branch rewritten with git reads as one both have committed to,
    // and is merged; telling needs a record of the tip this repository last pushed.
    fn sync_branch(&self, change_id: &ChangeIdRef, seen: Option<RevisionId>) -> Result<bool> {
        let repo = self.store.repo.to_thread_local();
        let Some(origin) = repo.try_find_reference(&change_id.origin_branch_ref())? else {
            // TODO(joel): a branch deleted on origin under an open change is pushed back, reading
            // as one never pushed; `seen` tells the two apart, but not whether the deletion was
            // meant to end the change, which archiving says.
            return Ok(repo.try_find_reference(&change_id.branch_ref())?.is_some());
        };
        let origin = RevisionId(origin.into_fully_peeled_id()?.detach());
<<<<<<< record-actions
        self.store.transact(&BTreeSet::new(), &[change_id], &[], |txn, [change], []| {
            // Only the default branch is synced without a local branch, which it is to have
            // from the first sync on.
            let Some(tip) = change.local() else {
                change.keep_local();
                return Ok(false);
            };
            if txn.is_predecessor(origin, tip)? {
                return Ok(tip != origin);
||||||| base
        if !local {
            let insert = BranchOp::Insert { id: change_id, tip: origin };
            self.store.transact(&BTreeSet::new(), &[], &[insert], &[], |_txn, [], [_branch], []| Ok(()))?;
            return Ok(false);
        }
        self.store.transact(&BTreeSet::new(), &[], &[BranchOp::Update(change_id)], &[], |txn, [], [branch], []| {
            if txn.is_predecessor(origin, branch.tip)? {
                return Ok(branch.tip != origin);
=======
        if !local {
            let insert = BranchOp::Insert { id: change_id, tip: origin };
            self.store.transact(&BTreeSet::new(), &[], &[insert], |_txn, [], [_branch]| Ok(()))?;
            return Ok(false);
        }
        self.store.transact(&BTreeSet::new(), &[], &[BranchOp::Update(change_id)], |txn, [], [branch]| {
            if txn.is_predecessor(origin, branch.tip)? {
                return Ok(branch.tip != origin);
>>>>>>> origin/record-actions
            }
            let behind = txn.is_predecessor(tip, origin)?;
            let rewritten = match seen {
                Some(seen) if !behind && !txn.is_predecessor(seen, origin)? => {
                    if !txn.is_predecessor(tip, seen)? {
                        Err(
                            "origin rewrote its history, and this branch has commits origin never had; fix it with git",
                        )?;
                    }
                    true
                }
                _ => false,
            };
            if let Some(workspace) = change.workspace()?
                && txn.workspace(workspace.to_ref())?.status()? != Status::Clean
            {
                // TODO-someday(joel): offer syncing as the next step of a change left behind.
                Err(format!("behind origin: workspace {workspace} has uncommitted changes"))?;
            }
            if rewritten {
                change.move_to(origin);
                return Ok(false);
            }
            // TODO-someday(joel): two repositories merging the same pair write different commits,
            // and so merge once more; a commit written from its parents alone would be the same.
            let theirs: ChangeId = format!("origin/{change_id}").parse()?;
            change.merge_at(&theirs, origin, "sync")?;
            Ok(!behind)
        })
    }
}

/// How many requests importing keeps in flight: each waits mostly on GitHub, and a first import
/// asks for every open pull request's history.
const CONCURRENCY: usize = 16;

/// `fetch` of each of `items`, in their order, `CONCURRENCY` at a time.
fn concurrently<T: Sync, U: Send>(items: &[T], fetch: impl Fn(&T) -> Result<U> + Sync) -> Result<Vec<U>> {
    let next = AtomicUsize::new(0);
    let mut fetched: Vec<(usize, Result<U>)> = thread::scope(|scope| {
        let workers: Vec<_> = (0..CONCURRENCY.min(items.len()))
            .map(|_| {
                scope.spawn(|| {
                    let mut fetched = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(index) else { break };
                        fetched.push((index, fetch(item)));
                    }
                    fetched
                })
            })
            .collect();
        workers.into_iter().flat_map(|worker| worker.join().expect("a fetch panicked")).collect()
    });
    fetched.sort_by_key(|(index, _)| *index);
    fetched.into_iter().map(|(_, fetched)| fetched).collect()
}

fn forge_syncing(repo: &gix::Repository) -> Result<ForgeSyncing> {
    Ok(cabaret_config::get::<ForgeSyncing>(repo)?.unwrap_or_default())
}

/// Origin's repository on GitHub; `None` when origin is not there, or nothing here authenticates
/// to it.
fn github(repo: &gix::Repository) -> Result<Option<GitHub>> {
    let Some(url) = repo.find_remote("origin")?.url(Direction::Fetch).map(|url| url.to_bstring().to_string()) else {
        return Ok(None);
    };
    let Some((owner, name)) = GitHub::repository(&url) else { return Ok(None) };
    GitHub::connect(owner, name)
}

/// Have `revision` here, fetching it from origin unless a branch already brought it. The log of a
/// change it landed keeps it from then on.
fn fetch_revision(repo: &gix::Repository, revision: RevisionId) -> Result<()> {
    if repo.has_object(revision.0) {
        return Ok(());
    }
    // A merge into a branch origin has since deleted is on none of the branches fetched.
    let fetched = Command::new("git")
        .arg("--git-dir")
        .arg(repo.common_dir())
        .args(["fetch", "--quiet", "origin"])
        .arg(revision.to_string())
        .output()?;
    if !fetched.status.success() {
        Err(format!(
            "fetching {revision} from origin failed: {}",
            String::from_utf8_lossy(&fetched.stderr).trim_end()
        ))?;
    }
    Ok(())
}

/// Origin's branches as last fetched, by the ref each is kept at. Its `HEAD`, which only names
/// one of them, is left out.
fn origin_branches(repo: &gix::Repository) -> Result<BTreeMap<FullName, RevisionId>> {
    let mut branches = BTreeMap::new();
    for reference in repo.references()?.prefixed("refs/remotes/origin/")? {
        let reference = reference?;
        if let Some(tip) = reference.target().try_id() {
            branches.insert(reference.name().to_owned(), RevisionId(tip.to_owned()));
        }
    }
    Ok(branches)
}

/// The branches a `git push --porcelain` was refused, each with origin's reason, such as a
/// protected branch or a push that raced another. The other refs of a push still land, so a
/// refused branch is one more left apart. A refused log, or a push that failed without refusing
/// any ref, is an error.
fn refused_branches(pushed: &Output) -> Result<BTreeMap<ChangeId, String>> {
    let mut refused = BTreeMap::new();
    for line in pushed.stdout.to_str()?.lines() {
        let Some(rejected) = line.strip_prefix("!\t") else { continue };
        let (refs, reason) = rejected.split_once('\t').ok_or_else(|| format!("unreadable push result: {line}"))?;
        let (_, to) = refs.split_once(':').ok_or_else(|| format!("unreadable push result: {line}"))?;
        let Some(branch) = to.strip_prefix("refs/heads/") else { Err(format!("origin refused {to}: {reason}"))? };
        refused.insert(branch.parse()?, format!("origin refused it: {reason}"));
    }
    if !pushed.status.success() && refused.is_empty() {
        Err(format!("pushing to origin failed: {}", String::from_utf8_lossy(&pushed.stderr).trim_end()))?;
    }
    Ok(refused)
}

/// The changes named by the refs under `prefix`.
pub(crate) fn changes_under(repo: &gix::Repository, prefix: &str) -> Result<Vec<ChangeId>> {
    let mut changes = Vec::new();
    for reference in repo.references()?.prefixed(prefix)? {
        let name = reference?.name().as_bstr().to_str()?.to_owned();
        changes.push(name.strip_prefix(prefix).expect("listed by this prefix").parse()?);
    }
    Ok(changes)
}
