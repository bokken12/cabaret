//! Whom the obligations files of a change's tip, and its `CODEOWNERS`, ask to review it.

use std::collections::{BTreeMap, BTreeSet};

use cabaret_types::{
    CodeOwners, Demand, Error, Identity, Obligations, Part, RepoPath, Result, Role, RoleName, Roles, Rule,
};

use super::{Change, tree::text};

/// Where a directory keeps the obligations on it and all below it.
const OBLIGATIONS_FILE: &str = ".cabaret/obligations.toml";
/// Holds a file per role, named for it, at the root alone.
const ROLES_DIRECTORY: &str = ".cabaret/roles";
/// Where GitHub looks for a `CODEOWNERS`, reading only the first there is.
const CODE_OWNERS_FILES: [&str; 3] = [".github/CODEOWNERS", "CODEOWNERS", "docs/CODEOWNERS"];

/// The files each person is still asked to review by obligations files, apart by whether a land
/// waits for them.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Asked {
    pub block: BTreeMap<Identity, BTreeSet<RepoPath>>,
    pub follow: BTreeMap<Identity, BTreeSet<RepoPath>>,
    /// The obligations, role and `CODEOWNERS` files that cannot be read, or ask what the roles cannot give,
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

    /// Whose review the obligations files at this change's tip still ask for, of the files it
    /// changes against its base. A file is governed by the obligations file of its directory and
    /// of each directory above, up to one that does not inherit. Whoever the change alters the
    /// obligations of is asked besides to review the files that do so; see [`Self::altered`].
    /// `CODEOWNERS` adds to all this, whatever inherits: a land waits for one of a file's owners.
    /// Whoever has nothing left to read of a file, by their marks, has reviewed it.
    // TODO-someday(joel): cache by tip, bases and marks; home asks this of every change up for
    // review by all.
    pub fn asked(&self) -> Result<Asked> {
        let tip = self.txn().repo.find_commit(self.tip.0)?.tree()?;
        let mut asked = Asked::default();
        let mut obligations: BTreeMap<Option<RepoPath>, Option<Obligations>> = BTreeMap::new();
        let mut governed = Vec::new();
        let mut governing = Vec::new();
        for file in self.changed_files(&[])? {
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
        let code_owners = code_owners(&tip, &mut asked.broken)?;
        let mut applying = Vec::new();
        for (path, directory) in &governed {
            for rule in obligations[directory].iter().flat_map(|obligations| &obligations.rules) {
                if rule.applies_to(directory.as_ref(), path)? {
                    let file = obligations_file(directory.as_ref());
                    applying.push((path, file, rule.block.as_ref(), rule.follow.as_ref()));
                }
            }
        }
        let changed: BTreeSet<&RepoPath> = governed.iter().map(|(path, _)| path).collect();
        if let Some((file, owners)) = &code_owners {
            applying
                .extend(changed.iter().filter_map(|path| Some((*path, file.clone(), Some(owners.of(path)?), None))));
        }

        if !(applying.is_empty() && governing.is_empty())
            && let Some(roles) = roles(&tip, &mut asked.broken)?
        {
            let mut left = BTreeMap::new();
            for reviewer in self.reviewers() {
                left.insert(reviewer, self.unread(reviewer)?);
            }
            let altered = self.altered(&tip, &roles, &governing)?;
            for (altered, level) in [(altered.block, &mut asked.block), (altered.follow, &mut asked.follow)] {
                for (person, mut files) in altered {
                    files.retain(|file| left.get(&person).is_none_or(|left| left.contains(file)));
                    if !files.is_empty() {
                        level.entry(person).or_default().extend(files);
                    }
                }
            }
            for (path, file, block, follow) in applying {
                let reviewed: BTreeSet<Identity> = left
                    .iter()
                    .filter(|(_, left)| !left.contains(path))
                    .map(|(reviewer, _)| (*reviewer).clone())
                    .collect();
                for (demand, level) in [(block, &mut asked.block), (follow, &mut asked.follow)] {
                    let Some(demand) = demand else { continue };
                    match demand.asked(&roles, &reviewed) {
                        Ok(people) => {
                            for person in people.into_iter().flatten() {
                                level.entry(person).or_default().insert(path.clone());
                            }
                        }
                        Err(error) => {
                            asked.broken.insert(file.clone(), format!("{error:?}"));
                        }
                    }
                }
            }
        }
        Ok(asked)
    }

    /// Whom the change alters the obligations of, each with the files among `governing`, the
    /// obligations, role and `CODEOWNERS` files it changes, that do so; all of them, reviewed or not.
    ///
    /// - A role file alters whoever is in different roles at the tip, as `roles` has them, than at the base. A land
    ///   waits for them when any obligations file of the tip or the base asks a role they gained or lost to block; they
    ///   follow when one only asks it to follow; and a role nothing asks for alters nobody.
    /// - An obligations file alters whoever its rules name differently at the tip than at the base, a rule naming those
    ///   its demands could ask under the roles of that side. A land waits for them when a rule that differs asks them
    ///   to block, and they follow otherwise.
    /// - An obligations file that starts or stops inheriting alters besides whoever the files it inherits at the tip
    ///   name, likewise.
    /// - A `CODEOWNERS` alters the owners, before and after, of every file whose owners it changes, and a land waits
    ///   for them. Its rules override one another, so what one alters shows only in the files.
    ///
    /// A file that cannot be read, on either side, names nobody.
    fn altered(&self, tip: &gix::Tree<'_>, roles: &Roles, governing: &[RepoPath]) -> Result<Asked> {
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
        let (code_owners_files, governing): (Vec<_>, Vec<_>) =
            governing.iter().partition(|file| CODE_OWNERS_FILES.contains(&file.as_ref()));
        let (role_files, obligations_files): (Vec<_>, Vec<_>) =
            governing.into_iter().partition(|file| file.as_ref().starts_with(ROLES_DIRECTORY));

        let (before, after) = (base_roles.held(), roles.held());
        let mut used = RolesUsed::default();
        if !role_files.is_empty() {
            for tree in [&base, tip] {
                used.read(tree)?;
                let owners = code_owners(tree, &mut BTreeMap::new())?;
                used.block.extend(owners.iter().flat_map(|(_, owners)| owners.demands()).flat_map(roles_of));
            }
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
        if !code_owners_files.is_empty() {
            let [before, after] = [&base, tip].map(|tree| code_owners(tree, &mut BTreeMap::new()));
            let (before, after) = (before?, after?);
            let mut entries = gix::traverse::tree::Recorder::default();
            tip.traverse().depthfirst(&mut entries)?;
            let mut people = BTreeSet::new();
            for entry in entries.records.iter().filter(|entry| !entry.mode.is_tree()) {
                let path = RepoPath::from_bytes(entry.filepath.as_ref())?;
                let [before, after] =
                    [&before, &after].map(|owners| owners.as_ref().and_then(|(_, owners)| owners.of(&path)));
                if before != after {
                    people.extend(before.into_iter().flat_map(|demand| askable(demand, &base_roles)));
                    people.extend(after.into_iter().flat_map(|demand| askable(demand, roles)));
                }
            }
            for person in people {
                altered.block.entry(person).or_default().extend(code_owners_files.iter().copied().cloned());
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

/// Whether `path` is an obligations file, a role file or a `CODEOWNERS`.
fn governs(path: &RepoPath) -> bool {
    let path: &str = path.as_ref();
    path == OBLIGATIONS_FILE
        || path.ends_with(&format!("/{OBLIGATIONS_FILE}"))
        || path.starts_with(&format!("{ROLES_DIRECTORY}/"))
        || CODE_OWNERS_FILES.contains(&path)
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
        demand.iter().flat_map(|demand| askable(demand, roles)).collect()
    };
    let mut named = Vec::new();
    for rule in obligations.into_iter().flat_map(|obligations| &obligations.rules) {
        let (block, follow) = (people(&rule.block), people(&rule.follow));
        named.extend(follow.difference(&block).map(|person| (person.clone(), false, rule)));
        named.extend(block.into_iter().map(|person| (person, true, rule)));
    }
    named
}

/// Those `demand` could ask, nobody when the roles cannot meet it.
fn askable(demand: &Demand, roles: &Roles) -> impl Iterator<Item = Identity> {
    demand.asked(roles, &BTreeSet::new()).ok().flatten().into_iter().flatten()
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

/// The `CODEOWNERS` of `tree` that GitHub reads, and where it is; `None` when there is none or it
/// cannot be read, with why added to `broken`.
fn code_owners(
    tree: &gix::Tree<'_>,
    broken: &mut BTreeMap<RepoPath, String>,
) -> Result<Option<(RepoPath, CodeOwners)>> {
    for file in CODE_OWNERS_FILES {
        let file: RepoPath = file.parse()?;
        let Some(text) = text(tree, &file)? else { continue };
        return Ok(match text.and_then(|text| Ok(text.parse::<CodeOwners>()?)) {
            Ok(owners) => Some((file, owners)),
            Err(error) => {
                broken.insert(file, format!("{error:?}"));
                None
            }
        });
    }
    Ok(None)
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
