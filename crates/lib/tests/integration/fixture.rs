//! A repo with a `Cabaret` on it, for integration tests to build state in.
//!
//! Changes are named for the shape of the graph around them or for the state they are in,
//! never for what they pretend to implement: `stack-middle` sits between `stack-bottom` and
//! `stack-top`, `empty` has no diff, `behind-child`'s parent has moved on without it. Every
//! change with a diff adds one file named after itself. The standard [`scene`] holds one of
//! each shape; its full state is pinned by the snapshot beside it, so a test can name a change
//! and the reader can look up exactly what it is.

use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet, VecDeque},
    fmt::Write as _,
    fs,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
};

use cabaret_lib::{
    Actor, Cabaret, ChangeId, ChangeSnapshot, ChangedFile, CheckedOutAt, Concern, DiffView, Error, ForgeChangeId,
    Freshness, Identity, Landing, Pathspec, Result, Reviewing, RevisionId, Task, TreeId, What, WorkspaceState,
    log::{self, EventPlace, ForgeEvent, Format, LogAction},
    safeguard::SafeguardKind,
};
use expect_test::expect;
use gix::{
    create::Kind,
    fs::SharedPermissions,
    index::entry::{Flags, Mode, Stage, Stat},
    objs::tree::EntryKind,
    refs::transaction::PreviousValue,
};
use nonempty_collections::NEBTreeSet;

/// The config file of a repository whose changes need two owners.
pub const PAIR: (&str, &str) = (".cabaret/config.toml", "minimum-owners = 2\n");

pub fn alice() -> Identity { Identity("alice@example.com".into()) }
pub fn bob() -> Identity { Identity("bob@example.com".into()) }
pub fn carol() -> Identity { Identity("carol@example.com".into()) }

pub type Files<'a> = &'a [(&'a str, &'a str)];

pub struct Fixture {
    _dir: tempfile::TempDir,
    /// Holds the repository, as the main workspace `main` or as a bare `project/.bare`, so
    /// default workspace paths land in here; new repositories are made in here too.
    root: PathBuf,
    pub cabaret: Cabaret,
    repo: gix::Repository,
    /// Commit timestamps count up from a fixed epoch so hashes are stable across runs
    /// and may appear literally in snapshots.
    clock: Cell<i64>,
}

/// Allows ids as short as the ones tests read best with.
pub fn short_id() -> BTreeSet<SafeguardKind> { BTreeSet::from([SafeguardKind::ShortId]) }

/// Where a test's forge events are when nothing of it is by order.
pub const PLACE: EventPlace = EventPlace { forge_change: ForgeChangeId(1), nth: 0 };

pub fn id(change: &str) -> ChangeId { change.parse().unwrap() }

/// What came of `attempt`: `done` of it, else what refused it or went wrong.
pub fn outcome<T>(attempt: Result<T>, done: impl FnOnce(T) -> String) -> String {
    match attempt {
        Ok(value) => done(value),
        Err(refused @ Error::Refused(_)) => format!("{refused:?}"),
        Err(error) => format!("error: {error:?}"),
    }
}

/// [`outcome`] of what has nothing to say when done.
pub fn shown(attempt: Result<()>) -> String { outcome(attempt, |()| "done".to_owned()) }

/// What concerns `viewer`, by why: what waits on them, what they wait on, and what is checked out here. Each
/// has its changes a line each: those it is about with what there is to say of them, and their ancestors with only
/// their parents.
pub fn home_facts(cabaret: &Cabaret, viewer: &Identity) -> String {
    let concerns = cabaret.acting_as(Actor::Viewer(viewer.clone())).concerns().unwrap();
    let step = |concern: &Concern| Some(concern.shepherding.as_ref()?.next_step.as_ref()?.to_string());
    let crs = |crs: usize| (crs > 0).then(|| format!("CRs: {crs}"));
    let inbox = |concern: &Concern| {
        let Task { what, urgency } = concern.task.as_ref()?;
        let (what, asking) = match what {
            What::Review { files } => (Some(format!("{files} to review")), concern.asking),
            What::Endorse => (Some("endorse".to_owned()), concern.asking),
            What::FixCrs => (Some("fix CRs".to_owned()), 0),
            What::NextStep => (step(concern), concern.asking),
        };
        Some(what.into_iter().chain(crs(asking)).chain([format!("{urgency:?}")]).collect())
    };
    let outbox = |concern: &Concern| {
        (concern.shepherding.is_some() || concern.awaited > 0)
            .then(|| step(concern).into_iter().chain(crs(concern.awaited)).collect())
    };
    let workspaces = |concern: &Concern| {
        let CheckedOutAt { path, state, .. } = concern.workspace.as_ref()?;
        let state = match state {
            WorkspaceState::Clean => "",
            WorkspaceState::Uncommitted => " uncommitted",
            WorkspaceState::Missing => " missing",
        };
        Some(vec![format!("in {path}{state}")])
    };
    let section = |heading: &str, about: &dyn Fn(&Concern) -> Option<Vec<String>>| {
        let changes = &concerns.changes;
        let mut shown: BTreeSet<&ChangeId> = BTreeSet::new();
        let mut frontier: Vec<&ChangeId> = Vec::new();
        for concern in changes.iter().filter(|concern| about(concern).is_some()) {
            // A land is shown by itself, over the parents of the change as it was then.
            match concern.land {
                Some(_) => frontier.extend(&concern.parents),
                None => frontier.push(&concern.change),
            }
        }
        while let Some(id) = frontier.pop() {
            if shown.insert(id) {
                let current = changes.iter().find(|concern| concern.land.is_none() && concern.change == *id);
                frontier.extend(&current.unwrap().parents);
            }
        }
        let mut out = format!("{heading}\n");
        for concern in changes {
            let facts = about(concern);
            if facts.is_none() && (concern.land.is_some() || !shown.contains(&concern.change)) {
                continue;
            }
            out.push_str(&cabaret_lib::name(&concern.change, concern.title.as_deref()));
            if concern.land.is_some() {
                out.push_str(" (as landed)");
            }
            if concern.archived {
                out.push_str(" (archived)");
            }
            if !concern.parents.is_empty() {
                let parents = concern.parents.iter().map(ToString::to_string).collect::<Vec<_>>();
                write!(out, " on {}", parents.join(", ")).unwrap();
            }
            if let Some(facts) = facts {
                write!(out, ": {}", facts.join(" · ")).unwrap();
            }
            out.push('\n');
        }
        out
    };
    let mut sections = vec![section("Inbox", &inbox), section("Outbox", &outbox)];
    if concerns.changes.iter().any(|concern| concern.workspace.is_some()) {
        sections.push(section("Workspaces", &workspaces));
    }
    match cabaret.latest(None).unwrap().synced {
        Freshness::Alone => {}
        Freshness::Never => sections.push("never synced with origin\n".to_owned()),
        Freshness::At { .. } => sections.push("synced with origin\n".to_owned()),
    }
    sections.join("\n")
}

