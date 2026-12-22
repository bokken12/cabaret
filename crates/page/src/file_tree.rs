//! Compact file trees with the same branch markers as the home graph.

use cabaret_types::{ChangedFile, LineCounts};

use crate::text::{Fold, Line, Segment, Tag, Target, Text};

/// Files and folders are listed in the order given. A diff can delete a file and add a directory
/// at the same path, so a node may hold both. Each file has its line counts when they were counted.
#[derive(Default)]
pub struct FileTree<'a> {
    files: Vec<&'a (ChangedFile, Option<LineCounts>)>,
    children: Vec<(&'a str, Self)>,
}

/// A row of a [`FileTree`].
pub enum FileEntry<'a> {
    File {
        name: String,
        file: &'a ChangedFile,
        counts: Option<LineCounts>,
    },
    Folder {
        name: String,
        /// Every file under it, however deep.
        files: Vec<&'a ChangedFile>,
        /// The lines of those counted, together.
        counts: Option<LineCounts>,
        entries: Vec<FileEntry<'a>>,
    },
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

    /// Its files and folders in order. Only branching directories are folders of their own, so a
    /// lone path within one is part of the name it leads to.
    pub fn entries(&self) -> Vec<FileEntry<'a>> {
        let mut entries = Vec::new();
        for (name, child) in &self.children {
            let mut name = (*name).to_owned();
            let mut child = child;
            while child.files.is_empty() && child.children.len() == 1 {
                let (next, node) = child.children.first().expect("one child");
                name.push('/');
                name.push_str(next);
                child = node;
            }
            entries.extend(child.files.iter().map(|(file, counts)| FileEntry::File {
                name: name.clone(),
                file,
                counts: *counts,
            }));
            if !child.children.is_empty() {
                // Binary files have no lines to add to a folder's total.
                let text = child.listed().into_iter().filter_map(|(_, counts)| match counts {
                    Some(LineCounts::Text { added, removed }) => Some((*added, *removed)),
                    Some(LineCounts::Binary) | None => None,
                });
                let counts = text.reduce(|(a1, r1), (a2, r2)| (a1 + a2, r1 + r2));
                entries.push(FileEntry::Folder {
                    name: format!("{name}/"),
                    files: child.listed_files(),
                    counts: counts.map(|(added, removed)| LineCounts::Text { added, removed }),
                    entries: child.entries(),
                });
            }
        }
        entries
    }

    /// Render changed-file labels and folder folds without Cabaret change navigation.
    pub fn render(&self) -> Text { self.render_with_targets(|_| None) }

    /// Every file in the tree, in the order it renders them.
    pub fn listed_files(&self) -> Vec<&'a ChangedFile> { self.listed().into_iter().map(|(file, _)| file).collect() }

    fn listed(&self) -> Vec<&'a (ChangedFile, Option<LineCounts>)> {
        self.children.iter().flat_map(|(_, child)| [child.files.clone(), child.listed()].concat()).collect()
    }

    /// `target` leads a file's row to that file, and a folder's row to every file under it.
    pub(crate) fn render_with_targets(&self, target: impl Fn(&[&ChangedFile]) -> Option<Target>) -> Text {
        let mut page = Text::default();
        draw(&self.entries(), &mut page, None, &target);
        page.folds.sort_by_key(|fold| fold.start);
        page
    }
}

/// Match the home graph: files are nodes, folders are context, and roots start at the margin.
fn draw(
    entries: &[FileEntry<'_>],
    page: &mut Text,
    prefix: Option<&str>,
    target: &impl Fn(&[&ChangedFile]) -> Option<Target>,
) {
    for (index, entry) in entries.iter().enumerate() {
        let last = index + 1 == entries.len();
        let art = |marker: char| match prefix {
            None => format!("{marker} "),
            Some(prefix) => format!("{prefix}{}{marker} ", if last { "╰─" } else { "├─" }),
        };
        match entry {
            FileEntry::File { name, file, counts } => {
                let mut line = file_row(file, *counts, name);
                line.target = target(&[file]);
                line.segments.insert(0, Segment::plain(art('○')));
                page.lines.push(line);
            }
            FileEntry::Folder { name, files, counts, entries } => {
                let start = u32::try_from(page.lines.len()).expect("pages are short");
                let mut row = Line::plain(art('◌')).push(Segment::tagged(name, Tag::Label));
                row.segments.extend(counts.iter().flat_map(|counts| line_counts(*counts)));
                page.lines.push(Line { target: target(files), ..row });
                let continuation = match prefix {
                    None => String::new(),
                    Some(prefix) => format!("{prefix}{}", if last { "  " } else { "│ " }),
                };
                draw(entries, page, Some(&continuation), target);
                let end = u32::try_from(page.lines.len() - 1).expect("pages are short");
                page.folds.push(Fold { start, end });
            }
        }
    }
}

/// What happened to a file besides changing in place: how it got there, and from where, named
/// alone when it stayed in its folder.
pub fn origin(file: &ChangedFile) -> Option<String> {
    let (verb, from) = match file {
        ChangedFile::Added { .. } | ChangedFile::Deleted { .. } | ChangedFile::Modified { .. } => return None,
        ChangedFile::Renamed { from, .. } => ("moved", from),
        ChangedFile::Copied { from, .. } => ("copied", from),
    };
    let (from_dir, from_name) = from.as_ref().rsplit_once('/').unwrap_or(("", from.as_ref()));
    let (to_dir, _) = file.path().as_ref().rsplit_once('/').unwrap_or(("", file.path().as_ref()));
    Some(format!("{verb} from {}", if from_dir == to_dir { from_name } else { from.as_ref() }))
}

/// A file's name tagged by what happened to it, then its line counts and where it came from.
pub(crate) fn file_row(file: &ChangedFile, counts: Option<LineCounts>, name: &str) -> Line {
    let tag = match file {
        ChangedFile::Added { .. } => Tag::Added,
        ChangedFile::Deleted { .. } => Tag::Deleted,
        ChangedFile::Modified { .. } => Tag::Modified,
        ChangedFile::Renamed { .. } => Tag::Renamed,
        ChangedFile::Copied { .. } => Tag::Copied,
    };
    let mut row = Line::default().push(Segment::tagged(name, tag));
    row.segments.extend(counts.into_iter().flat_map(line_counts));
    if let Some(origin) = origin(file) {
        row = row.push(Segment::tagged(format!(" ← {origin}"), Tag::Muted));
    }
    row
}

/// Without zero sides, so a row's counts are wholly one color when it only adds or only removes lines.
fn line_counts(counts: LineCounts) -> Vec<Segment> {
    let LineCounts::Text { added, removed } = counts else { return vec![Segment::tagged(" binary", Tag::Muted)] };
    let added = (added > 0).then(|| Segment::tagged(format!(" +{added}"), Tag::Added));
    let removed = (removed > 0).then(|| Segment::tagged(format!(" -{removed}"), Tag::Deleted));
    added.into_iter().chain(removed).collect()
}
