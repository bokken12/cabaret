//! Whom obligations files ask to review a change.

use std::collections::{BTreeMap, BTreeSet};

use cabaret_types::{
    ChangedFile, Demand, Error, Identity, Obligations, Part, RepoPath, Result, RevisionId, Role, RoleName, Roles, Rule,
};

use super::{Change, tree::text};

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

impl Change<'_> {
    /// The roles this change's tip declares, none when they cannot be read, which [`Self::asked`] reports.
    pub fn roles(&self) -> Result<Roles> {
        let tip = self.txn().repo.find_commit(self.tip.0)?.tree()?;
        Ok(roles(&tip, &mut BTreeMap::new())?.unwrap_or_default())
    }

    /// Whose review obligations files still ask for, of the files this change changes against its
    /// base. Those of the base ask as well as those of the tip, each under its own roles, so that a
    /// change cannot edit away who reviews it, and a moved file answers to where it was as well as
    /// to where it is. A file is governed by the obligations file of its directory and of each
    /// directory above, up to one that does not inherit. Whoever the change alters the obligations
    /// of is asked besides to review the files that do so; see [`Self::altered`]. Whoever has
    /// nothing left to read of a file, by their marks, has reviewed it.
    // TODO-someday(joel): cache by tip, bases and marks; home asks this of every change up for
    // review by all.
    pub fn asked(&self) -> Result<Asked> {
        let tree = |revision: RevisionId| Ok::<_, Error>(self.txn().repo.find_commit(revision.0)?.tree()?);
        let files = self.changed_files(&[])?;
        let mut asked = Asked::default();
        let tip = Rules::read(tree(self.tip)?, &files, &mut asked.broken)?;
        // What cannot be read at the base is not this change's to fix.
        let base = Rules::read(tree(self.base()?)?, &files, &mut BTreeMap::new())?;
        let governing: Vec<_> = files
            .iter()
            .flat_map(|file| {
                held_at(file).filter(|path| governs(path)).map(|path| Governing { path, file: file.path() })
            })
            .collect();
        if tip.applying.is_empty() && base.applying.is_empty() && governing.is_empty() {
            return Ok(asked);
        }

        let mut left = BTreeMap::new();
        for reviewer in self.reviewers() {
            left.insert(reviewer, self.unread(reviewer)?);
        }
        if let Some(roles) = &tip.roles {
            let altered = self.altered(&tip.tree, roles, &governing)?;
            for (altered, level) in [(altered.block, &mut asked.block), (altered.follow, &mut asked.follow)] {
                for (person, mut files) in altered {
                    files.retain(|file| left.get(&person).is_none_or(|left| left.contains(file)));
                    if !files.is_empty() {
                        level.entry(person).or_default().extend(files);
                    }
                }
            }
        }
        for (side, broken) in [(&tip, Some(&mut asked.broken)), (&base, None)] {
            let mut unmeetable = BTreeMap::new();
            let Some(roles) = &side.roles else { continue };
            for (file, directory, rule) in side.applying() {
                let reviewed: BTreeSet<Identity> = left
                    .iter()
                    .filter(|(_, left)| !left.contains(file))
                    .map(|(reviewer, _)| (*reviewer).clone())
                    .collect();
                for (demand, level) in [(&rule.block, &mut asked.block), (&rule.follow, &mut asked.follow)] {
                    let Some(demand) = demand else { continue };
                    match demand.asked(roles, &reviewed) {
                        Ok(people) => {
                            for person in people.into_iter().flatten() {
                                level.entry(person).or_default().insert(file.clone());
                            }
                        }
                        Err(error) => {
                            unmeetable.insert(obligations_file(directory), format!("{error:?}"));
                        }
                    }
                }
            }
            if let Some(broken) = broken {
                broken.extend(unmeetable);
            }
        }
        Ok(asked)
    }

    /// The obligations and role files `parent` has changed since this change's base that bear on who
    /// is to review it: any role file, and the obligations file of any directory above a file it
    /// changes. All of them for a change to a role file, as any rule may ask for the role.
    pub fn stale_obligations(&self, parent: &Change<'_>) -> Result<BTreeSet<RepoPath>> {
        let mut stale: BTreeSet<RepoPath> = self
            .changed_files_between(self.base()?, parent.tip, &[])?
            .iter()
            .flat_map(ChangedFile::paths)
            .filter(|path| governs(path))
            .cloned()
            .collect();
        if stale.is_empty() {
            return Ok(stale);
        }
        let changed = self.changed_files(&[])?;
        let changed: Vec<&RepoPath> = changed.iter().flat_map(ChangedFile::paths).collect();
        let role_file = |path: &RepoPath| path.as_ref().starts_with(&format!("{ROLES_DIRECTORY}/"));
        if !changed.iter().any(|path| role_file(path)) {
            stale.retain(|path| {
                let above = path.as_ref().strip_suffix(OBLIGATIONS_FILE);
                role_file(path)
                    || above.is_some_and(|above| changed.iter().any(|path| path.as_ref().starts_with(above)))
            });
        }
        Ok(stale)
    }

    /// Whom the change alters the obligations of, each with the files that do so among those
    /// `governing`; all of them, reviewed or not.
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
    fn altered(&self, tip: &gix::Tree<'_>, roles: &Roles, governing: &[Governing<'_>]) -> Result<Asked> {
        let mut altered = Asked::default();
        if governing.is_empty() {
            return Ok(altered);
        }
        let base = self.txn().repo.find_commit(self.base()?.0)?.tree()?;
        let base_roles = self::roles(&base, &mut BTreeMap::new())?.unwrap_or_default();
        let read = |tree: &gix::Tree<'_>, path: &RepoPath| {
            Ok::<_, Error>(text(tree, path)?.and_then(|text| text.ok()?.parse::<Obligations>().ok()))
        };
        let inherits = |obligations: &Option<Obligations>| obligations.as_ref().is_none_or(|read| read.inherit);
        let (role_files, obligations_files): (Vec<_>, Vec<_>) =
            governing.iter().partition(|governing| governing.path.as_ref().starts_with(ROLES_DIRECTORY));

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
            asked
                .entry((*person).clone())
                .or_default()
                .extend(role_files.iter().map(|governing| governing.file.clone()));
        }
        for Governing { path, file } in obligations_files {
            let (before, after) = (read(&base, path)?, read(tip, path)?);
            let mut differing = Vec::new();
            let (named_before, named_after) = (named(before.as_ref(), &base_roles), named(after.as_ref(), roles));
            differing.extend(named_before.iter().filter(|naming| !named_after.contains(naming)));
            differing.extend(named_after.iter().filter(|naming| !named_before.contains(naming)));
            let mut above = Vec::new();
            if inherits(&before) != inherits(&after) {
                let mut directory = directory(path).and_then(|kept| self::directory(&kept));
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
                asked.entry(person.clone()).or_default().insert((*file).clone());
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

/// An obligations or role file a change edits, adds, deletes, or moves to or from `path`, and the
/// changed `file` review of that is review of.
struct Governing<'a> {
    path: &'a RepoPath,
    file: &'a RepoPath,
}

/// The paths a changed file is held at, on either side: a move leaves the one it was at, where a
/// copy does not.
fn held_at(file: &ChangedFile) -> impl Iterator<Item = &RepoPath> {
    let from = match file {
        ChangedFile::Renamed { from, .. } => Some(from),
        ChangedFile::Added { .. }
        | ChangedFile::Deleted { .. }
        | ChangedFile::Modified { .. }
        | ChangedFile::Copied { .. } => None,
    };
    from.into_iter().chain([file.path()])
}

/// What the obligations files of one side of a change ask of the files it changes.
struct Rules<'repo> {
    tree: gix::Tree<'repo>,
    /// `None` when they cannot be read.
    roles: Option<Roles>,
    /// Those of each directory at or above a changed file, `None` for one with none that can be read.
    obligations: BTreeMap<Option<RepoPath>, Option<Obligations>>,
    /// Each changed file with a directory whose obligations file has a rule for it, and which rule.
    applying: BTreeSet<(RepoPath, Option<RepoPath>, usize)>,
}

