use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

use cabaret_config::{ForgeCheck, ForgeCursor, ForgeSyncing, Scope, SyncedAt};
use cabaret_forge::github::{CommitStatus, GitHub, Head, Merge, Merged, Posting, PullRequest, StatusState, Updated};
use cabaret_types::{
    ChangeId, ChangeIdRef, Error, ForgeChangeId, Landing, Result, Reviewing, RevisionId,
    log::{ForgeEvent, LogAction},
    safeguard::{Safeguard, SafeguardKind},
};
use gix::{
    bstr::{BStr, ByteSlice},
    protocol::handshake::Ref,
    refs::{FullName, transaction::PreviousValue},
    remote::{Direction, fetch::RefMap},
};

use crate::{
    cabaret::{Cabaret, land_message},
    review::carry_review,
    transaction::{Change, ChangeOp, ForgeChange, ForgeState, Status, archive, changes_under, peeled},
};

/// The most review checks one sync posts: GitHub takes 500 such writes an hour, and a server
/// syncs about once a minute.
const CHECKS_PER_SYNC: usize = 8;

/// What brings a change's forge change level with it, where it is not yet so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeExport {
    pub change: ChangeId,
    pub write: ForgeWrite,
}

/// What an export does to a forge change, given as the log has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForgeWrite {
    Open(ForgeFields),
    /// Set its fields, first reopening it if it is closed.
    Edit(ForgeChange, ForgeFields),
    Close(ForgeChange),
}

/// What a change says its forge change should hold. An untitled change titles it by its id, as
/// forge changes cannot go untitled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeFields {
    pub title: String,
    pub parent: ChangeId,
    pub description: Option<String>,
}

/// A field of a forge change that an export writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub field: &'static str,
    /// What the forge had; `None` in a forge change being opened.
    pub from: Option<String>,
    pub to: String,
}

impl ForgeExport {
    /// The fields it alters.
    pub fn edits(&self) -> Vec<Edit> {
        let (forge, ForgeFields { title, parent, description }) = match &self.write {
            ForgeWrite::Open(fields) => (None, fields),
            ForgeWrite::Edit(forge, fields) => (Some(forge), fields),
            ForgeWrite::Close(_) => return Vec::new(),
        };
        let or_blank = |text: &Option<String>| text.clone().unwrap_or_default();
        let bases = |forge: &ForgeChange| forge.parents.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
        let fields = [
            Edit { field: "title", from: forge.map(|forge| or_blank(&forge.title)), to: title.clone() },
            Edit { field: "base", from: forge.map(bases), to: parent.to_string() },
            Edit {
                field: "description",
                from: forge.map(|forge| or_blank(&forge.description)),
                to: or_blank(description),
            },
        ];
        fields.into_iter().filter(|edit| edit.from.as_ref() != Some(&edit.to)).collect()
    }

    /// What it does to its change's forge change, `number` being that once written.
    pub fn verb(&self, number: Option<ForgeChangeId>) -> String {
        let (verb, known) = match &self.write {
            ForgeWrite::Open(_) => ("open", None),
            ForgeWrite::Edit(forge, _) if forge.state == ForgeState::Closed => ("reopen", forge.number),
            ForgeWrite::Edit(forge, _) => ("edit", forge.number),
            ForgeWrite::Close(forge) => ("close", forge.number),
        };
        number.or(known).map_or_else(|| format!("{verb} for"), |number| format!("{verb} #{number} for"))
    }
}

/// In a line, whatever its description holds.
impl fmt::Display for ForgeExport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.verb(None), self.change)?;
        for Edit { field, from, to } in self.edits() {
            write!(f, ", {field} ")?;
            if let Some(from) = from {
                write!(f, "{from:?} -> ")?;
            }
            write!(f, "{to:?}")?;
        }
        Ok(())
    }
}

/// An attempt to write to the forge.
#[derive(Debug)]
pub struct Exported<'a> {
    pub export: &'a ForgeExport,
    /// The forge change written to, or why none was.
    pub outcome: std::result::Result<ForgeChangeId, &'a Error>,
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

