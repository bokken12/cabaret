//! Compact file trees with the same branch markers as the home graph.

use cabaret_types::{ChangedFile, LineCounts};

use crate::page::{Fold, Line, Page, Segment, Tag, Target};

/// Files and folders are listed in the order given. A diff can delete a file and add a directory
/// at the same path, so a node may hold both. Each file has its line counts when they were counted.
#[derive(Default)]
pub struct FileTree<'a> {
    files: Vec<&'a (ChangedFile, Option<LineCounts>)>,
    children: Vec<(&'a str, Self)>,
}

impl<'a> FileTree<'a> {
    pub fn new(files: &'a [(ChangedFile, Option<LineCounts>)]) -> Self {
        let mut tree = Self::default();
        for listed @ (file, _) in files {
            let mut node = &mut tree;
            for component in file.path().as_ref().split('/') {
                // From the end, where a folder's files given together find it at once.
                let at = node.children.iter().rposition(|(name, _)| *name == component).unwrap_or_else(|| {
                    node.children.push((component, Self::default()));
                    node.children.len() - 1
                });
                node = &mut node.children[at].1;
            }
            node.files.push(listed);
        }
        tree
    }

    /// Render changed-file labels and folder folds without Cabaret change navigation.
    pub fn render(&self) -> Page { self.render_with_targets(|_| None) }

    /// Every file in the tree, in the order it renders them.
    pub fn listed_files(&self) -> Vec<&'a ChangedFile> { self.listed().into_iter().map(|(file, _)| file).collect() }

    fn listed(&self) -> Vec<&'a (ChangedFile, Option<LineCounts>)> {
        self.children.iter().flat_map(|(_, child)| [child.files.clone(), child.listed()].concat()).collect()
    }

    /// `target` leads a file's row to that file, and a folder's row to every file under it.
    pub(crate) fn render_with_targets(&self, target: impl Fn(&[&ChangedFile]) -> Option<Target>) -> Page {
        let mut page = Page::default();
        self.render_into(&mut page, None, &target);
        page.folds.sort_by_key(|fold| fold.start);
        page
    }

    /// Match the home graph: files are nodes, folders are context, and roots start at the margin.
    fn render_into(&self, page: &mut Page, prefix: Option<&str>, target: &impl Fn(&[&ChangedFile]) -> Option<Target>) {
        for (index, (name, child)) in self.children.iter().enumerate() {
            let mut name = (*name).to_owned();
            let mut child = child;
            // Only branching directories need a separate row, including along the path to a lone file.
            while child.files.is_empty() && child.children.len() == 1 {
                let (next, node) = child.children.first().expect("one child");
                name.push('/');
                name.push_str(next);
                child = node;
            }
            let last = index + 1 == self.children.len();
            let art = |last: bool, marker: char| match prefix {
                None => format!("{marker} "),
                Some(prefix) => format!("{prefix}{}{marker} ", if last { "╰─" } else { "├─" }),
            };
            for (index, (file, counts)) in child.files.iter().copied().enumerate() {
                let last_file = last && child.children.is_empty() && index + 1 == child.files.len();
                let mut line = file_row(file, *counts, &name);
                line.target = target(&[file]);
                line.segments.insert(0, Segment::plain(art(last_file, '○')));
                page.lines.push(line);
            }
            if !child.children.is_empty() {
                let start = u32::try_from(page.lines.len()).expect("pages are short");
                let mut row = Line::plain(art(last, '◌')).push(Segment::tagged(format!("{name}/"), Tag::Label));
                // Binary files have no lines to add to a folder's total.
                let text = child.listed().into_iter().filter_map(|(_, counts)| match counts {
                    Some(LineCounts::Text { added, removed }) => Some((*added, *removed)),
                    Some(LineCounts::Binary) | None => None,
                });
                if let Some((added, removed)) = text.reduce(|(a1, r1), (a2, r2)| (a1 + a2, r1 + r2)) {
                    row.segments.extend(line_counts(added, removed));
                }
                page.lines.push(Line { target: target(&child.listed_files()), ..row });
                let continuation = match prefix {
                    None => String::new(),
                    Some(prefix) => format!("{prefix}{}", if last { "  " } else { "│ " }),
                };
                child.render_into(page, Some(&continuation), target);
                let end = u32::try_from(page.lines.len() - 1).expect("pages are short");
                page.folds.push(Fold { start, end });
            }
        }
    }
}

/// A file's name tagged by what happened to it, then its line counts and where it came from.
pub(crate) fn file_row(file: &ChangedFile, counts: Option<LineCounts>, name: &str) -> Line {
    let (tag, source) = match file {
        ChangedFile::Added { .. } => (Tag::Added, None),
        ChangedFile::Deleted { .. } => (Tag::Deleted, None),
        ChangedFile::Modified { .. } => (Tag::Modified, None),
        ChangedFile::Renamed { from, .. } => (Tag::Renamed, Some(("moved", from))),
        ChangedFile::Copied { from, .. } => (Tag::Copied, Some(("copied", from))),
    };
    let mut row = Line::default().push(Segment::tagged(name, tag));
    match counts {
        Some(LineCounts::Text { added, removed }) => row.segments.extend(line_counts(added, removed)),
        Some(LineCounts::Binary) => row = row.push(Segment::tagged(" binary", Tag::Muted)),
        None => {}
    }
    if let Some((verb, from)) = source {
        let (from_dir, from_name) = from.as_ref().rsplit_once('/').unwrap_or(("", from.as_ref()));
        let (to_dir, _) = file.path().as_ref().rsplit_once('/').unwrap_or(("", file.path().as_ref()));
        let source = if from_dir == to_dir { from_name } else { from.as_ref() };
        row = row.push(Segment::tagged(format!(" ← {verb} from {source}"), Tag::Muted));
    }
    row
}

/// Without zero sides, so a row's counts are wholly one color when it only adds or only removes lines.
fn line_counts(added: u32, removed: u32) -> impl Iterator<Item = Segment> {
    let added = (added > 0).then(|| Segment::tagged(format!(" +{added}"), Tag::Added));
    let removed = (removed > 0).then(|| Segment::tagged(format!(" -{removed}"), Tag::Deleted));
    added.into_iter().chain(removed)
}
