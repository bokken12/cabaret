//! Review of a change: what its reviewers have left to read, whom its obligations ask, and what
//! of that keeps it from landing.

use std::collections::{BTreeMap, BTreeSet};

use cabaret_types::{
    ChangeIdRef, ChangedFile, Demand, Error, FileDiff, Identity, Obligations, Part, Pathspec, RepoPath, Result,
    Reviewing, Role, RoleName, Roles, Rule, safeguard::Safeguard,
};
use nonempty_collections::NEBTreeSet;

use crate::{
    branch::{Branch, text},
    metadata::{Metadata, Reviewed},
    transaction::Transaction,
};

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

impl Branch<'_> {
    /// Who a change is up for review by. A landed one is past being held back from anyone, so
    /// whoever it asks has their review of it left, whatever stage it landed at.
    pub fn reviewing(&self, metadata: &Metadata<'_>) -> Reviewing {
        match metadata.landed_at(self.tip) {
            Some(_) => Reviewing::All,
            None => metadata.reviewing,
        }
    }

    /// The files `reviewer` has left to review of a change, restricted to `pathspecs` (all when
    /// empty); see [`Self::unread_diffs`]. An owner reviews every file, unless they wrote the change
    /// on its forge; see [`Metadata::reviews_every_file`]. Anyone else reviews the files
    /// that obligations ask them for, and only once the change is up for review by all; broken
    /// obligations ask nobody, being the owners' to fix first.
    pub fn review_diffs(
        &self,
        metadata: &Metadata<'_>,
        reviewer: &Identity,
        pathspecs: &[Pathspec],
    ) -> Result<Vec<FileDiff>> {
        let mut diffs = self.unread_diffs(metadata, metadata.reviewed(reviewer), pathspecs)?;
        if metadata.reviews_every_file(reviewer) {
            return Ok(diffs);
        }
        if self.reviewing(metadata) != Reviewing::All {
            return Ok(Vec::new());
        }
        let asked = self.asked(metadata)?;
        // A broken change is its owners' to fix before anyone else reads it.
        if !asked.broken.is_empty() {
            return Ok(Vec::new());
        }
        let asked: BTreeSet<&RepoPath> =
            [&asked.block, &asked.follow].into_iter().filter_map(|asked| asked.get(reviewer)).flatten().collect();
        diffs.retain(|diff| asked.contains(diff.file.path()));
        Ok(diffs)
    }

    /// Those a land waits for the review of: owners with files left, since owners are to review every
    /// file of their changes, and whoever a blocking obligation still asks; broken obligations ask
    /// nobody, and are refused on their own.
    pub fn unreviewed(&self, metadata: &Metadata<'_>) -> Result<BTreeSet<Identity>> {
        let mut reviewers = BTreeSet::new();
        for owner in metadata.owners.iter().filter(|owner| metadata.reviews_every_file(owner)) {
            if !self.unread_files(metadata, metadata.reviewed(owner), &[])?.is_empty() {
                reviewers.insert(owner.clone());
            }
        }
        reviewers.extend(self.asked(metadata)?.block.into_keys());
        Ok(reviewers)
    }

    /// The files each reviewer of a change has left to review. Its reviewers are its owners, who
    /// review every file, and whoever else obligations ask or has marked files, who reviews what
    /// obligations still ask them for.
    fn left_to_review(&self, metadata: &Metadata<'_>) -> Result<BTreeMap<Identity, BTreeSet<RepoPath>>> {
        let mut left: BTreeMap<Identity, BTreeSet<RepoPath>> =
            metadata.reviewers().into_iter().map(|reviewer| (reviewer.clone(), BTreeSet::new())).collect();
        let asked = self.asked(metadata)?;
        for (reviewer, files) in asked.block.into_iter().chain(asked.follow) {
            left.entry(reviewer).or_default().extend(files);
        }
        for owner in metadata.owners.iter().filter(|owner| metadata.reviews_every_file(owner)) {
            let files = self.unread_files(metadata, metadata.reviewed(owner), &[])?;
            left.insert(owner.clone(), files.iter().map(|file| file.path().clone()).collect());
        }
        Ok(left)
    }

    /// The file-level changes a reviewer has left to read; see [`Self::unread_diffs`].
    pub fn unread_files(
        &self,
        metadata: &Metadata<'_>,
        review: Reviewed<'_>,
        pathspecs: &[Pathspec],
    ) -> Result<Vec<ChangedFile>> {
        Ok(self.unread_diffs(metadata, review, pathspecs)?.into_iter().map(|diff| diff.file).collect())
    }

    /// The file-level changes a reviewer has left to read against the bases, given `review`, the
    /// tip they last marked each file reviewed at, a file never marked counting as reviewed where
    /// they last reviewed the whole change, or else at the base: each file as the tip differs from
    /// that revision with the bases merged in as a rebase would, so only what has changed since
    /// remains to read. Files are keyed by where they end up.
    pub fn unread_diffs(
        &self,
        metadata: &Metadata<'_>,
        review: Reviewed<'_>,
        pathspecs: &[Pathspec],
    ) -> Result<Vec<FileDiff>> {
        let bases = self.parent_bases(metadata)?;
        let unmarked = review.whole.unwrap_or(self.merged(bases.first().tip, &bases)?);
        let reviewed_at = |path: &RepoPath| review.files.get(path).copied().unwrap_or(unmarked);
        let mut files = Vec::new();
        for reviewed in review.files.values().copied().chain([unmarked]).collect::<BTreeSet<_>>() {
            let before = self.merged(reviewed, &bases)?;
            let mut changed = self.changed_files_from(before, pathspecs)?;
            changed.retain(|file| reviewed_at(file.path()) == reviewed);
            files.extend(changed.into_iter().map(|file| FileDiff::new(file, before, self.tip)));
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
        let tip = self.txn().repo.find_commit(self.tip.0)?.tree()?;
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
            for reviewer in metadata.reviewers() {
                let files = self.unread_files(metadata, metadata.reviewed(reviewer), &[])?;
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
        let base = self.txn().repo.find_commit(self.base(metadata)?.0)?.tree()?;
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
}

impl<'txn> Transaction<'txn> {
    /// What of review keeps `change_id` from landing into its one parent, whoever asks and whatever
    /// they would allow; nothing once its review lets it land.
    pub fn review_left(&'txn self, change_id: &ChangeIdRef) -> Result<Vec<Safeguard>> {
        let metadata = self.metadata(change_id)?;
        if metadata.archived {
            Err(format!("{change_id} is archived"))?;
        }
        self.review_safeguards(metadata, self.branch(change_id)?, &metadata.landing_parent()?)
    }

    /// What of review keeps `child` from landing into `parent_id`: files its reviewers have left,
    /// obligations that cannot be read, owners yet to endorse or too few of them, so that nobody but
    /// its author need have read it, and review left of the parent itself.
    pub fn review_safeguards(
        &'txn self,
        child: &Metadata<'txn>,
        child_branch: &Branch<'txn>,
        parent_id: &ChangeIdRef,
    ) -> Result<Vec<Safeguard>> {
        let mut safeguards = Vec::new();
        if let Some(reviewers) = NEBTreeSet::try_from_set(child_branch.unreviewed(child)?) {
            safeguards.push(Safeguard::Unreviewed { reviewers });
        }
        let broken = child_branch.asked(child)?.broken;
        if let Some(files) = NEBTreeSet::try_from_set(broken.into_keys().collect()) {
            safeguards.push(Safeguard::BrokenObligations { files });
        }
        if let Some(owners) = NEBTreeSet::try_from_set(child.unendorsed()) {
            safeguards.push(Safeguard::Unendorsed { owners });
        }
        let minimum = child_branch.config()?.minimum_owners.get();
        if child.owners.len() < minimum {
            safeguards.push(Safeguard::FewOwners { owners: child.owners.len(), minimum });
        }
        let parent = self.metadata(parent_id)?;
        // A root has no diff of its own to review.
        if !parent.is_root()
            && let Some(reviewers) = NEBTreeSet::try_from_set(self.branch(parent_id)?.unreviewed(parent)?)
        {
            safeguards.push(Safeguard::ParentUnreviewed { parent: parent_id.to_owned(), reviewers });
        }
        Ok(safeguards)
    }
}

/// Put a change up for review by all once its owners are done with it: each has reviewed every
/// file and endorsed, and they are as many as the repository asks. Only from review by owners:
/// a change up for review by no one waits for an owner to endorse it. Asked only as an
/// endorsement is made, so review never widens while nobody is acting on it.
pub fn open_to_all(metadata: &mut Metadata<'_>, branch: &Branch<'_>) -> Result<()> {
    if metadata.reviewing != Reviewing::Owners
        || !metadata.unendorsed().is_empty()
        || metadata.owners.len() < branch.config()?.minimum_owners.get()
    {
        return Ok(());
    }
    for owner in metadata.owners.iter().filter(|owner| metadata.reviews_every_file(owner)) {
        if !branch.unread_files(metadata, metadata.reviewed(owner), &[])?.is_empty() {
            return Ok(());
        }
    }
    metadata.reviewing = Reviewing::All;
    Ok(())
}

/// Carry review across the land of `child` into `parent`, whose branch the land moved from
/// `before` to `landed`, so that nobody reads the child's work twice. It is carried for whoever
/// reviews either change, by what they had left of each before the land, one who does not review a
/// change having nothing left of it:
///
/// - Nothing left of the child, or nothing left of the parent: what the land brought them to review in the parent is
///   marked reviewed at the landed tip. Files they already had left of the parent stay left, and with them what the
///   child did to those files.
/// - Something left of both: what they had left of the child is marked reviewed at its tip, since they will read it as
///   part of the parent.
pub fn carry_review<'txn>(
    child: &mut Metadata<'txn>,
    child_branch: &Branch<'txn>,
    parent: &mut Metadata<'txn>,
    before: &Branch<'txn>,
    landed: &Branch<'txn>,
) -> Result<()> {
    let left_of_child = child_branch.left_to_review(child)?;
    let left_before = before.left_to_review(parent)?;
    let left_landed = landed.left_to_review(parent)?;
    let none = BTreeSet::new();
    let reviewers: BTreeSet<&Identity> =
        left_of_child.keys().chain(left_before.keys()).chain(left_landed.keys()).collect();
    for reviewer in reviewers {
        let [left_of_child, left_before, left_landed] =
            [&left_of_child, &left_before, &left_landed].map(|left| left.get(reviewer).unwrap_or(&none));
        let (metadata, files, revision) = match left_of_child.is_empty() || left_before.is_empty() {
            true => (&mut *parent, left_landed - left_before, landed.tip),
            false => (&mut *child, left_of_child.clone(), child_branch.tip),
        };
        if !files.is_empty() {
            metadata.review.entry(reviewer.clone()).or_default().extend(files.into_iter().map(|file| (file, revision)));
        }
    }
    Ok(())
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