/// Picks below the number asked for, the same ones each time for a `seed`.
pub fn choices(seed: u64) -> impl FnMut(usize) -> usize {
    let mut state = seed;
    move |among| {
        // Knuth's MMIX generator, whose high bits are the random ones.
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(state >> 33).unwrap() % among
    }
}

/// What `landing` landed into; nothing here has a forge to queue it.
pub fn landed_into(landing: Landing) -> ChangeId {
    match landing {
        Landing::Landed { into } => into,
        Landing::Queued { .. } => panic!("{landing:?} without a forge"),
    }
}

fn tempdir() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::TempDir::new().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    (dir, root)
}

/// `path`'s repository through its own config alone, so no test depends on who runs it.
pub fn open_repo(path: impl Into<PathBuf>) -> gix::Repository {
    gix::open_opts(path, gix::open::Options::isolated()).unwrap()
}

/// A `Cabaret` on `path` that, like [`open_repo`], sees only the repository's own config.
pub fn open_cabaret(path: impl Into<PathBuf>) -> Cabaret {
    gix::ThreadSafeRepository::open_opts(path, gix::open::Options::isolated()).unwrap().into()
}

fn init(path: &Path, kind: Kind) -> gix::Repository {
    gix::ThreadSafeRepository::init_opts(path, kind, gix::create::Options::default(), gix::open::Options::isolated())
        .unwrap()
        .to_thread_local()
}

/// Act as `name` <`email`>, with `extra` config appended.
fn configure(repo: &gix::Repository, name: &str, email: &str, extra: &str) {
    let config_path = repo.git_dir().join("config");
    let config = fs::read_to_string(&config_path).unwrap();
    fs::write(config_path, format!("{config}[user]\n\tname = {name}\n\temail = {email}\n{extra}")).unwrap();
}

impl Fixture {
    pub fn new() -> Self {
        let (dir, root) = tempdir();
        let main = root.join("main");
        configure(&init(&main, Kind::WithWorktree), "Alice Test", &alice().0, "");
        Self::open(dir, root, &main)
    }

    /// An empty repository acting as bob, with `origin`'s as its origin.
    pub fn with_origin(origin: &Fixture) -> Self {
        let (dir, root) = tempdir();
        let main = root.join("main");
        let url = origin.repo.git_dir().display().to_string();
        configure(
            &init(&main, Kind::WithWorktree),
            "Bob Test",
            &bob().0,
            &format!("[remote \"origin\"]\n\turl = {url}\n"),
        );
        Self::open(dir, root, &main)
    }

    /// A bare repository laid out as `project/.bare` with a `.git` file marking `project` as its
    /// own, so default workspace paths land in `project`.
    pub fn bare() -> Self {
        let (dir, root) = tempdir();
        let project = root.join("project");
        fs::create_dir(&project).unwrap();
        configure(&init(&project.join(".bare"), Kind::Bare), "Alice Test", &alice().0, "");
        fs::write(project.join(".git"), "gitdir: ./.bare\n").unwrap();
        Self::open(dir, root, &project)
    }

    fn open(dir: tempfile::TempDir, root: PathBuf, path: &Path) -> Self {
        let cabaret = open_cabaret(path);
        let repo = open_repo(path);
        Self { _dir: dir, root, cabaret, repo, clock: Cell::new(978_307_200) }
    }

    pub fn snapshot(&self, change: &str) -> ChangeSnapshot { self.cabaret.snapshot(&id(change)).unwrap() }

    pub fn tip(&self, change: &str) -> RevisionId { self.snapshot(change).tip }

    /// The text of `path` at `revision`, or `None` when no file is there.
    pub fn text(&self, revision: RevisionId, path: &str) -> Option<String> {
        let version = self.cabaret.blob(revision, &path.parse().unwrap()).unwrap()?;
        Some(String::from_utf8(version.data.into()).unwrap())
    }