/// What importing learned the forge had made of the changes imported.
#[derive(Default)]
struct Imported {
    squashed: BTreeSet<ChangeId>,
    /// Those someone has endorsed who had not before.
    endorsed: BTreeSet<ChangeId>,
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
            let message = land_message(txn.change(change_id)?);
            let (title, message) = message.split_once("\n\n").expect("a land's message has a trailer under its title");
            Ok(Some(ForgeMerge {
                change: change_id.to_owned(),
                parent,
                revision: txn.tip(change_id)?,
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
            if txn.tip(change)? != *revision {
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
            if txn.logged(change)?.landed().map(|landed| landed.commit) != Some(commit) {
                Err(format!("the forge landed {change} as {commit}, which syncing has yet to record; sync again"))?;
            }
            Ok(Landing::Landed { into: parent.clone() })
        })
    }

    pub fn has_origin(&self) -> bool { self.store.repo.to_thread_local().remote_names().contains(b"origin".as_bstr()) }

    /// Exchange logs and branches with origin, so that both end up having seen every write either
    /// has: fetch origin's, forgetting what it no longer has, merge each of its logs into the
    /// local one, drop what its archive holds (see [`Self::drop_archived`]), import what its forge
    /// changes have seen happen (see [`Self::import_forge`]), bring each synced branch level with
    /// origin's, push every local log and each synced branch origin is behind on, then tell the
    /// forge what your changes say that it does not (see [`Self::export_forge`]) and whether each
    /// forge change's review lets it land (see [`Self::post_review_checks`]), move the logs of
    /// quiet changes to origin's archive (see [`Self::archive_quiet_logs`]), and record when it
    /// began as [`SyncedAt`].
    /// The synced branches are, of those here or held by a workspace, origin's default branch and
    /// those of changes with a log that are open or pushed past where archiving left them; any
    /// other is fetched only as `refs/remotes/origin/*`.
    /// Every branch here that origin has all of then goes, unless a workspace holds it. Returns the
    /// synced branches left apart from origin's, each with why, and the changes it found squashed.
    /// Syncs of a repository take turns, as one is refused the refs another moves while it fetches.
    pub fn sync(&self) -> Result<Synced> {
        let _turn = self.store.lock_sync()?;
        let repo = self.store.repo.to_thread_local();
        let mut remote = repo.find_remote("origin")?;
        let logs = format!("{}*", ChangeIdRef::LOG_REF_PREFIX);
        let origin_logs = format!("+{logs}:{}*", ChangeIdRef::ORIGIN_LOG_REF_PREFIX);
        // A pattern, as gix takes a ref named in full for one origin must have.
        let archived = format!("+{}*:{}*", archive::REF, archive::ORIGIN_REF);
        let refspecs = ["+refs/heads/*:refs/remotes/origin/*", &origin_logs, &archived];
        remote.replace_refspecs(refspecs, Direction::Fetch)?;
        let seen = origin_branches(&repo)?;
        let started = SyncedAt(jiff::Timestamp::now().as_second());
        // Only asked for, so that origin advertises which branch it holds as HEAD.
        let head = gix::refspec::parse("HEAD".into(), gix::refspec::parse::Operation::Fetch)?.to_owned();
        let options = gix::remote::ref_map::Options { extra_refspecs: vec![head], ..Default::default() };
        let connection = remote.connect(Direction::Fetch)?;
        let fetch = connection.prepare_fetch(gix::progress::Discard, options)?;
        // Before receiving, as a branch once named `a` is in the way of one now named `a/b`.
        prune_origin(&repo, fetch.ref_map())?;
        let fetched = fetch.receive(gix::progress::Discard, &gix::interrupt::IS_INTERRUPTED)?;

        for change_id in changes_under(&repo, ChangeIdRef::ORIGIN_LOG_REF_PREFIX)? {
            self.store.merge_origin_log(&change_id)?;
        }
        // Before pushing, which would give back its ref to every log another device archived.
        self.drop_archived()?;
        let Imported { mut squashed, endorsed } = self.import_forge()?;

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
            // One neither here nor in a workspace is read from origin's, so has nothing to bring level.
            let mut here: BTreeSet<ChangeId> = changes_under(&txn.repo, "refs/heads/")?.into_iter().collect();
            for workspace in txn.workspaces()? {
                here.extend(txn.workspace(workspace.to_ref())?.change().cloned());
            }
            synced.retain(|change_id| here.contains(change_id));
            for change_id in here {
                let logged = txn.logged(&change_id)?;
                if logged.exists() && (!logged.archived || txn.pushed_past(&change_id)?) {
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

        for change_id in endorsed {
            if let Err(error) = self.open_endorsed(&change_id) {
                apart.entry(change_id).or_insert_with(|| format!("opening it to review by all failed: {error:?}"));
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
        if !self.store.query(|txn| txn.git_operating())? {
            // Going by what origin has now, as a branch it deleted is still remembered as it was.
            let on_origin = tracked(&fetched.ref_map);
            for change_id in changes_under(&repo, "refs/heads/")? {
                if on_origin.contains(change_id.origin_branch_ref().as_bstr()) {
                    self.store.drop_level_branch(&change_id)?;
                }
            }
        }
        // What was opened, closed or reopened just now is known of at once, so that landing goes
        // through it, and a later write here is made knowing of it.
        if self.export_forge()? {
            squashed.extend(self.import_forge()?.squashed);
        }
        self.post_review_checks()?;
        self.archive_quiet_logs()?;
        cabaret_config::set(&repo, Scope::Local, &started)?;
        maintain(&repo)?;
        Ok(Synced { apart, squashed })
    }

    /// What the review check says of `change_id`'s forge change, whose head is `head`: whether
    /// its review lets it land, and what of it does not. `None` when nothing here can say: the
    /// change has no log, or its branch is not at `head`, so that its review is of other commits.
    pub fn review_check(&self, change_id: &ChangeIdRef, head: RevisionId) -> Result<Option<CommitStatus>> {
        self.store.query(|txn| {
            if !txn.logged(change_id)?.exists() || txn.tip(change_id)? != head {
                return Ok(None);
            }
            Ok(Some(match txn.change(change_id).and_then(Change::review_left) {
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
    /// A draft without one is left so.
    /// It stops at [`CHECKS_PER_SYNC`], or once GitHub takes no more, leaving the rest to later
    /// syncs. Only where the repository has asked for it, as [`ForgeCheck`].
    // TODO-someday(joel): a merge queue's candidates need the check of their pull request too.
    fn post_review_checks(&self) -> Result<()> {
        let repo = self.reloaded()?;
        if cabaret_config::get::<ForgeCheck>(&repo)?.unwrap_or_default() == ForgeCheck::Unposted {
            return Ok(());
        }
        let Some(github) = github(&repo)? else { return Ok(()) };
        let mut heads = github.heads()?;
        // What is wrong misleads, where what is missing only keeps people waiting.
        heads.sort_by_key(|head| head.status.is_none());
        let mut posted = 0;
        for Head { head_ref_name, is_cross_repository, is_draft, commit, status } in heads {
            // A fork's head branch is no change here.
            if is_cross_repository {
                continue;
            }
            // Nobody waits on the review of a draft, but what was said before it became one is kept
            // right, so that marking it ready brings back nothing stale.
            if is_draft && status.is_none() {
                continue;
            }
            let check = self.review_check(&head_ref_name.parse::<ChangeId>()?, commit)?;
            if let Some(check) = check
                && status.as_ref() != Some(&check)
            {
                match github.post_review_check(commit, &check)? {
                    Posting::Posted => posted += 1,
                    Posting::RateLimited => break,
                }
                if posted == CHECKS_PER_SYNC {
                    break;
                }
            }
        }
        Ok(())
    }

    // TODO-someday(joel): say which device imports in the repository's shared config, rather
    // than in each device's own.
    /// Import the history of each of origin's pull requests that has changed since the last
    /// import, or of each open one the first time. Does nothing unless the repository has asked
    /// for it, origin is on a forge Cabaret knows, and something here authenticates to it: one
    /// device imports for everyone, through the logs.
    fn import_forge(&self) -> Result<Imported> {
        let repo = self.reloaded()?;
        if forge_syncing(&repo)? == ForgeSyncing::Off {
            return Ok(Imported::default());
        }
        let Some(github) = github(&repo)? else { return Ok(Imported::default()) };
        let mut imported = Imported::default();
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
        for (pull_request, merge_base) in fetched {
            if let Some((merge, _)) = merge_base {
                fetch_revision(&repo, merge.commit)?;
                // A squash leaves the head out of what the commit brings.
                fetch_revision(&repo, merge.revision)?;
            }
            let change_id = pull_request.change()?;
            let endorsers = || self.store.query(|txn| Ok(txn.logged(&change_id)?.endorsers.clone()));
            let before = endorsers()?;
            let squashed = self.import_pull_request(&pull_request, merge_base.map(|(_, merge_base)| merge_base))?;
            if !endorsers()?.is_subset(&before) {
                imported.endorsed.insert(change_id.clone());
            }
            if squashed {
                imported.squashed.insert(change_id);
            }
        }
        // At or after rather than after: a pull request can change again within the second.
        if let Some(latest) = updated.iter().map(|pull_request| pull_request.at).max() {
            cabaret_config::set(&repo, Scope::Local, &ForgeCursor(latest))?;
        }
        Ok(imported)
    }

    /// Weigh opening `change_id` to review by all, as endorsing it here would have, now that an
    /// import brought an endorsement of it. It takes having the change's branch and its parents',
    /// so waits for them to be synced.
    pub fn open_endorsed(&self, change_id: &ChangeIdRef) -> Result<()> {
        // One closed since may have no branch left to weigh.
        if self.store.query(|txn| Ok(txn.logged(change_id)?.archived))? {
            return Ok(());
        }
        self.store.update(&BTreeSet::new(), change_id, |_txn, change| change.open_to_all())
    }

    /// Tell origin's forge what changes here say that their forge changes do not; see
    /// [`Self::forge_exports`]. Runs after pushing, since a forge change needs its branch on
    /// origin, and only where the repository has asked for it: unlike importing, it writes where
    /// people who have never heard of Cabaret will see. Returns whether it opened, closed or
    /// reopened a forge change.
    fn export_forge(&self) -> Result<bool> {
        let repo = self.reloaded()?;
        match forge_syncing(&repo)? {
            ForgeSyncing::Off | ForgeSyncing::Import => return Ok(false),
            ForgeSyncing::ImportExport | ForgeSyncing::ImportExportAll => {}
        }
        let Some(github) = github(&repo)? else { return Ok(false) };
        let mut moved = false;
        for export in self.forge_exports()? {
            let written = self.write_export(&github, &export);
            if let Some(outcome) = written.as_ref().map(|number| *number).transpose() {
                (self.on_export)(&Exported { export: &export, outcome });
            }
            let edited = matches!(&export.write, ForgeWrite::Edit(forge, _) if forge.state == ForgeState::Open);
            moved |= written?.is_some() && !edited;
        }
        Ok(moved)
    }

    /// Carry out `export`, returning the forge change written to; `None` when there was nothing to
    /// write, another device having opened it since the last import.
    // TODO-someday(joel): a forge refuses to reopen a forge change whose branch was since
    // rewritten; another is to be opened instead.
    fn write_export(
        &self,
        github: &GitHub,
        ForgeExport { change, write }: &ForgeExport,
    ) -> Result<Option<ForgeChangeId>> {
        let head = change.to_string();
        let number = |forge: &ForgeChange| match forge.number {
            Some(number) => Ok(number),
            None => github
                .find(&head, false)?
                .ok_or_else(|| Error::from(format!("{change} has a forge change that GitHub does not list"))),
        };
        Ok(Some(match write {
            ForgeWrite::Open(ForgeFields { title, parent, description }) => {
                if github.find(&head, true)?.is_some() {
                    return Ok(None);
                }
                github.open(&head, &parent.to_string(), title, description.as_deref())?
            }
            ForgeWrite::Edit(forge, ForgeFields { title, parent, description }) => {
                let number = number(forge)?;
                if forge.state == ForgeState::Closed {
                    self.push_tip(change)?;
                    github.reopen(number)?;
                }
                github.edit(number, title, &parent.to_string(), description.as_deref().unwrap_or(""))?;
                number
            }
            ForgeWrite::Close(forge) => {
                let number = number(forge)?;
                self.push_tip(change)?;
                github.close(number)?;
                number
            }
        }))
    }

    /// Bring origin's branch of `change_id` up to its tip, or back if origin deleted it. Syncing
    /// pushes neither the branch of an archived change nor one deleted there, but a forge says
    /// a closed forge change was left where origin's branch is, which short of the tip would read
    /// as the change having been pushed past, and reopens none without its branch.
    pub fn push_tip(&self, change_id: &ChangeIdRef) -> Result<()> {
        let tip = self.store.query(|txn| {
            let tip = txn.tip(change_id)?;
            let beyond = match txn.origin_branch(change_id)? {
                Some(origin) => origin != tip && txn.is_predecessor(tip, origin)?,
                None => false,
            };
            Ok((!beyond).then_some(tip))
        })?;
        let Some(tip) = tip else { return Ok(()) };
        let pushed = Command::new("git")
            .arg("--git-dir")
            .arg(self.store.repo.to_thread_local().common_dir())
            .args(["push", "--porcelain", "origin"])
            .arg(format!("{tip}:{}", change_id.branch_ref()))
            .output()?;
        if let Some((_, reason)) = refused_branches(&pushed)?.pop_first() {
            Err(format!("pushing {change_id} to origin failed: {reason}"))?;
        }
        Ok(())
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
        let known = self.store.query(|txn| Ok(txn.logged(&change_id)?.exists()))?;
        Ok(pull_request.open || known)
    }

    /// Record `pull_request`'s history in the log of the change named for its head branch.
    /// `merge_base` is as [`PullRequest::events`] takes it. Where this is how the log learns of
    /// its merge, the parent records it and review is carried into the parent, as landing here
    /// does both, which takes the merge's revisions to be here. Returns whether the merge so learned of squashed the
    /// change.
    // TODO-someday(joel): a failure between recording the merge and telling the parent leaves it
    // untold and review uncarried, the log by then knowing of the merge; one write of both
    // would not.
    // TODO-someday(joel): two devices importing a merge before either has the other's log each
    // carry review, from what each then knows its reviewers to have left.
    pub fn import_pull_request(&self, pull_request: &PullRequest, merge_base: Option<RevisionId>) -> Result<bool> {
        let change_id = pull_request.change()?;
        let landed = |cabaret: &Self| {
            cabaret.store.query(|txn| Ok(txn.logged(&change_id)?.landed().map(|landed| landed.commit)))
        };
        let before = landed(self)?;
        // A commit origin's branches no longer lead to, as after a force push, may be gone from it;
        // one that cannot be had is taken for gone, its review being of what the change no longer is.
        let repo = self.store.repo.to_thread_local();
        let lost =
            pull_request.recorded().into_iter().filter(|commit| fetch_revision(&repo, *commit).is_err()).collect();
        self.store.import_forge_events(&change_id, &pull_request.events(merge_base, &lost)?)?;
        let Some(merge) = pull_request.merge()?.filter(|merge| Some(merge.commit) != before) else { return Ok(false) };
        if landed(self)? != Some(merge.commit) {
            return Ok(false);
        }
        self.receive_forge_merge(&change_id, &pull_request.base_ref_name.parse::<ChangeId>()?, merge)?;
        Ok(merge.squashed)
    }

    /// Have `parent_id` record the forge's `merge` of `change_id` into it, and carry review
    /// across it; see [`carry_review`]. Both are read as the merge left them, since neither branch
    /// need have caught up with it, or be here at all.
    fn receive_forge_merge(&self, change_id: &ChangeIdRef, parent_id: &ChangeIdRef, merge: Merge) -> Result<()> {
        let logs =
            [ChangeOp::Log { id: change_id, tip: merge.revision }, ChangeOp::Log { id: parent_id, tip: merge.commit }];
        self.store.transact(&BTreeSet::new(), &logs, |_txn, [child, parent]| {
            parent.record(LogAction::Receive { change: change_id.to_owned(), commit: merge.commit });
            // A root has no review to carry into.
            if parent.is_root() {
                return Ok(());
            }
            carry_review(child, parent, merge.onto)
        })
    }

    /// What exporting would do: close the forge change of each change archived here, and for each
    /// open change that lands into one parent, open its forge change once it is up for review, or
    /// bring that forge change's title, parent and description level with it, reopening it if
    /// closed and the change was unarchived here. One merged is done with, so that more work on its
    /// change opens another. Only your changes where that is all the repository exports; where it
    /// exports nothing, everyone's, being the most it could. A forge event folds after every write
    /// that did not see it, so a change differs from its forge change only by writes made knowing
    /// what the forge had, or by what happened to another forge change of its branch.
    pub fn forge_exports(&self) -> Result<Vec<ForgeExport>> {
        let syncing = forge_syncing(&self.reloaded()?)?;
        self.store.query(|txn| {
            let you = match syncing {
                ForgeSyncing::ImportExport => Some(txn.identity()?),
                ForgeSyncing::Off | ForgeSyncing::Import | ForgeSyncing::ImportExportAll => None,
            };
            let mut exports = Vec::new();
            for change_id in txn.changes()? {
                let change = txn.change(&change_id)?;
                if you.as_ref().is_some_and(|you| !change.owners.contains(you)) {
                    continue;
                }
                let forge = change.forge()?.filter(|forge| forge.state != ForgeState::Merged);
                if change.archived {
                    if let Some(forge) = forge.filter(|forge| forge.state == ForgeState::Open && change.archived_here) {
                        exports.push(ForgeExport { change: change_id, write: ForgeWrite::Close(forge) });
                    }
                    continue;
                }
                // TODO-someday(joel): a change with several parents has no one branch to be its base.
                let [parent] = change.parents.iter().collect::<Vec<_>>()[..] else { continue };
                let fields = ForgeFields {
                    title: change.title.clone().unwrap_or_else(|| change_id.to_string()),
                    parent: parent.clone(),
                    description: change.description.clone(),
                };
                let write = match forge {
                    None => {
                        // A forge change must add something to its parent.
                        let opens =
                            change.reviewing != Reviewing::None && !txn.is_predecessor(change.tip, txn.tip(parent)?)?;
                        opens.then_some(ForgeWrite::Open(fields))
                    }
                    Some(forge) => {
                        let behind = match forge.state {
                            ForgeState::Closed => change.archived_here,
                            _ => {
                                forge.title.as_ref() != Some(&fields.title)
                                    || forge.parents != change.parents
                                    || forge.description != change.description
                            }
                        };
                        behind.then_some(ForgeWrite::Edit(forge, fields))
                    }
                };
                exports.extend(write.map(|write| ForgeExport { change: change_id, write }));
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
    /// origin until they are committed. Failing over a rewrite puts origin's branch back to `seen`.
    // TODO-someday(joel): a fetch by another tool, or a sync that failed before getting here, leaves
    // `seen` already rewritten, and the branch is merged with what origin dropped; telling needs a
    // record of our own.
    // TODO-someday(joel): a local branch rewritten with git reads as one both have committed to,
    // and is merged; telling needs a record of the tip this repository last pushed.
    fn sync_branch(&self, change_id: &ChangeIdRef, seen: Option<RevisionId>) -> Result<bool> {
        let repo = self.store.repo.to_thread_local();
        let local = repo.try_find_reference(&change_id.branch_ref())?.is_some();
        let Some(origin) = repo.try_find_reference(&change_id.origin_branch_ref())? else { return Ok(local) };
        let origin = peeled(&repo, origin)?;
        if !local {
            let insert = ChangeOp::Insert { id: change_id, tip: origin };
            self.store.transact(&BTreeSet::new(), &[insert], |_txn, [_change]| Ok(()))?;
            return Ok(false);
        }
        let synced = self.store.transact(&BTreeSet::new(), &[ChangeOp::Branch(change_id)], |txn, [change]| {
            if txn.is_predecessor(origin, change.tip)? {
                return Ok(change.tip != origin);
            }
            let behind = txn.is_predecessor(change.tip, origin)?;
            let rewritten = match seen {
                Some(seen) if !behind && !txn.is_predecessor(seen, origin)? => {
                    if !txn.is_predecessor(change.tip, seen)? {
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
                Err(format!("behind origin: workspace {workspace} has uncommitted changes"))?;
            }
            if rewritten {
                change.tip = origin;
            } else {
                let theirs: ChangeId = format!("origin/{change_id}").parse()?;
                change.merge(&theirs, origin, "sync")?;
            }
            change.follow()?;
            Ok(!rewritten && !behind)
        });
        if let (Err(_), Some(seen)) = (&synced, seen)
            && !self.store.query(|txn| txn.is_predecessor(seen, origin))?
        {
            // The next sync would otherwise take the rewrite as seen, and merge back what it dropped.
            repo.reference(change_id.origin_branch_ref(), seen.0, PreviousValue::Any, "cabaret: left apart")?;
        }
        synced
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

/// Have git repack `repo` if it is due, which gix's fetches never do. It carries on in the
/// background.
fn maintain(repo: &gix::Repository) -> Result<()> {
    let maintained = Command::new("git")
        .arg("--git-dir")
        .arg(repo.common_dir())
        .args(["maintenance", "run", "--auto", "--quiet"])
        .output()?;
    if !maintained.status.success() {
        Err(format!("synced, but git maintenance failed: {}", String::from_utf8_lossy(&maintained.stderr).trim_end()))?;
    }
    Ok(())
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
        // [`maintain`] waits for the whole sync instead.
        .args(["fetch", "--quiet", "--no-auto-maintenance", "origin"])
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

/// The refs that what origin has now, as `ref_map` tells it, is kept at.
fn tracked(ref_map: &RefMap) -> BTreeSet<&BStr> {
    ref_map.mappings.iter().filter_map(|mapping| mapping.local.as_ref()).map(|local| local.as_bstr()).collect()
}

/// Forget what was last fetched of the logs and branches origin no longer has, going by
/// `ref_map`, what it has now. A branch that is also here, or whose change has a log here, is kept
/// as it was: it is where that change is read, and what tells a branch deleted on origin, which is
/// not to be pushed back unless committed to since, from one origin never had.
fn prune_origin(repo: &gix::Repository, ref_map: &RefMap) -> Result<()> {
    let held = tracked(ref_map);
    let mut gone = Vec::new();
    for tracking in origin_branches(repo)?.into_keys() {
        let branch = tracking.as_bstr().strip_prefix(b"refs/remotes/origin/").expect("listed by this prefix");
        if held.contains(tracking.as_bstr()) {
            continue;
        }
        let change_id: ChangeId = branch.to_str()?.parse()?;
        if repo.try_find_reference(&change_id.branch_ref())?.is_none()
            && repo.try_find_reference(&change_id.log_ref())?.is_none()
        {
            gone.push(tracking);
        }
    }
    for change_id in changes_under(repo, ChangeIdRef::ORIGIN_LOG_REF_PREFIX)? {
        let tracking = change_id.origin_log_ref();
        if !held.contains(tracking.as_bstr()) {
            gone.push(tracking);
        }
    }
    for tracking in gone {
        repo.find_reference(&tracking)?.delete()?;
    }
    Ok(())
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