impl<'repo> Rules<'repo> {
    /// Those of `tree` for `files`, with what cannot be read, and why, added to `broken`.
    fn read(tree: gix::Tree<'repo>, files: &[ChangedFile], broken: &mut BTreeMap<RepoPath, String>) -> Result<Self> {
        let mut obligations = BTreeMap::new();
        let mut applying = BTreeSet::new();
        for (file, path) in files.iter().flat_map(|file| held_at(file).map(move |path| (file.path(), path))) {
            let mut directory = directory(path);
            loop {
                if !obligations.contains_key(&directory) {
                    let kept = obligations_file(directory.as_ref());
                    let read = match text(&tree, &kept)?.map(|text| text?.parse::<Obligations>()) {
                        Some(Err(error)) => {
                            broken.insert(kept, format!("{error:?}"));
                            None
                        }
                        Some(Ok(read)) => Some(read),
                        None => None,
                    };
                    obligations.insert(directory.clone(), read);
                }
                let read = obligations[&directory].as_ref();
                for (index, rule) in read.iter().flat_map(|read| &read.rules).enumerate() {
                    if rule.applies_to(directory.as_ref(), path)? {
                        applying.insert((file.clone(), directory.clone(), index));
                    }
                }
                match &directory {
                    Some(inner) if read.is_none_or(|read| read.inherit) => directory = self::directory(inner),
                    _ => break,
                }
            }
        }
        // Roles matter only to a rule, or to a change of who is in them.
        let needed = !applying.is_empty() || files.iter().flat_map(held_at).any(governs);
        let roles = if needed { roles(&tree, broken)? } else { None };
        Ok(Self { tree, roles, obligations, applying })
    }

    /// Each rule with the changed file it applies to and the directory whose obligations file has it.
    fn applying(&self) -> impl Iterator<Item = (&RepoPath, Option<&RepoPath>, &Rule)> {
        self.applying.iter().map(|(file, directory, index)| {
            let read = self.obligations[directory].as_ref().expect("a file with rules was read");
            (file, directory.as_ref(), &read.rules[*index])
        })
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