    fn commit_tree(&self, tree: TreeId, parents: &[RevisionId]) -> RevisionId {
        self.commit_tree_at(tree, parents, self.clock.replace(self.clock.get() + 1))
    }

    fn commit_tree_at(&self, tree: TreeId, parents: &[RevisionId], seconds: i64) -> RevisionId {
        let time = gix::date::Time { seconds, offset: 0 };
        let author = gix::actor::Signature { name: "Alice Test".into(), email: alice().0.into(), time };
        let commit = gix::objs::Commit {
            tree: tree.0,
            parents: parents.iter().map(|revision| revision.0).collect(),
            author: author.clone(),
            committer: author,
            encoding: None,
            message: "fixture".into(),
            extra_headers: Vec::new(),
        };
        RevisionId(self.repo.write_object(&commit).unwrap().detach())
    }

    pub fn move_branch(&self, change: &str, revision: RevisionId) {
        self.repo.reference(id(change).branch_ref(), revision.0, PreviousValue::Any, "fixture").unwrap();
    }

    /// A plain git branch at a root commit of exactly `files`, with no log: a trunk.
    pub fn root(&self, change: &str, files: Files) {
        let files = files.iter().map(|(path, content)| ((*path).into(), (*content).into())).collect();
        self.move_branch(change, self.commit_tree(write_tree(&self.repo, &files), &[]));
    }

    /// A plain git branch at `parent`'s tip, with no log: someone else's work, made without cabaret.
    pub fn branch(&self, change: &str, parent: &str) { self.move_branch(change, self.tip(parent)); }

    /// Where `change`'s branch points, whatever its log says; `None` when it has none.
    pub fn branch_tip(&self, change: &str) -> Option<RevisionId> {
        let branch = self.repo.try_find_reference(&id(change).branch_ref()).unwrap()?;
        Some(RevisionId(branch.into_fully_peeled_id().unwrap().detach()))
    }

    /// Delete `change`'s branch, as git would, leaving its log.
    pub fn delete_branch(&self, change: &str) {
        self.repo.find_reference(&id(change).branch_ref()).unwrap().delete().unwrap();
    }

    /// Create `change` on `parent` owned by `owner`, through the real creation path.
    pub fn create(&self, change: &str, parent: &str, owner: &Identity) {
        self.cabaret.create(&id(change), change, &NEBTreeSet::new(id(parent)), owner, &short_id()).unwrap();
    }

    /// Archive `change`, allowing every safeguard, since tests archive to shape the graph.
    pub fn archive(&self, change: &str) {
        let allow = BTreeSet::from([SafeguardKind::OpenChildren, SafeguardKind::Permanent]);
        self.cabaret.archive(&id(change), &allow).unwrap();
    }

    /// Put `change` up for review by its owners.
    pub fn request_review(&self, change: &str) {
        self.cabaret.set_reviewing(&id(change), Reviewing::Owners, &BTreeSet::new()).unwrap();
    }

    /// Put `change` up for review by all, however few its owners.
    pub fn review_by_all(&self, change: &str) {
        let allow = BTreeSet::from([SafeguardKind::FewOwners]);
        self.cabaret.set_reviewing(&id(change), Reviewing::All, &allow).unwrap();
    }

    /// Mark every file the fixture's identity has left to review in `change` reviewed at its tip.
    pub fn mark_all(&self, change: &str) {
        let files = self.cabaret.view_files(&id(change), DiffView::Review, &[]).unwrap();
        let pathspecs: Vec<Pathspec> = files.iter().map(|file| Pathspec::literal(file.path())).collect();
        self.cabaret.mark(&id(change), &pathspecs, None).unwrap();
    }

    /// Endorse `change` as the fixture's identity.
    pub fn endorse(&self, change: &str) { self.cabaret.endorse(&id(change), &BTreeSet::new()).unwrap(); }

    /// Commit `files` on top of `change`'s tip, carrying the rest of its tree forward.
    pub fn commit(&self, change: &str, files: Files) -> RevisionId { self.commit_on(change, self.tip(change), files) }

    /// [`Self::commit`] on `tip` instead, wherever `change`'s branch is or whether it has one.
    pub fn commit_on(&self, change: &str, tip: RevisionId, files: Files) -> RevisionId {
        let mut all = self.files_at(tip);
        for (path, content) in files {
            all.insert((*path).into(), (*content).into());
        }
        let revision = self.commit_tree(write_tree(&self.repo, &all), &[tip]);
        self.move_branch(change, revision);
        revision
    }

    /// Commit the submodule at `path` recording `commit`, which this repository does not hold.
    pub fn bump(&self, change: &str, path: &str, commit: &str) -> RevisionId {
        let tip = self.tip(change);
        let tree = self.repo.find_commit(tip.0).unwrap().tree_id().unwrap();
        let mut editor = self.repo.edit_tree(tree).unwrap();
        editor.upsert(path, EntryKind::Commit, gix::ObjectId::from_hex(commit.as_bytes()).unwrap()).unwrap();
        let revision = self.commit_tree(TreeId(editor.write().unwrap().detach()), &[tip]);
        self.move_branch(change, revision);
        revision
    }

