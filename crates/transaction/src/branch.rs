//! A change's branch: the one ref of a change that a workspace can hold.

use std::collections::{BTreeMap, BTreeSet};

use cabaret_types::{
    ChangeId, ChangeIdRef, ChangedFile, Demand, Error, FileDiff, Identity, Obligations, Part, Pathspec, RepoPath,
    Result, RevisionId, Role, RoleName, Roles, Rule, SharedConfig, TreeId,
};
use gix::{
    bstr::ByteSlice,
    merge::{
        blob::builtin_driver::text::{Conflict, Labels},
        tree::TreatAsUnresolved,
    },
};
use nonempty_collections::NEBTreeSet;

use crate::{metadata::Metadata, transaction::Transaction, tree};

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
    /// The obligations and role files that cannot be read, or ask what the roles cannot give,
    /// each with why; their rules ask nobody. A role that names another wrongly is laid to the
    /// roles directory.
    pub broken: BTreeMap<RepoPath, String>,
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

    /// The revisions this branch is measured against, given its change's `metadata`: the merge
    /// base with each of its parents, keeping only the maximal ones. A root is its own base, so
    /// presents no diff. So would a landed change, its parent holding all of it, so it stays
    /// measured against what its land recorded.
    pub fn bases(&self, metadata: &Metadata<'_>) -> Result<NEBTreeSet<RevisionId>> {
        assert_eq!(metadata.id(), self.id(), "a branch is measured by its own change's metadata");
        if let Some(landed) = metadata.landed_at(self.tip) {
            return Ok(landed.bases.clone());
        }
        let txn = self.txn;
        let merge_base = |parent: &ChangeId| {
            txn.merge_base(self.tip, txn.branch(parent)?.tip)?
                .ok_or_else(|| Error::from(format!("{} shares no history with {parent}", self.id)))
        };
        let mut parents = metadata.parents.iter();
        let Some(first) = parents.next() else { return Ok(NEBTreeSet::new(self.tip)) };
        let mut candidates = NEBTreeSet::new(merge_base(first)?);
        for parent in parents {
            candidates.insert(merge_base(parent)?);
        }
        txn.maximal_revisions(&candidates)
    }

    /// The revision this branch's diff is computed against.
    pub fn base(&self, metadata: &Metadata<'_>) -> Result<RevisionId> { self.merged(&self.bases(metadata)?) }

    /// Several revisions merge into a virtual one, as git's recursive merge does; it lives only
    /// in the object database and is the same commit for the same revisions.
    fn merged(&self, revisions: &NEBTreeSet<RevisionId>) -> Result<RevisionId> {
        let revisions = self.txn.maximal_revisions(revisions)?;
        let repo = &self.txn.repo;
        let merged =
            repo.virtual_merge_base(revisions.iter().map(|revision| revision.0), repo.tree_merge_options()?)?;
        Ok(RevisionId(merged.commit_id.detach()))
    }

    /// The file-level changes this branch presents against its base, restricted to those
    /// matching `pathspecs` (all when empty).
    pub fn changed_files(&self, metadata: &Metadata<'_>, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
        self.changed_files_from(self.base(metadata)?, pathspecs)
    }

    /// The file-level changes a reviewer has left to read; see [`Self::review_diffs`].
    pub fn review_files(
        &self,
        metadata: &Metadata<'_>,
        review: &BTreeMap<RepoPath, RevisionId>,
        pathspecs: &[Pathspec],
    ) -> Result<Vec<ChangedFile>> {
        Ok(self.review_diffs(metadata, review, pathspecs)?.into_iter().map(|diff| diff.file).collect())
    }

    /// The file-level changes a reviewer has left to read against the bases, given `review`, the
    /// tip they last marked each file reviewed at: each file as the tip differs from the bases
    /// merged with that tip, so only what has changed since remains to read, or from the plain
    /// base for a file never marked. Files are keyed by where they end up.
    pub fn review_diffs(
        &self,
        metadata: &Metadata<'_>,
        review: &BTreeMap<RepoPath, RevisionId>,
        pathspecs: &[Pathspec],
    ) -> Result<Vec<FileDiff>> {
        let bases = self.bases(metadata)?;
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
    /// changes against its base. A file is governed by the obligations file of its directory and
    /// of each directory above, up to one that does not inherit. Whoever the branch alters the
    /// obligations of is asked besides to review the files that do so; see [`Self::altered`].
    /// Whoever has nothing left to read of a file, by their marks in `metadata`, has reviewed it.
    // TODO-someday(joel): cache by tip, bases and marks; home asks this of every change up for
    // review by all.
    pub fn asked(&self, metadata: &Metadata<'_>) -> Result<Asked> {
        let tip = self.txn.repo.find_commit(self.tip.0)?.tree()?;
        let mut asked = Asked::default();
        let mut obligations: BTreeMap<Option<RepoPath>, Option<Obligations>> = BTreeMap::new();
        let mut governed = Vec::new();
        let mut governing = Vec::new();
        for file in self.changed_files(metadata, &[])? {
            if governs(file.path()) {
                governing.push(file.path().clone());
            }
            let mut directory = directory(file.path());
            loop {
                if !obligations.contains_key(&directory) {
                    let path = obligations_file(directory.as_ref());
                    let read = match text(&tip, &path)?.map(|text| text?.parse::<Obligations>()) {
                        Some(Err(error)) => {
                            asked.broken.insert(path, format!("{error:?}"));
                            None
                        }
                        Some(Ok(read)) => Some(read),
                        None => None,
                    };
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

        if !(applying.is_empty() && governing.is_empty())
            && let Some(roles) = roles(&tip, &mut asked.broken)?
        {
            let mut left = BTreeMap::new();
            for (reviewer, marks) in &metadata.review {
                let files = self.review_files(metadata, marks, &[])?;
                left.insert(reviewer, files.into_iter().map(|file| file.path().clone()).collect::<BTreeSet<_>>());
            }
            let altered = self.altered(metadata, &tip, &roles, &governing)?;
            for (altered, level) in [(altered.block, &mut asked.block), (altered.follow, &mut asked.follow)] {
                for (person, mut files) in altered {
                    files.retain(|file| left.get(&person).is_none_or(|left| left.contains(file)));
                    if !files.is_empty() {
                        level.entry(person).or_default().extend(files);
                    }
                }
            }
            for (path, directory, rule) in applying {
                let reviewed: BTreeSet<Identity> = left
                    .iter()
                    .filter(|(_, left)| !left.contains(path))
                    .map(|(reviewer, _)| (*reviewer).clone())
                    .collect();
                for (demand, level) in [(&rule.block, &mut asked.block), (&rule.follow, &mut asked.follow)] {
                    let Some(demand) = demand else { continue };
                    match demand.asked(&roles, &reviewed) {
                        Ok(people) => {
                            for person in people.into_iter().flatten() {
                                level.entry(person).or_default().insert(path.clone());
                            }
                        }
                        Err(error) => {
                            asked.broken.insert(obligations_file(directory.as_ref()), format!("{error:?}"));
                        }
                    }
                }
            }
        }
        Ok(asked)
    }

    /// The repository's config as this branch's tip has it.
    pub fn config(&self) -> Result<SharedConfig> {
        let tip = self.txn.repo.find_commit(self.tip.0)?.tree()?;
        let path: RepoPath = CONFIG_FILE.parse().expect("the config file is a path");
        let Some(text) = text(&tip, &path)? else { return Ok(SharedConfig::default()) };
        Ok(text?.parse::<SharedConfig>().map_err(|error| format!("{CONFIG_FILE}: {error:?}"))?)
    }

    /// Whom the branch alters the obligations of, each with the files among `governing`, the
    /// obligations and role files it changes, that do so; all of them, reviewed or not.
    ///
    /// - A role file alters whoever is in different roles at the tip, as `roles` has them, than at the base. A land
    ///   waits for them when any obligations file of the tip or the base asks a role they gained or lost to block; they
    ///   follow when one only asks it to follow; and a role nothing asks for alters nobody.
    /// - An obligations file alters whoever its rules name differently at the tip than at the base, a rule naming those
    ///   its demands could ask under the roles of that side. A land waits for them when a rule that differs asks them
    ///   to block, and they follow otherwise.
    /// - An obligations file that starts or stops inheriting alters besides whoever the files it inherits at the tip
    ///   name, likewise.
    ///
    /// A file that cannot be read, on either side, names nobody.
    fn altered(
        &self,
        metadata: &Metadata<'_>,
        tip: &gix::Tree<'_>,
        roles: &Roles,
        governing: &[RepoPath],
    ) -> Result<Asked> {
        let mut altered = Asked::default();
        if governing.is_empty() {
            return Ok(altered);
        }
        let base = self.txn.repo.find_commit(self.base(metadata)?.0)?.tree()?;
        let base_roles = self::roles(&base, &mut BTreeMap::new())?.unwrap_or_default();
        let read = |tree: &gix::Tree<'_>, path: &RepoPath| {
            Ok::<_, Error>(text(tree, path)?.and_then(|text| text.ok()?.parse::<Obligations>().ok()))
        };
        let inherits = |obligations: &Option<Obligations>| obligations.as_ref().is_none_or(|read| read.inherit);
        let (role_files, obligations_files): (Vec<_>, Vec<_>) =
            governing.iter().partition(|file| file.as_ref().starts_with(ROLES_DIRECTORY));

        let (before, after) = (base_roles.held(), roles.held());
        let mut used = RolesUsed::default();
        if !role_files.is_empty() {
            used.read(&base)?;
            used.read(tip)?;
        }
        let none = BTreeSet::new();
        for person in before.keys().chain(after.keys()) {
            let (before, after) = (before.get(person).unwrap_or(&none), after.get(person).unwrap_or(&none));
            let mut moved = before.symmetric_difference(after);
            let asked = if moved.clone().any(|role| used.block.contains(*role)) {
                &mut altered.block
            } else if moved.any(|role| used.follow.contains(*role)) {
                &mut altered.follow
            } else {
                continue;
            };
            asked.entry((*person).clone()).or_default().extend(role_files.iter().copied().cloned());
        }
        for file in obligations_files {
            let (before, after) = (read(&base, file)?, read(tip, file)?);
            let mut differing = Vec::new();
            let (named_before, named_after) = (named(before.as_ref(), &base_roles), named(after.as_ref(), roles));
            differing.extend(named_before.iter().filter(|naming| !named_after.contains(naming)));
            differing.extend(named_after.iter().filter(|naming| !named_before.contains(naming)));
            let mut above = Vec::new();
            if inherits(&before) != inherits(&after) {
                let mut directory = directory(file).and_then(|kept| self::directory(&kept));
                while let Some(inner) = directory {
                    directory = self::directory(&inner);
                    let read = read(tip, &obligations_file(directory.as_ref()))?;
                    let inherits = inherits(&read);
                    above.push(read);
                    if !inherits {
                        break;
                    }
                }
            }
            let named_above: Vec<_> = above.iter().flat_map(|above| named(above.as_ref(), roles)).collect();
            for (person, blocks, _) in differing.into_iter().chain(&named_above) {
                let asked = if *blocks { &mut altered.block } else { &mut altered.follow };
                asked.entry(person.clone()).or_default().insert(file.clone());
            }
        }
        for (person, files) in &altered.block {
            if let Some(followed) = altered.follow.get_mut(person) {
                followed.retain(|file| !files.contains(file));
            }
        }
        altered.follow.retain(|_, files| !files.is_empty());
        Ok(altered)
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
    /// first parents list what landed in it, returning the files left conflicted. One it already
    /// contains has nothing to land: retiring it is archiving's job.
    pub fn land(&mut self, other: &Branch<'txn>, message: String) -> Result<BTreeSet<RepoPath>> {
        if self.txn.is_predecessor(other.tip, self.tip)? {
            Err(format!("{} adds nothing to {}; archive it instead", other.id, self.id))?;
        }
        self.merge_commit(other, message)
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

/// Whether `path` is an obligations file or a role file.
fn governs(path: &RepoPath) -> bool {
    let path: &str = path.as_ref();
    path == OBLIGATIONS_FILE
        || path.ends_with(&format!("/{OBLIGATIONS_FILE}"))
        || path.starts_with(&format!("{ROLES_DIRECTORY}/"))
}

/// The roles that obligations files ask for, apart by whether a land waits for them.
#[derive(Default)]
struct RolesUsed {
    block: BTreeSet<RoleName>,
    follow: BTreeSet<RoleName>,
}

impl RolesUsed {
    // TODO-someday(joel): this reads every directory of the tree; keep the answer per tree.
    /// Add the roles asked for by the obligations file of `tree` and of every directory below
    /// it. A file that cannot be read asks for none.
    fn read(&mut self, tree: &gix::Tree<'_>) -> Result<()> {
        let file: RepoPath = OBLIGATIONS_FILE.parse().expect("the obligations file is a path");
        let obligations = text(tree, &file)?.and_then(|text| text.ok()?.parse::<Obligations>().ok());
        for rule in obligations.iter().flat_map(|obligations| &obligations.rules) {
            self.block.extend(rule.block.iter().flat_map(roles_of));
            self.follow.extend(rule.follow.iter().flat_map(roles_of));
        }
        for entry in tree.iter() {
            let entry = entry?;
            if entry.mode().is_tree() {
                self.read(&entry.object()?.into_tree())?;
            }
        }
        Ok(())
    }
}

/// The roles `demand` names.
fn roles_of(demand: &Demand) -> impl Iterator<Item = RoleName> {
    let parts = demand.0.iter().flat_map(|alternative| alternative.0.iter());
    parts.filter_map(|part| match part {
        Part::Role { role, .. } => Some(role.clone()),
        Part::Person(_) => None,
    })
}

/// Whom each rule of `obligations` names under `roles`, and whether it asks them to block: those
/// its demands could ask. A demand the roles cannot meet names nobody.
fn named<'a>(obligations: Option<&'a Obligations>, roles: &Roles) -> Vec<(Identity, bool, &'a Rule)> {
    let people = |demand: &Option<Demand>| -> BTreeSet<Identity> {
        let asked = demand.as_ref().and_then(|demand| demand.asked(roles, &BTreeSet::new()).ok().flatten());
        asked.into_iter().flatten().collect()
    };
    let mut named = Vec::new();
    for rule in obligations.into_iter().flat_map(|obligations| &obligations.rules) {
        let (block, follow) = (people(&rule.block), people(&rule.follow));
        named.extend(follow.difference(&block).map(|person| (person.clone(), false, rule)));
        named.extend(block.into_iter().map(|person| (person, true, rule)));
    }
    named
}

/// The directory holding `path`; `None` for the root.
fn directory(path: &RepoPath) -> Option<RepoPath> {
    let (directory, _) = path.as_ref().rsplit_once('/')?;
    Some(directory.parse().expect("the directory of a path is a path"))
}

fn obligations_file(directory: Option<&RepoPath>) -> RepoPath {
    let path = match directory {
        Some(directory) => format!("{directory}/{OBLIGATIONS_FILE}"),
        None => OBLIGATIONS_FILE.to_owned(),
    };
    path.parse().expect("a path under a directory is a path")
}

/// The text of the file at `path` in `tree`, or why it is not text; `None` when nothing is there.
fn text(tree: &gix::Tree<'_>, path: &RepoPath) -> Result<Option<std::result::Result<String, Error>>> {
    let Some(entry) = tree.lookup_entry_by_path(path.as_ref())? else { return Ok(None) };
    let data = entry.object()?.try_into_blob()?.take_data();
    Ok(Some(String::from_utf8(data).map_err(Error::from)))
}

/// The roles `tree` declares; `None` when they cannot be read, with why added to `broken`.
fn roles(tree: &gix::Tree<'_>, broken: &mut BTreeMap<RepoPath, String>) -> Result<Option<Roles>> {
    let roles_directory: RepoPath = ROLES_DIRECTORY.parse().expect("the roles directory is a path");
    let mut declared = BTreeMap::new();
    let mut unread = false;
    if let Some(directory) = tree.lookup_entry_by_path(ROLES_DIRECTORY)? {
        for entry in directory.object()?.try_into_tree()?.iter() {
            let name = entry?.filename().to_string();
            let path: RepoPath = format!("{ROLES_DIRECTORY}/{name}").parse()?;
            let read = || {
                let text = text(tree, &path)?.expect("the file was just listed")?;
                Ok::<_, Error>((name.parse::<RoleName>()?, text.parse::<Role>()?))
            };
            match read() {
                Ok((name, role)) => {
                    declared.insert(name, role);
                }
                Err(error) => {
                    broken.insert(path, format!("{error:?}"));
                    unread = true;
                }
            }
        }
    }
    if unread {
        return Ok(None);
    }
    Ok(match Roles::resolve(&declared) {
        Ok(roles) => Some(roles),
        Err(error) => {
            broken.insert(roles_directory, format!("{error:?}"));
            None
        }
    })
}
