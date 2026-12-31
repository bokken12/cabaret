//! The order a diff's files read best in: each after the files it mentions, so that what is
//! defined is seen before what uses it.
//!
//! Nothing here knows any language. A file or folder is named by its path component up to the
//! first `.`, and a file mentions it by having that name as a word on a line its diff adds,
//! however cased or separated: `changed_file.rs` is mentioned by `ChangedFile`.

use std::collections::{BTreeMap, BTreeSet};

use crate::repo_path::RepoPath;

/// What every project calls some file, so that mentioning one says nothing.
const UNNAMED: [&str; 5] = ["mod", "index", "lib", "main", "init"];

/// Shorter names are too often ordinary words.
const SHORTEST_NAME: usize = 3;

/// Beyond this many bytes, what a diff adds is data, slow to look through and mentioning nothing.
const LONGEST_READ: usize = 1 << 20;

/// What files declaring an interface end in. Its implementation may never mention it, as
/// `store.ml` does not `store.mli`.
const INTERFACES: [&str; 5] = [".h", ".hpp", ".mli", ".pyi", ".d.ts"];

/// `files`, each with the text its diff adds, in reading order: grouped by folder as a file tree
/// lists them, with a folder's entries ordered so that each follows those it mentions. Entries
/// that mention each other, or neither, go by name, an interface before what shares its name, and
/// with tests last.
pub fn reading_order<T>(files: Vec<(T, String)>, path: impl Fn(&T) -> &RepoPath) -> Vec<T> {
    let paths: Vec<Vec<&str>> = files.iter().map(|(file, _)| path(file).as_ref().split('/').collect()).collect();
    let mut root = Dir::default();
    for (index, components) in paths.iter().enumerate() {
        root.at(components).files.push(index);
    }
    let named = named(&paths);
    let read = files.iter().zip(&paths).filter(|((_, added), _)| added.len() <= LONGEST_READ);
    for ((_, added), mentioner) in read {
        for mentioned in words(added).iter().filter_map(|word| named.get(word)).flatten() {
            if mentioner.starts_with(mentioned) {
                continue;
            }
            // They part ways in the folder both are under, and it is there that one goes first.
            let shared = mentioned.iter().zip(mentioner).take_while(|(a, b)| a == b).count();
            root.at(&mentioner[..shared]).before.insert((mentioned[shared], mentioner[shared]));
        }
    }
    let mut order = Vec::with_capacity(files.len());
    root.list(&mut order);
    let mut files: Vec<Option<T>> = files.into_iter().map(|(file, _)| Some(file)).collect();
    order.into_iter().map(|index| files[index].take().expect("each file is listed once")).collect()
}

/// The files and folders each name stands for. A name that entries of different folders share
/// could mean any of them, so it stands for none. Tests are named after what they test and nothing
/// is built on them, so they are left out.
fn named<'a>(paths: &'a [Vec<&'a str>]) -> BTreeMap<String, BTreeSet<&'a [&'a str]>> {
    let mut named: BTreeMap<String, BTreeSet<&[&str]>> = BTreeMap::new();
    for entry in paths.iter().flat_map(|path| (1..=path.len()).map(|depth| &path[..depth])) {
        let (component, _) = entry.split_last().expect("an entry is at least one deep");
        let name = normal(stem(component));
        let tests = entry.iter().any(|component| is_test(component));
        if name.chars().count() >= SHORTEST_NAME && !UNNAMED.contains(&name.as_str()) && !tests {
            named.entry(name).or_default().insert(entry);
        }
    }
    named.retain(|_, entries| {
        let folder = |entry: &[&'a str]| entry[..entry.len() - 1].to_vec();
        let first = folder(entries.first().expect("a name is kept by an entry"));
        entries.iter().all(|entry| folder(entry) == first)
    });
    named
}

/// The words of `text` as names would be spelled. A hyphenated word may be one kebab-case name
/// or several names subtracted, so it counts as both.
fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-'))
        .flat_map(|word| std::iter::once(word).chain(word.split('-')))
        .map(normal)
        .collect()
}

/// Without case or separators, which conventions for naming files and what they hold differ on.
fn normal(word: &str) -> String {
    word.chars().filter(|c| !matches!(c, '_' | '-')).flat_map(char::to_lowercase).collect()
}

/// A path component up to its first `.`.
fn stem(component: &str) -> &str { component.split('.').next().expect("splitting yields a first part") }

/// Whether a path component is named as tests are, as `tests`, `store_test.go` or `store.spec.ts`.
fn is_test(component: &str) -> bool {
    component.split(|c: char| !c.is_alphanumeric()).any(|word| {
        let word = word.to_lowercase();
        ["test", "tests", "spec", "specs"].contains(&word.as_str())
    })
}

/// A folder of the tree the files make. A path can be both a file and a folder, when a diff
/// deletes one and adds the other.
#[derive(Default)]
struct Dir<'a> {
    files: Vec<usize>,
    children: BTreeMap<&'a str, Self>,
    /// Pairs of children, the first of which the second mentions.
    before: BTreeSet<(&'a str, &'a str)>,
}

impl<'a> Dir<'a> {
    fn at(&mut self, components: &[&'a str]) -> &mut Self {
        components.iter().fold(self, |dir, component| dir.children.entry(component).or_default())
    }

    /// A file's own entry, then those under it as a folder.
    fn list(&self, order: &mut Vec<usize>) {
        for name in self.children_in_order() {
            let child = &self.children[name];
            order.extend(&child.files);
            child.list(order);
        }
    }

    /// By name, but for each child pulling up those it mentions to just before it.
    fn children_in_order(&self) -> Vec<&'a str> {
        let mut by_name: Vec<&str> = self.children.keys().copied().collect();
        by_name.sort_by_key(|name| (is_test(name), stem(name), !INTERFACES.iter().any(|end| name.ends_with(end))));
        // Few, however many children there are, since mentions are only read of a change of few files.
        let linked: Vec<&str> =
            by_name.iter().copied().filter(|name| self.before.iter().any(|(a, b)| a == name || b == name)).collect();
        // Everything each child follows, however indirectly.
        let mut follows = self.before.clone();
        for &via in &linked {
            for &first in &linked {
                for &last in &linked {
                    if follows.contains(&(first, via)) && follows.contains(&(via, last)) {
                        follows.insert((first, last));
                    }
                }
            }
        }
        // Children that follow each other are left by name, which keeps this a partial order.
        let must_follow = |last, first| follows.contains(&(first, last)) && !follows.contains(&(last, first));
        let before = |child| linked.iter().copied().filter(move |&other| must_follow(child, other));
        // A child follows all that those before it follow and more, so this puts each after those before it.
        let mut pulled = linked.clone();
        pulled.sort_by_cached_key(|&child| before(child).count());
        let mut listed = BTreeSet::new();
        let mut ordered = Vec::with_capacity(by_name.len());
        for &child in &by_name {
            let before = pulled.iter().copied().filter(|&other| must_follow(child, other));
            ordered.extend(before.chain([child]).filter(|&entry| listed.insert(entry)));
        }
        ordered
    }
}
