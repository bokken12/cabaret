//! A change's branch: the one ref of a change that a workspace can hold.

use std::collections::{BTreeMap, BTreeSet};

use cabaret_types::{
    ChangeId, ChangeIdRef, ChangedFile, Error, FileDiff, Identity, Obligations, Pathspec, RepoPath, Result, RevisionId,
    Role, RoleName, Roles, SharedConfig, TreeId,
};
use gix::{
    bstr::ByteSlice,
    merge::{
        blob::builtin_driver::text::{Conflict, Labels},
        tree::TreatAsUnresolved,
    },
};
use nonempty_collections::NEBTreeSet;

use crate::{transaction::Transaction, tree};

/// Where the root keeps what every device is to agree on.
const CONFIG_FILE: &str = ".cabaret/config.toml";
/// Where a directory keeps the obligations on it and all below it.
const OBLIGATIONS_FILE: &str = ".cabaret/obligations.toml";
/// Holds a file per role, named for it, at the root alone.
const ROLES_DIRECTORY: &str = ".cabaret/roles";

/// The files each person is still asked to review by obligations files, apart by whether a land
/// waits for them.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Asked {
    pub block: BTreeMap<Identity, BTreeSet<RepoPath>>,
    pub follow: BTreeMap<Identity, BTreeSet<RepoPath>>,
}

#[derive(Clone, Debug)]
pub struct Branch<'txn> {
    txn: &'txn Transaction<'txn>,
    id: ChangeId,
    /// The revision the branch points at.
    pub tip: RevisionId,
}

impl<'txn> Branch<'txn> {
    pub fn new(txn: &'txn Transaction<'txn>, id: ChangeId, tip: RevisionId) -> Self { Self { txn, id, tip } }

    pub fn load(txn: &'txn Transaction<'txn>, id: &ChangeIdRef) -> Result<Self> {
        let tip = RevisionId(txn.repo.find_reference(&id.branch_ref())?.peel_to_commit()?.id);
        Ok(Self::new(txn, id.to_owned(), tip))
    }

    pub fn txn(&self) -> &'txn Transaction<'txn> { self.txn }

    pub fn id(&self) -> &ChangeIdRef { &self.id }

    /// The revisions this branch is measured against: the merge base with each of `parents`, the
    /// changes it lands into (see [`Metadata::parents`](crate::metadata::Metadata::parents)),
    /// keeping only the maximal ones. A root is its own base, so presents no diff.
    pub fn bases(&self, parents: &BTreeSet<ChangeId>) -> Result<NEBTreeSet<RevisionId>> {
        let txn = self.txn;
        let merge_base = |parent: &ChangeId| {
            txn.merge_base(self.tip, txn.branch(parent)?.tip)?
                .ok_or_else(|| Error::from(format!("{} shares no history with {parent}", self.id)))
        };
        let mut parents = parents.iter();
        let Some(first) = parents.next() else { return Ok(NEBTreeSet::new(self.tip)) };
        let mut candidates = NEBTreeSet::new(merge_base(first)?);
        for parent in parents {
            candidates.insert(merge_base(parent)?);
        }
        txn.maximal_revisions(&candidates)
    }

    /// The revision this branch's diff is computed against.
    pub fn base(&self, parents: &BTreeSet<ChangeId>) -> Result<RevisionId> { self.merged(&self.bases(parents)?) }

    /// Several revisions merge into a virtual one, as git's recursive merge does; it lives only
    /// in the object database and is the same commit for the same revisions.
    fn merged(&self, revisions: &NEBTreeSet<RevisionId>) -> Result<RevisionId> {
        let revisions = self.txn.maximal_revisions(revisions)?;
        let repo = &self.txn.repo;
        let merged =
            repo.virtual_merge_base(revisions.iter().map(|revision| revision.0), repo.tree_merge_options()?)?;
        Ok(RevisionId(merged.commit_id.detach()))
    }

    /// The file-level changes this branch presents against `parents`, restricted to those
    /// matching `pathspecs` (all when empty).
    pub fn changed_files(&self, parents: &BTreeSet<ChangeId>, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
        self.changed_files_from(self.base(parents)?, pathspecs)
    }

