//! Whom obligations files ask to review a change.

use std::collections::{BTreeMap, BTreeSet};

use cabaret_types::{
    ChangedFile, Error, Identity, Obligations, Part, RepoPath, Result, RevisionId, Role, RoleName, Roles, Rule,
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
    /// directory above, up to one that does not inherit. A rule the change alters asks besides for
    /// review of the file that alters it, see [`altered`], and whoever it starts or stops naming
    /// follows that file if nothing asks more of them. Whoever has nothing left to read of a file,
    /// by their marks, has reviewed it.
    // TODO-someday(joel): cache by tip, bases and marks; home asks this of every change up for
    // review by all.
    pub fn asked(&self) -> Result<Asked> {
        let tree = |revision: RevisionId| Ok::<_, Error>(self.txn().repo.find_commit(revision.0)?.tree()?);
        let files = self.changed_files(&[])?;
        let mut asked = Asked::default();
        let tip = Rules::read(true, tree(self.tip)?, &files, &mut asked.broken)?;
        let base = Rules::read(false, tree(self.base()?)?, &files, &mut BTreeMap::new())?;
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
        let altered = altered(&base, &tip, &governing)?;
        let applying = [&base, &tip].into_iter().flat_map(|side| {
            side.applying().map(move |(file, directory, rule)| (side, obligations_file(directory), file, rule))
        });
        let altering =
            altered.iter().map(|Altered { side, source, rule, file, .. }| (*side, source.clone(), *file, rule));
        for (side, source, file, rule) in applying.chain(altering) {
            let Some(roles) = &side.roles else { continue };
            let reviewed: BTreeSet<Identity> =
                left.iter().filter(|(_, left)| !left.contains(file)).map(|(reviewer, _)| (*reviewer).clone()).collect();
            for (demand, level) in [(&rule.block, &mut asked.block), (&rule.follow, &mut asked.follow)] {
                let Some(demand) = demand else { continue };
                match demand.asked(roles, &reviewed) {
                    Ok(people) => {
                        for person in people.into_iter().flatten() {
                            level.entry(person).or_default().insert(file.clone());
                        }
                    }
                    Err(error) if side.at_tip => {
                        asked.broken.insert(source.clone(), format!("{error:?}"));
                    }
                    Err(_) => {}
                }
            }
        }
        for Altered { file, affected, .. } in altered {
            for person in affected {
                let read = left.get(&person).is_some_and(|left| !left.contains(file));
                let blocks = asked.block.get(&person).is_some_and(|files| files.contains(file));
                if !read && !blocks {
                    asked.follow.entry(person).or_default().insert(file.clone());
                }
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

/// A rule, of one demand, that one side of a change has and the other does not, or has asking
/// different people.
struct Altered<'a> {
    side: &'a Rules<'a>,
    /// The obligations file that has the rule.
    source: RepoPath,
    rule: Rule,
    /// The changed file that alters it, whose review what the rule asks for is asked of.
    file: &'a RepoPath,
    /// Whom the rule starts or stops naming, who are to see that it does.
    affected: BTreeSet<Identity>,
}

/// The rules altered by each of `governing`, the obligations and role files a change changes:
///
/// - An obligations file alters the rules it has on one side alone.
/// - One that starts or stops inheriting alters besides the rules of the files it inherits, on the side it does.
/// - A role file alters the rules, wherever they are, that ask for a role with other members on the other side.
///
/// A file that cannot be read has no rules.
fn altered<'a>(base: &'a Rules<'a>, tip: &'a Rules<'a>, governing: &[Governing<'a>]) -> Result<Vec<Altered<'a>>> {
    let mut altered = Vec::new();
    let (role_files, obligations_files): (Vec<_>, Vec<_>) =
        governing.iter().partition(|governing| governing.path.as_ref().starts_with(ROLES_DIRECTORY));
    let inherits = |read: &Option<Obligations>| read.as_ref().is_none_or(|read| read.inherit);
    for &Governing { path, file } in obligations_files {
        for (side, other) in [(base, tip), (tip, base)] {
            let (here, there) = (side.obligations_at(path)?, other.obligations_at(path)?);
            let mut add = |source: &RepoPath, rule: &Rule| {
                let (rule, affected) = (rule.clone(), side.named(rule));
                altered.push(Altered { side, source: source.clone(), rule, file, affected });
            };
            for rule in here.iter().flat_map(|here| &here.rules) {
                let kept = |other_rule: &Rule| other_rule == rule && other.members(rule) == side.members(rule);
                if !there.iter().flat_map(|there| &there.rules).any(kept) {
                    add(path, rule);
                }
            }
            if inherits(&here) && !inherits(&there) {
                let mut directory = directory(path).and_then(|kept| self::directory(&kept));
                while let Some(inner) = directory {
                    directory = self::directory(&inner);
                    let source = obligations_file(directory.as_ref());
                    let above = side.obligations_at(&source)?;
                    above.iter().flat_map(|above| &above.rules).for_each(|rule| add(&source, rule));
                    if !inherits(&above) {
                        break;
                    }
                }
            }
        }
    }
    if role_files.is_empty() {
        return Ok(altered);
    }
    for (side, other) in [(base, tip), (tip, base)] {
        let mut all = Vec::new();
        every_rule(&side.tree, None, &mut all)?;
        for (source, rule) in all {
            let (here, there) = (side.members(&rule), other.members(&rule));
            if here == there {
                continue;
            }
            let people = |roles: BTreeMap<RoleName, Option<BTreeSet<Identity>>>| -> BTreeSet<Identity> {
                roles.into_values().flatten().flatten().collect()
            };
            let affected = &people(here) ^ &people(there);
            for governing in &role_files {
                altered.push(Altered {
                    side,
                    source: source.clone(),
                    rule: rule.clone(),
                    file: governing.file,
                    affected: affected.clone(),
                });
            }
        }
    }
    Ok(altered)
}