    /// Commit the removal of `paths` from `change`'s tip.
    pub fn remove(&self, change: &str, paths: &[&str]) -> RevisionId {
        let tip = self.tip(change);
        let mut all = self.files_at(tip);
        for path in paths {
            all.remove(*path).expect("removed file exists");
        }
        let revision = self.commit_tree(write_tree(&self.repo, &all), &[tip]);
        self.move_branch(change, revision);
        revision
    }

    /// Merge `other`'s tip into `change` and commit `files` on the union.
    pub fn merge(&self, change: &str, other: &str, files: Files) -> RevisionId {
        let (tip, other_tip) = (self.tip(change), self.tip(other));
        let mut all = self.files_at(tip);
        all.extend(self.files_at(other_tip));
        for (path, content) in files {
            all.insert((*path).into(), (*content).into());
        }
        let revision = self.commit_tree(write_tree(&self.repo, &all), &[tip, other_tip]);
        self.move_branch(change, revision);
        revision
    }

    /// Refuse pushes to `change`'s branch, as a forge protecting it would.
    pub fn protect(&self, change: &str) { self.hook("update", &format!("[ \"$1\" != refs/heads/{change} ]")); }

    /// Point HEAD at `change` and materialize its tip in the worktree and index.
    pub fn checkout(&self, change: &str) { self.populate(&self.repo, change); }

    /// Detach HEAD at `change`'s tip.
    pub fn detach(&self, change: &str) {
        fs::write(self.repo.git_dir().join("HEAD"), format!("{}\n", self.tip(change))).unwrap();
    }

    /// Hold `change`'s lock, as another process mid-transaction would.
    pub fn hold_lock(&self, change: &str) -> gix::lock::Marker {
        let locks = self.repo.common_dir().join("cabaret").join("locks").join("change");
        gix::lock::Marker::acquire_to_hold_resource(
            locks.join(change),
            gix::lock::acquire::Fail::Immediately,
            Some(locks),
            SharedPermissions::Umask,
        )
        .unwrap()
    }

    /// The main working directory as text; see [`worktree`].
    pub fn worktree(&self) -> String { worktree(&self.repo) }

    /// The `section` of the repository's local config file as written, without the rest, which
    /// git fills in per platform.
    pub fn local_config(&self, section: &str) -> String {
        let config = fs::read_to_string(self.repo.common_dir().join("config")).unwrap();
        let start = config.find(&format!("[{section}]")).unwrap();
        let end = config[start + 1..].find('[').map_or(config.len(), |end| start + 1 + end);
        config[start..end].to_owned()
    }

    /// Append `config` to the repository's local config file, reopening the `Cabaret` to read it.
    pub fn append_config(&mut self, config: &str) {
        let path = self.repo.common_dir().join("config");
        let existing = fs::read_to_string(&path).unwrap();
        fs::write(path, existing + config).unwrap();
        self.cabaret = open_cabaret(self.repo.git_dir());
    }

    /// Give this clone alone the attributes `content`.
    pub fn write_info_attributes(&self, content: &str) {
        let info = self.repo.common_dir().join("info");
        fs::create_dir_all(&info).unwrap();
        fs::write(info.join("attributes"), content).unwrap();
    }

    /// Write `content` to `name` beside the repository, returning its path.
    pub fn outside(&self, name: &str, content: &str) -> String {
        let path = self.root.join(name);
        fs::write(&path, content).unwrap();
        path.display().to_string()
    }

    pub fn write(&self, path: &str, content: &str) {
        fs::write(self.repo.workdir().unwrap().join(path), content).unwrap();
    }

    pub fn delete(&self, path: &str) { fs::remove_file(self.repo.workdir().unwrap().join(path)).unwrap(); }

    /// Write `content` to `path` and add it to the main workspace's index, as `git add` does.
    pub fn stage(&self, path: &str, content: &str) {
        self.write(path, content);
        let blob = self.repo.write_blob(content.as_bytes()).unwrap().detach();
        let mut index = self.repo.open_index().unwrap();
        index.dangerously_push_entry(Stat::default(), blob, Flags::empty(), Mode::FILE, path.into());
        index.sort_entries();
        index.write(gix::index::write::Options::default(), SharedPermissions::Umask).unwrap();
    }

    /// Leave the main workspace partway through a `git merge` of `change`, as one stopped for
    /// conflicts would.
    pub fn start_git_merge(&self, change: &str) {
        fs::write(self.repo.git_dir().join("MERGE_HEAD"), format!("{}\n", self.tip(change))).unwrap();
    }

    /// Add `content` to the main workspace's index as `path`'s side of a conflict, as `git stash
    /// pop` leaves one without recording an operation in progress.
    pub fn stage_conflict(&self, path: &str, content: &str) {
        let blob = self.repo.write_blob(content.as_bytes()).unwrap().detach();
        let mut index = self.repo.open_index().unwrap();
        index.dangerously_push_entry(Stat::default(), blob, Flags::from_stage(Stage::Ours), Mode::FILE, path.into());
        index.sort_entries();
        index.write(gix::index::write::Options::default(), SharedPermissions::Umask).unwrap();
    }

    pub fn exists(&self, path: &str) -> bool { self.repo.workdir().unwrap().join(path).exists() }

    pub fn parents(&self, revision: RevisionId) -> Vec<RevisionId> {
        self.repo.find_commit(revision.0).unwrap().parent_ids().map(|id| RevisionId(id.detach())).collect()
    }