    /// The file-level changes a reviewer has left to read against `parents`; see
    /// [`Self::review_diffs`].
    pub fn review_files(
        &self,
        parents: &BTreeSet<ChangeId>,
        review: &BTreeMap<RepoPath, RevisionId>,
        pathspecs: &[Pathspec],
    ) -> Result<Vec<ChangedFile>> {
        Ok(self.review_diffs(parents, review, pathspecs)?.into_iter().map(|diff| diff.file).collect())
    }

    /// The file-level changes a reviewer has left to read against `parents`, given `review`, the
    /// tip they last marked each file reviewed at: each file as the tip differs from the bases
    /// merged with that tip, so only what has changed since remains to read, or from the plain
    /// base for a file never marked. Files are keyed by where they end up.
    pub fn review_diffs(
        &self,
        parents: &BTreeSet<ChangeId>,
        review: &BTreeMap<RepoPath, RevisionId>,
        pathspecs: &[Pathspec],
    ) -> Result<Vec<FileDiff>> {
        let bases = self.bases(parents)?;
        // One diff per distinct reviewed tip, `None` covering the files never marked.
        let mut groups: BTreeSet<Option<RevisionId>> = review.values().map(|revision| Some(*revision)).collect();
        groups.insert(None);
        let mut files = Vec::new();
        for reviewed in groups {
            let mut revisions = bases.clone();
            revisions.extend(reviewed);
            let base = self.merged(&revisions)?;
            let mut changed = self.changed_files_from(base, pathspecs)?;
            changed.retain(|file| review.get(file.path()).copied() == reviewed);
            files.extend(changed.into_iter().map(|file| FileDiff::new(file, base, self.tip)));
        }
        files.sort_by(|a, b| a.file.path().cmp(b.file.path()));
        Ok(files)
    }

    /// Whose review the obligations files at this branch's tip still ask for, of the files it
    /// changes against `parents`. A file is governed by the obligations file of its directory and
    /// of each directory above, up to one that does not inherit. Whoever has nothing left to read
    /// of a file, by their marks in `review`, has reviewed it.
    // TODO-someday(joel): whoever the change alters the obligations of, by editing these files or
    // a role, is to review that alteration.
    // TODO-someday(joel): cache by tip, bases and marks; home asks this of every change up for
    // review by all.
    pub fn asked(
        &self,
        parents: &BTreeSet<ChangeId>,
        review: &BTreeMap<Identity, BTreeMap<RepoPath, RevisionId>>,
    ) -> Result<Asked> {
        let tip = self.txn.repo.find_commit(self.tip.0)?.tree()?;
        let mut obligations: BTreeMap<Option<RepoPath>, Option<Obligations>> = BTreeMap::new();
        let mut governed = Vec::new();
        for file in self.changed_files(parents, &[])? {
            let mut directory = directory(file.path());
            loop {
                if !obligations.contains_key(&directory) {
                    let path = obligations_file(directory.as_ref());
                    let read = text(&tip, &path)?.map(|text| text.parse::<Obligations>());
                    let read = read.transpose().map_err(|error| format!("{path}: {error:?}"))?;
                    obligations.insert(directory.clone(), read);
                }
                let inherits = obligations[&directory].as_ref().is_none_or(|obligations| obligations.inherit);
                governed.push((file.path().clone(), directory.clone()));
                match directory {
                    Some(inner) if inherits => directory = self::directory(&inner),
                    _ => break,
                }
            }
        }
        let mut applying = Vec::new();
        for (path, directory) in &governed {
            for rule in obligations[directory].iter().flat_map(|obligations| &obligations.rules) {
                if rule.applies_to(directory.as_ref(), path)? {
                    applying.push((path, directory, rule));
                }
            }
        }
        if applying.is_empty() {
            return Ok(Asked::default());
        }

        let roles = roles(&tip)?;
        let mut left = BTreeMap::new();
        for (reviewer, marks) in review {
            let files = self.review_files(parents, marks, &[])?;
            left.insert(reviewer, files.into_iter().map(|file| file.path().clone()).collect::<BTreeSet<_>>());
        }
        let mut asked = Asked::default();
        for (path, directory, rule) in applying {
            let reviewed: BTreeSet<Identity> =
                left.iter().filter(|(_, left)| !left.contains(path)).map(|(reviewer, _)| (*reviewer).clone()).collect();
            for (demand, asked) in [(&rule.block, &mut asked.block), (&rule.follow, &mut asked.follow)] {
                let Some(demand) = demand else { continue };
                let people = demand
                    .asked(&roles, &reviewed)
                    .map_err(|error| format!("{}: {error:?}", obligations_file(directory.as_ref())))?;
                for person in people.into_iter().flatten() {
                    asked.entry(person).or_default().insert(path.clone());
                }
            }
        }
        Ok(asked)
    }