// TODO-someday(joel): this reads every directory of the tree; keep the answer per tree.
/// Add to `rules` those of the obligations file of `directory`, held as `tree`, and of every
/// directory below it, each with the file it is in.
fn every_rule(tree: &gix::Tree<'_>, directory: Option<&RepoPath>, rules: &mut Vec<(RepoPath, Rule)>) -> Result<()> {
    let file: RepoPath = OBLIGATIONS_FILE.parse().expect("the obligations file is a path");
    if let Some(read) = readable(tree, &file)? {
        rules.extend(read.rules.into_iter().map(|rule| (obligations_file(directory), rule)));
    }
    for entry in tree.iter() {
        let entry = entry?;
        if entry.mode().is_tree() {
            let below = match directory {
                Some(directory) => format!("{directory}/{}", entry.filename()),
                None => entry.filename().to_string(),
            };
            every_rule(&entry.object()?.into_tree(), Some(&below.parse()?), rules)?;
        }
    }
    Ok(())
}

/// The obligations file of `tree` at `path`, if one is there that can be read, with a rule for each
/// demand, so that altering one of a rule's leaves the other be.
fn readable(tree: &gix::Tree<'_>, path: &RepoPath) -> Result<Option<Obligations>> {
    let read = text(tree, path)?.and_then(|text| text.ok()?.parse::<Obligations>().ok());
    Ok(read.map(|Obligations { inherit, rules }| Obligations {
        inherit,
        rules: rules.into_iter().flat_map(Rule::split).collect(),
    }))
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
    /// Whether this is the change's tip, whose faults are its own to fix, and not its base.
    at_tip: bool,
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
    fn read(
        at_tip: bool,
        tree: gix::Tree<'repo>,
        files: &[ChangedFile],
        broken: &mut BTreeMap<RepoPath, String>,
    ) -> Result<Self> {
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
        Ok(Self { at_tip, tree, roles, obligations, applying })
    }

    /// Each rule with the changed file it applies to and the directory whose obligations file has it.
    fn applying(&self) -> impl Iterator<Item = (&RepoPath, Option<&RepoPath>, &Rule)> {
        self.applying.iter().map(|(file, directory, index)| {
            let read = self.obligations[directory].as_ref().expect("a file with rules was read");
            (file, directory.as_ref(), &read.rules[*index])
        })
    }

    fn obligations_at(&self, path: &RepoPath) -> Result<Option<Obligations>> { readable(&self.tree, path) }

    /// The members of each role `rule` asks for, `None` for one this side does not have.
    fn members(&self, rule: &Rule) -> BTreeMap<RoleName, Option<BTreeSet<Identity>>> {
        let roles = parts(rule).filter_map(|part| match part {
            Part::Role { role, .. } => Some(role),
            Part::Person(_) => None,
        });
        roles
            .map(|role| (role.clone(), self.roles.as_ref().and_then(|roles| roles.members(role).ok().cloned())))
            .collect()
    }

    /// Everyone `rule` names, whether or not it asks them once others have reviewed.
    fn named(&self, rule: &Rule) -> BTreeSet<Identity> {
        let people = parts(rule).filter_map(|part| match part {
            Part::Person(person) => Some(person.clone()),
            Part::Role { .. } => None,
        });
        people.chain(self.members(rule).into_values().flatten().flatten()).collect()
    }
}

/// The parts of what `rule` asks for, whichever alternative and level each is of.
fn parts(rule: &Rule) -> impl Iterator<Item = &Part> {
    let demands = [&rule.block, &rule.follow].into_iter().flatten();
    demands.flat_map(|demand| &demand.0).flat_map(|alternative| &alternative.0)
}

/// Whether `path` is an obligations file or a role file.
fn governs(path: &RepoPath) -> bool {
    let path: &str = path.as_ref();
    path == OBLIGATIONS_FILE
        || path.ends_with(&format!("/{OBLIGATIONS_FILE}"))
        || path.starts_with(&format!("{ROLES_DIRECTORY}/"))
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