    pub fn message(&self, revision: RevisionId) -> String {
        self.repo.find_commit(revision.0).unwrap().message_raw().unwrap().to_string()
    }

    /// Who wrote the commit `revision`, as `name <email>`; its author and committer are one.
    pub fn author(&self, revision: RevisionId) -> String {
        let commit = self.repo.find_commit(revision.0).unwrap();
        let (author, committer) = (commit.author().unwrap(), commit.committer().unwrap());
        assert_eq!((author.name, author.email), (committer.name, committer.email));
        format!("{} <{}>", author.name, author.email)
    }

    /// Its branches, and every ref of Cabaret's.
    pub fn refs(&self) -> String { self.refs_under(&["refs/heads/", "refs/remotes/origin/", "refs/cabaret/"]) }

    fn refs_under(&self, prefixes: &[&str]) -> String {
        let mut out = String::new();
        for prefix in prefixes {
            for reference in self.repo.references().unwrap().prefixed(*prefix).unwrap() {
                writeln!(out, "{}", reference.unwrap().name().as_bstr()).unwrap();
            }
        }
        out
    }

    /// Where git keeps this repository.
    pub fn repo_dir(&self) -> String { self.repo.common_dir().display().to_string() }

    /// Have the shell run `script` before each push from here that writes origin's archive.
    pub fn before_archiving(&self, script: &str) {
        self.hook("pre-push", &format!("if grep -q refs/cabaret/archive; then {script}; fi"));
    }

    /// Refuse, as an origin, any push that would delete the ref `name`.
    pub fn refuse_deleting(&self, name: &str) {
        self.hook("update", &format!("test \"$1\" != {name} || test -n \"$(echo $3 | tr -d 0)\""));
    }