    /// The repository's config as this branch's tip has it.
    pub fn config(&self) -> Result<SharedConfig> {
        let tip = self.txn.repo.find_commit(self.tip.0)?.tree()?;
        let Some(text) = text(&tip, CONFIG_FILE)? else { return Ok(SharedConfig::default()) };
        Ok(text.parse::<SharedConfig>().map_err(|error| format!("{CONFIG_FILE}: {error:?}"))?)
    }

    /// The files whose tip holds conflict markers, as a conflicting [`Self::merge`] commits them
    /// until resolved, among those written by the revisions exclusive to this branch: any
    /// conflict older than those came from a parent, and is that parent's to resolve. A root is
    /// never conflicted, since landing refuses conflicts.
    pub fn conflicted_files(&self, parents: &BTreeSet<ChangeId>) -> Result<BTreeSet<RepoPath>> {
        if parents.is_empty() {
            return Ok(BTreeSet::new());
        }
        let txn = self.txn;
        let mut parent_tips = Vec::new();
        for parent in parents {
            parent_tips.push(txn.branch(parent)?.tip.0);
        }
        let mut written = BTreeSet::new();
        for info in txn.repo.rev_walk([self.tip.0]).with_hidden(parent_tips).all()? {
            written.extend(self.written_files(RevisionId(info?.id))?);
        }

        let marker = format!("{} ", "<".repeat(Conflict::DEFAULT_MARKER_SIZE.into()));
        let tip = txn.repo.find_commit(self.tip.0)?.tree()?;
        let mut conflicted = BTreeSet::new();
        for path in written {
            // A deleted file holds nothing.
            let Some(entry) = tip.lookup_entry_by_path(path.as_ref())? else { continue };
            if entry.object()?.data.lines().any(|line| line.starts_with(marker.as_bytes())) {
                conflicted.insert(path);
            }
        }
        Ok(conflicted)
    }

    /// The files `revision` itself writes: those differing from every one of its parents, so a
    /// merge counts only the files it did not take whole from one side, where its conflicts are.
    fn written_files(&self, revision: RevisionId) -> Result<BTreeSet<RepoPath>> {
        let repo = &self.txn.repo;
        let commit = repo.find_commit(revision.0)?;
        let tree = commit.tree()?;
        let changed_since = |from: Option<&gix::Tree<'_>>| -> Result<BTreeSet<RepoPath>> {
            Ok(tree::changed_files(repo, from, &tree, &[])?.into_iter().map(|file| file.path().clone()).collect())
        };
        let mut parents = commit.parent_ids();
        let Some(first) = parents.next() else { return changed_since(None) };
        let mut written = changed_since(Some(&repo.find_commit(first)?.tree()?))?;
        for parent in parents {
            let changed = changed_since(Some(&repo.find_commit(parent)?.tree()?))?;
            written.retain(|path| changed.contains(path));
        }
        Ok(written)
    }

    fn changed_files_from(&self, base: RevisionId, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
        let repo = &self.txn.repo;
        let base = repo.find_commit(base.0)?.tree()?;
        let tip = repo.find_commit(self.tip.0)?.tree()?;
        tree::changed_files(repo, Some(&base), &tip, pathspecs)
    }

    // TODO(joel): for users who are not used to stacking workflows, they may find the rebases encouraged by the change
    // DAG to be somewhat arduous or offputting. To avoid this, it might be good if Cabaret defaulted to a more
    // permissive merge driver. Perhaps we could integrate with mergiraf? They don't have a great interface though.
    // TODO(joel): note that one complication here is that unlike regular git, Cabaret encourages intermediate
    // conflicted states to be committed directly. This means that, to avoid bad conflicts, it needs to be the case that
    // conflicts are resolved in the same way across multiple machines, and thus that we should not allow users to vary
    // or set custom merge drivers.

    /// Merge `other` into this branch as part of `operation`, which names the commit: `None`
    /// when it already contains `other`, else the files left conflicted. A branch with nothing
    /// of its own fast-forwards instead.
    pub fn merge(&mut self, other: &Branch<'txn>, operation: &str) -> Result<Option<BTreeSet<RepoPath>>> {
        let txn = self.txn;
        if txn.is_predecessor(other.tip, self.tip)? {
            return Ok(None);
        }
        if txn.is_predecessor(self.tip, other.tip)? {
            self.tip = other.tip;
            return Ok(Some(BTreeSet::new()));
        }
        Ok(Some(self.merge_commit(other, format!("{operation}: merge {} into {}", other.id, self.id))?))
    }

    /// Land `other` into this branch as a commit of its own with `message`, so that this branch's
    /// first parents list what landed in it: `None` when it already contains `other`, else the
    /// files left conflicted.
    pub fn land(&mut self, other: &Branch<'txn>, message: String) -> Result<Option<BTreeSet<RepoPath>>> {
        if self.txn.is_predecessor(other.tip, self.tip)? {
            return Ok(None);
        }
        Ok(Some(self.merge_commit(other, message)?))
    }

    /// Commit the merge of `other` into this branch, returning the files left conflicted.
    fn merge_commit(&mut self, other: &Branch<'txn>, message: String) -> Result<BTreeSet<RepoPath>> {
        let txn = self.txn;
        // Labels are forced rather than read from config so the committed conflict text is
        // identical no matter whose clone performs the merge.
        let repo = &txn.repo;
        let labels =
            Labels { ancestor: Some("base".into()), current: Some(self.id.as_bstr()), other: Some(other.id.as_bstr()) };
        let mut merge = repo.merge_commits(self.tip, other.tip, labels, tree::merge_options(repo)?.into())?;
        let tree = TreeId(merge.tree_merge.tree.write()?.detach());
        let conflicts = merge
            .tree_merge
            .conflicts
            .iter()
            .filter(|conflict| conflict.is_unresolved(TreatAsUnresolved::default()))
            .flat_map(|conflict| [&conflict.ours, &conflict.theirs])
            .map(|change| RepoPath::from_bytes(change.location()))
            .collect::<Result<_>>()?;

        self.tip = txn.commit(tree, vec![self.tip, other.tip], message)?;
        Ok(conflicts)
    }
}

/// The directory holding `path`; `None` for the root.
fn directory(path: &RepoPath) -> Option<RepoPath> {
    let (directory, _) = path.as_ref().rsplit_once('/')?;
    Some(directory.parse().expect("the directory of a path is a path"))
}

fn obligations_file(directory: Option<&RepoPath>) -> String {
    match directory {
        Some(directory) => format!("{directory}/{OBLIGATIONS_FILE}"),
        None => OBLIGATIONS_FILE.to_owned(),
    }
}

/// The text of the file at `path` in `tree`; `None` when nothing is there.
fn text(tree: &gix::Tree<'_>, path: &str) -> Result<Option<String>> {
    let Some(entry) = tree.lookup_entry_by_path(path)? else { return Ok(None) };
    let read = || Ok::<_, Error>(String::from_utf8(entry.object()?.try_into_blob()?.take_data())?);
    Ok(Some(read().map_err(|error| format!("{path}: {error:?}"))?))
}

/// The roles `tree` declares.
fn roles(tree: &gix::Tree<'_>) -> Result<Roles> {
    let mut declared = BTreeMap::new();
    if let Some(directory) = tree.lookup_entry_by_path(ROLES_DIRECTORY)? {
        for entry in directory.object()?.try_into_tree()?.iter() {
            let path = format!("{ROLES_DIRECTORY}/{}", entry?.filename());
            let read = || {
                let name: RoleName = path.rsplit_once('/').expect("a role's file is in a directory").1.parse()?;
                let text = text(tree, &path)?.expect("the file was just listed");
                Ok::<_, Error>((name, text.parse::<Role>()?))
            };
            let (name, role) = read().map_err(|error| format!("{path}: {error:?}"))?;
            declared.insert(name, role);
        }
    }
    Ok(Roles::resolve(&declared).map_err(|error| format!("{ROLES_DIRECTORY}: {error:?}"))?)
}