    fn hook(&self, name: &str, script: &str) {
        let hook = self.repo.common_dir().join("hooks").join(name);
        fs::create_dir_all(hook.parent().unwrap()).unwrap();
        fs::write(&hook, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// The refs that keep origin's branches and logs as last fetched.
    pub fn tracked(&self) -> String { self.refs_under(&["refs/remotes/origin/", "refs/cabaret/remotes/origin/"]) }

    /// Keep `change`'s log only in this repository's archive, as an origin, deleting its branch.
    pub fn move_to_archive(&self, change: &str) {
        let head = self.log_head(change).0;
        let hash = gix::objs::compute_hash(gix::hash::Kind::Sha1, gix::objs::Kind::Blob, change.as_bytes()).unwrap();
        let entry = |mode: EntryKind, filename: String, oid| gix::objs::tree::Entry {
            mode: mode.into(),
            filename: filename.into(),
            oid,
        };
        let tree = |entries| self.repo.write_object(&gix::objs::Tree { entries }).unwrap().detach();
        let shard = tree(vec![entry(EntryKind::Commit, change.replace('/', ":"), head)]);
        let format = self.repo.write_blob("v1").unwrap().detach();
        let root = tree(vec![
            entry(EntryKind::Tree, format!("{:02x}", hash.first_byte()), shard),
            entry(EntryKind::Blob, "format".into(), format),
        ]);
        let archive = self.commit_tree(TreeId(root), &[RevisionId(head)]);
        self.move_archive(archive);
        self.repo.find_reference(&id(change).log_ref()).unwrap().delete().unwrap();
        self.delete_branch(change);
    }

    /// The parents and message of the latest commit of this repository's archive, as an origin.
    pub fn archive_commit(&self) -> (Vec<RevisionId>, String) {
        let commit = self.repo.find_reference("refs/cabaret/archive").unwrap().peel_to_commit().unwrap();
        let parents = commit.parent_ids().map(|parent| RevisionId(parent.detach())).collect();
        (parents, commit.message_raw_sloppy().to_string())
    }

    /// Point this repository's archive, as an origin, at `revision`.
    pub fn move_archive(&self, revision: RevisionId) {
        self.repo.reference("refs/cabaret/archive", revision.0, PreviousValue::Any, "test").unwrap();
    }

    /// Whether anything has been logged about `change`.
    pub fn has_log(&self, change: &str) -> bool {
        self.repo.try_find_reference(&id(change).log_ref()).unwrap().is_some()
    }

    /// The commit `change`'s log ref points at.
    pub fn log_head(&self, change: &str) -> RevisionId {
        RevisionId(self.repo.find_reference(&id(change).log_ref()).unwrap().peel_to_commit().unwrap().id)
    }

    /// `change`'s log head as text; see [`Self::metadata_at`].
    pub fn metadata(&self, change: &str) -> String { self.metadata_at(self.log_head(change)) }

    /// The log commit `revision` as text: its message, then every file with its content.
    pub fn metadata_at(&self, revision: RevisionId) -> String {
        let mut out = format!("message {:?}\n", self.message(revision));
        for (path, content) in self.files_at(revision) {
            writeln!(out, "{path} {content:?}").unwrap();
        }
        out
    }

    /// A log commit of `actions` on `parents` at `seconds`, as another device might have written.
    pub fn log_commit(&self, parents: &[RevisionId], seconds: i64, actions: &[LogAction]) -> RevisionId {
        self.stored_commit(log::LATEST, parents, seconds, &log::render(actions).unwrap(), None)
    }

    /// A log commit storing its actions as `stored`, and the forge event it records if any as
    /// `forge_event`, the texts a Cabaret writing `format` left.
    pub fn stored_commit(
        &self,
        format: Format,
        parents: &[RevisionId],
        seconds: i64,
        stored: &str,
        forge_event: Option<&str>,
    ) -> RevisionId {
        let mut files = BTreeMap::from([
            ("actions.jsonl".into(), stored.into()),
            ("description.md".into(), String::new()),
            ("format".into(), format.to_string()),
        ]);
        files.extend(forge_event.map(|event| ("forge-event".into(), event.into())));
        self.commit_tree_at(write_tree(&self.repo, &files), parents, seconds)
    }

    /// A log commit recording the forge event `event` as `actions` at `seconds`, as importing it
    /// writes when `parents` is empty.
    pub fn forge_commit(&self, event: &str, parents: &[RevisionId], seconds: i64, actions: &[LogAction]) -> RevisionId {
        let event = ForgeEvent {
            id: event.parse().unwrap(),
            place: PLACE,
            author: alice(),
            by_app: false,
            time: seconds,
            actions: actions.to_vec(),
        };
        let stored = log::render(actions).unwrap();
        self.stored_commit(log::LATEST, parents, seconds, &stored, Some(&log::render_event(&event).unwrap()))
    }

    /// A log commit naming `format` as how it is stored, as a later Cabaret might have written,
    /// or naming none, as no Cabaret writes.
    pub fn formatted_commit(&self, format: Option<&str>, parents: &[RevisionId], seconds: i64) -> RevisionId {
        let files = format.map(|format| ("format".into(), format.into())).into_iter().collect();
        self.commit_tree_at(write_tree(&self.repo, &files), parents, seconds)
    }

    /// Point `change`'s log ref at `revision`.
    pub fn move_log(&self, change: &str, revision: RevisionId) {
        self.repo.reference(id(change).log_ref(), revision.0, PreviousValue::Any, "fixture").unwrap();
    }

    /// A path inside the fixture's directory, where default workspace paths also land.
    pub fn path(&self, name: &str) -> PathBuf { self.root.join(name) }

    /// `path` relative to the fixture's directory, as text.
    pub fn relative(&self, path: &Path) -> String { path.strip_prefix(&self.root).unwrap().display().to_string() }

    /// `text` with the fixture's directory written as `<root>`.
    pub fn redact(&self, text: &str) -> String { text.replace(&self.root.display().to_string(), "<root>") }

    /// The names in the directory at `name`, sorted, one per line.
    pub fn listing(&self, name: &str) -> String {
        let mut names: Vec<String> = self
            .path(name)
            .read_dir()
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names.join("\n")
    }

    /// Add a workspace holding `change` at the default path, through the real creation path.
    pub fn add_workspace(&self, change: &str) -> gix::Repository {
        open_repo(self.cabaret.workspace_add(&id(change), None).unwrap())
    }

    /// Point `repo`'s HEAD at `change`, giving it a branch if it has none, and write its tip's files
    /// and index, over whatever is there.
    fn populate(&self, repo: &gix::Repository, change: &str) {
        self.move_branch(change, self.tip(change));
        fs::write(repo.git_dir().join("HEAD"), format!("ref: refs/heads/{change}\n")).unwrap();
        for (path, content) in self.files_at(self.tip(change)) {
            let path = repo.workdir().unwrap().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        let tree = repo.head_commit().unwrap().tree_id().unwrap();
        let mut index = repo.index_from_tree(&tree).unwrap();
        index.write(gix::index::write::Options::default(), SharedPermissions::Umask).unwrap();
    }

    fn files_at(&self, revision: RevisionId) -> BTreeMap<String, String> {
        fn walk(tree: &gix::Tree<'_>, prefix: &str, out: &mut BTreeMap<String, String>) {
            for entry in tree.iter() {
                let entry = entry.unwrap();
                let name = entry.filename().to_string();
                let path = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
                let object = entry.object().unwrap();
                match object.kind {
                    gix::object::Kind::Tree => walk(&object.into_tree(), &path, out),
                    gix::object::Kind::Blob => {
                        out.insert(path, String::from_utf8(object.data.clone()).unwrap());
                    }
                    kind => panic!("unexpected {kind} in tree"),
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.repo.find_commit(revision.0).unwrap().tree().unwrap(), "", &mut out);
        out
    }

    /// The whole scene as text: HEAD, then [`Self::show`] of every change.
    pub fn state(&self) -> String {
        let head = self.repo.head_name().unwrap().expect("fixture HEAD is a branch");
        let mut out = format!("HEAD {}\n", head.shorten());
        for change in self.cabaret.changes().unwrap() {
            out.push_str(&self.show(&change.to_string()));
        }
        out
    }

    /// [`Self::show`] without the tip hash, which a merge commit stamps with the current time.
    pub fn describe(&self, change: &str) -> String {
        let shown = self.show(change);
        let (first, rest) = shown.split_once('\n').unwrap();
        format!("{}\n{rest}", first.split_once(' ').unwrap().0)
    }

    /// One change as text: its tip, the workspace holding it, its parents, its attributes, its
    /// base, and the files it changes against that base. The base is named for the nearest
    /// ancestor whose tip it is, else it is a bare hash.
    pub fn show(&self, change: &str) -> String {
        let words = |items: Vec<String>| items.join(" ");
        let snapshot = self.cabaret.snapshot(&id(change)).unwrap();
        let mut out = format!("{change} {}\n", short(snapshot.tip));
        if let Some(workspace) = &snapshot.workspace {
            writeln!(out, "  workspace {workspace}").unwrap();
        }
        if !snapshot.parents.is_empty() {
            writeln!(out, "  parents {}", words(snapshot.parents.iter().map(ToString::to_string).collect())).unwrap();
        }
        if !snapshot.owners.is_empty() {
            writeln!(out, "  owners {}", words(snapshot.owners.iter().map(ToString::to_string).collect())).unwrap();
        }
        if !snapshot.endorsers.is_empty() {
            writeln!(out, "  endorsers {}", words(snapshot.endorsers.iter().map(ToString::to_string).collect()))
                .unwrap();
        }
        if snapshot.archived {
            writeln!(out, "  archived").unwrap();
        }
        if snapshot.permanent {
            writeln!(out, "  permanent").unwrap();
        }
        if snapshot.reviewing != Reviewing::None {
            writeln!(out, "  reviewing {}", snapshot.reviewing).unwrap();
        }
        if let Some(title) = &snapshot.title {
            writeln!(out, "  title {title}").unwrap();
        }
        if let Some(description) = &snapshot.description {
            writeln!(out, "  description {description}").unwrap();
        }
        match self.cabaret.base(&id(change)) {
            Err(error) => writeln!(out, "  base {error:?}").unwrap(),
            Ok(base) => {
                writeln!(out, "  base {}", self.ancestor_at(change, base)).unwrap();
                let files = self.cabaret.view_files(&id(change), DiffView::Diff, &[]).unwrap();
                let diff = match files.is_empty() {
                    true => "(empty)".into(),
                    false => words(files.iter().map(file).collect()),
                };
                writeln!(out, "  diff {diff}").unwrap();
            }
        }
        out
    }

    /// The nearest ancestor of `change` whose tip is `revision`, else `change` itself when it is
    /// its own base, else the revision's short hash.
    fn ancestor_at(&self, change: &str, revision: RevisionId) -> String {
        let snapshot = self.cabaret.snapshot(&id(change)).unwrap();
        let mut frontier: VecDeque<ChangeId> = snapshot.parents.into_iter().collect();
        while let Some(ancestor) = frontier.pop_front() {
            let snapshot = self.cabaret.snapshot(&ancestor).unwrap();
            if snapshot.tip == revision {
                return ancestor.to_string();
            }
            frontier.extend(snapshot.parents);
        }
        match snapshot.tip == revision {
            true => change.to_owned(),
            false => short(revision),
        }
    }
}

/// A working directory as text: whether it is clean, then every file with its content.
pub fn worktree(repo: &gix::Repository) -> String {
    let workdir = repo.workdir().unwrap();
    let mut out = match repo.is_dirty().unwrap() {
        true => "dirty\n".to_string(),
        false => "clean\n".to_string(),
    };
    let mut paths = walkdir(workdir);
    paths.sort();
    for path in paths {
        let content = fs::read_to_string(&path).unwrap();
        writeln!(out, "{} {content:?}", path.strip_prefix(workdir).unwrap().display()).unwrap();
    }
    out
}

fn walkdir(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.file_name().unwrap() == ".git" {
            continue;
        }
        match path.is_dir() {
            true => out.extend(walkdir(&path)),
            false => out.push(path),
        }
    }
    out
}

pub fn short(revision: RevisionId) -> String { revision.0.to_hex_with_len(8).to_string() }

fn file(file: &ChangedFile) -> String {
    match file {
        ChangedFile::Added { path } => format!("+{path}"),
        ChangedFile::Deleted { path } => format!("-{path}"),
        ChangedFile::Modified { path } => format!("~{path}"),
        ChangedFile::Renamed { from, path } => format!("{from}->{path}"),
        ChangedFile::Copied { from, path } => format!("{from}=>{path}"),
    }
}

fn write_tree(repo: &gix::Repository, files: &BTreeMap<String, String>) -> TreeId {
    let mut entries = Vec::new();
    let mut subdirs: BTreeMap<&str, BTreeMap<String, String>> = BTreeMap::new();
    for (path, content) in files {
        match path.split_once('/') {
            None => entries.push(gix::objs::tree::Entry {
                mode: EntryKind::Blob.into(),
                filename: path.as_str().into(),
                oid: repo.write_blob(content.as_bytes()).unwrap().detach(),
            }),
            Some((dir, rest)) => {
                subdirs.entry(dir).or_default().insert(rest.into(), content.clone());
            }
        }
    }
    for (dir, files) in &subdirs {
        entries.push(gix::objs::tree::Entry {
            mode: EntryKind::Tree.into(),
            filename: (*dir).into(),
            oid: write_tree(repo, files).0,
        });
    }
    entries.sort();
    TreeId(repo.write_object(&gix::objs::Tree { entries }).unwrap().detach())
}

/// Every shape once, all rooted on `main`, with `single` checked out:
///
/// - `main`: a plain git branch with no log; the default branch everything targets.
/// - `unlogged`: a plain git branch off main with no log, so its parent is implied.
/// - `single`: the plainest change, one file on main.
/// - `stack-bottom` → `stack-middle` → `stack-top`: a linear stack.
/// - `fork-base` splitting into `fork-left` and `fork-right`, rejoined by `fork-join`, a change with two parents whose
///   tip merges both.
/// - `empty`: created on main and never committed to.
/// - `advanced-parent` → `behind-child`: the parent committed again after the child forked, so the child's base is no
///   longer its parent's tip.
/// - `archived` → `child-of-archived`: the parent is archived, so the child's effective parent is main.
/// - `co-owned`: owned by alice and bob.
/// - `described`: has a title and description.
pub fn scene() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[("main.txt", "main\n")]);

    fixture.branch("unlogged", "main");
    fixture.commit("unlogged", &[("unlogged.txt", "unlogged\n")]);

    fixture.create("single", "main", &alice());
    fixture.commit("single", &[("single.txt", "single\n")]);

    fixture.create("stack-bottom", "main", &alice());
    fixture.commit("stack-bottom", &[("stack-bottom.txt", "stack-bottom\n")]);
    fixture.create("stack-middle", "stack-bottom", &alice());
    fixture.commit("stack-middle", &[("stack-middle.txt", "stack-middle\n")]);
    fixture.create("stack-top", "stack-middle", &alice());
    fixture.commit("stack-top", &[("stack-top.txt", "stack-top\n")]);

    fixture.create("fork-base", "main", &alice());
    fixture.commit("fork-base", &[("fork-base.txt", "fork-base\n")]);
    fixture.create("fork-left", "fork-base", &alice());
    fixture.commit("fork-left", &[("fork-left.txt", "fork-left\n")]);
    fixture.create("fork-right", "fork-base", &bob());
    fixture.commit("fork-right", &[("fork-right.txt", "fork-right\n")]);
    fixture.create("fork-join", "fork-left", &carol());
    fixture.cabaret.add_parent(&id("fork-join"), &id("fork-right"), &BTreeSet::new()).unwrap();
    fixture.merge("fork-join", "fork-right", &[("fork-join.txt", "fork-join\n")]);

    fixture.create("empty", "main", &alice());

    fixture.create("advanced-parent", "main", &alice());
    fixture.commit("advanced-parent", &[("advanced-parent.txt", "advanced-parent\n")]);
    fixture.create("behind-child", "advanced-parent", &alice());
    fixture.commit("behind-child", &[("behind-child.txt", "behind-child\n")]);
    fixture.commit("advanced-parent", &[("advanced-parent.txt", "advanced-parent, advanced\n")]);

    fixture.create("archived", "main", &alice());
    fixture.commit("archived", &[("archived.txt", "archived\n")]);
    fixture.create("child-of-archived", "archived", &alice());
    fixture.commit("child-of-archived", &[("child-of-archived.txt", "child-of-archived\n")]);
    fixture.archive("archived");

    fixture.create("co-owned", "main", &alice());
    fixture.cabaret.add_owner(&id("co-owned"), &bob()).unwrap();
    fixture.commit("co-owned", &[("co-owned.txt", "co-owned\n")]);

    fixture.create("described", "main", &alice());
    fixture.cabaret.set_title(&id("described"), Some("Described".into()), &BTreeSet::new()).unwrap();
    fixture.cabaret.set_description(&id("described"), Some("A change with a title and description.".into())).unwrap();
    fixture.commit("described", &[("described.txt", "described\n")]);

    fixture.checkout("single");
    fixture
}

#[test]
fn scene_state() {
    expect![[r#"
        HEAD single
        advanced-parent 54a49f30
          parents main
          owners alice@example.com
          title advanced-parent
          base main
          diff +advanced-parent.txt
        archived 8fd049ba
          parents main
          owners alice@example.com
          archived
          title archived
          base main
          diff +archived.txt
        behind-child 2360539f
          parents advanced-parent
          owners alice@example.com
          title behind-child
          base 77cc9daf
          diff +behind-child.txt
        child-of-archived 22e75840
          parents archived
          owners alice@example.com
          title child-of-archived
          base archived
          diff +child-of-archived.txt
        co-owned 846dd910
          parents main
          owners alice@example.com bob@example.com
          title co-owned
          base main
          diff +co-owned.txt
        described 8210a240
          parents main
          owners alice@example.com
          title Described
          description A change with a title and description.
          base main
          diff +described.txt
        empty be64648c
          parents main
          owners alice@example.com
          title empty
          base main
          diff (empty)
        fork-base b088f3ac
          parents main
          owners alice@example.com
          title fork-base
          base main
          diff +fork-base.txt
        fork-join 16934e40
          parents fork-left fork-right
          owners carol@example.com
          title fork-join
          base 2ac4921b
          diff +fork-join.txt
        fork-left 3454c042
          parents fork-base
          owners alice@example.com
          title fork-left
          base fork-base
          diff +fork-left.txt
        fork-right a7b00c77
          parents fork-base
          owners bob@example.com
          title fork-right
          base fork-base
          diff +fork-right.txt
        main be64648c
          base main
          diff (empty)
        single 25e7b9de
          workspace main
          parents main
          owners alice@example.com
          title single
          base main
          diff +single.txt
        stack-bottom cf5a0eef
          parents main
          owners alice@example.com
          title stack-bottom
          base main
          diff +stack-bottom.txt
        stack-middle c247222b
          parents stack-bottom
          owners alice@example.com
          title stack-middle
          base stack-bottom
          diff +stack-middle.txt
        stack-top 48008586
          parents stack-middle
          owners alice@example.com
          title stack-top
          base stack-middle
          diff +stack-top.txt
        unlogged b86566a3
          base unlogged
          diff (empty)
    "#]]
    .assert_eq(&scene().state());
}
