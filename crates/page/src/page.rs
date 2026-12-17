//! Pages are what frontends display: lines of text cut into tagged segments, where a segment or
//! a whole line may name where it leads. Frontends paint tags in their own style and follow the
//! target under the cursor.

use std::{collections::BTreeSet, fmt, path::Path};

use cabaret_config::Hints;
use cabaret_types::{
    ChangeAt, ChangeId, ChangeIdRef, ChangeSnapshot, ChangedFile, Hunks, Identity, Lands, LineChange, LineCounts,
    RepoPath, RevisionId,
};
use nonempty_collections::{NEBTreeMap, NEBTreeSet};

use crate::{
    file_tree::{FileTree, file_row},
    home::HomeSection,
};

/// The first thing standing between a change and landing, in the order they must be resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NextStep {
    /// Its tip adds nothing to its base, so there is nothing to land.
    AddCode,
    /// Some parents are archived, or already an ancestor of another.
    FixParents,
    /// Files its tip holds conflict markers in; they are resolved before anything more is merged.
    ResolveConflicts {
        files: NEBTreeSet<RepoPath>,
    },
    /// Parents it lags behind that hold conflict markers of their own, which a rebase would take on.
    ResolveParentConflicts {
        parents: NEBTreeSet<ChangeId>,
    },
    /// Parents whose tips its bases lag behind.
    Rebase {
        parents: NEBTreeSet<ChangeId>,
    },
    /// Obligations or role files at its tip that cannot be read, each with why; until they can,
    /// who must review is unknown.
    FixObligations {
        broken: NEBTreeMap<RepoPath, String>,
    },
    /// It is up for review by no one, yet owners have files left to review.
    RequestReview,
    /// Owners with files left to review, since owners are to review every file of their changes.
    Review {
        reviewers: NEBTreeSet<Identity>,
    },
    /// Its owners are done, and too few for it to go up for review by all.
    AddOwners,
    /// Owners yet to endorse it, since every owner is to approve a change before it lands.
    Endorse {
        owners: NEBTreeSet<Identity>,
    },
    /// A change lands into one parent, so several must first coalesce by landing.
    LandParents {
        parents: NEBTreeSet<ChangeId>,
    },
    Land {
        into: ChangeId,
    },
    /// Its forge queued it to land, and has yet to land it or drop it.
    Queued {
        into: ChangeId,
    },
    /// Its forge dropped it from the queue to land, with the forge's word for why if it gave one.
    LandAgain {
        into: ChangeId,
        reason: Option<String>,
    },
}

/// What a piece of text is, for frontends to style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "napi", napi_derive::napi(string_enum))]
pub enum Tag {
    Archived,
    /// Something that keeps a change from landing until its owners fix it.
    Blocked,
    Heading,
    ChangeId,
    Revision,
    Label,
    Accent,
    Shortcut,
    Muted,
    Added,
    Deleted,
    Modified,
    Renamed,
    Copied,
}

/// The three diffs of a change: `Diff` from its base to its tip, `Review` from the merge of its
/// bases with what the reviewer last marked reviewed to its tip, and `Workspace` from its tip to
/// what the workspace holding it has on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "napi", napi_derive::napi(string_enum = "lowercase"))]
pub enum DiffView {
    Diff,
    Review,
    Workspace,
}

impl DiffView {
    /// What the files this view diffs are, to the reader.
    pub fn kind(self) -> &'static str {
        match self {
            Self::Diff => "changed",
            Self::Review => "unreviewed",
            Self::Workspace => "uncommitted",
        }
    }
}

/// A page a frontend opens.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "napi", napi_derive::napi(discriminant = "kind"))]
pub enum Route {
    /// One section of the home page.
    Home { section: HomeSection },
    /// `change` as it now is, or as the land that the commit `land` made left it.
    Show { change: ChangeId, land: Option<RevisionId> },
    /// The page listing the files `change`'s `view` diffs, of the change as [`Self::Show`] has it.
    Files { view: DiffView, change: ChangeId, land: Option<RevisionId> },
}

/// Where a piece of text leads.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "napi", napi_derive::napi(discriminant = "kind"))]
pub enum Target {
    /// `change` as it now is, or as the land that the commit `land` made left it.
    Change {
        change: ChangeId,
        /// Drawn only to place the changes around it, as a home graph's ancestors are, so left
        /// out when a selection spans it.
        context: bool,
        land: Option<RevisionId>,
    },
    /// One section of the home page.
    Home { section: HomeSection },
    /// The page listing the files `change`'s `view` diffs, of the change as [`Self::Change`] has it.
    Files { view: DiffView, change: ChangeId, land: Option<RevisionId> },
    /// Files of `change`, as its `view` diffs them, of the change as [`Self::Change`] has it.
    Diff { view: DiffView, change: ChangeId, land: Option<RevisionId>, files: Vec<ChangedFile> },
    /// The title of `change`, for editing.
    Title { change: ChangeId },
    /// The description of `change`, for editing.
    Description { change: ChangeId },
    /// The owners of `change`, for editing.
    Owners { change: ChangeId },
    /// Who endorses `change`, for joining or leaving them.
    Endorsers { change: ChangeId },
    /// What `change` is measured against, for bringing up to date.
    Bases { change: ChangeId },
    /// Whether `change` is open, permanent or archived, for changing.
    Status { change: ChangeId },
    /// Who `change` is up for review by, for changing.
    Reviewing { change: ChangeId },
    /// The parents of `change`, for editing. Each parent leads to itself.
    Parents { change: ChangeId },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "napi", napi_derive::napi(object, object_from_js = false))]
pub struct Segment {
    pub text: String,
    pub tag: Option<Tag>,
    pub target: Option<Target>,
}

impl Segment {
    pub fn plain(text: impl Into<String>) -> Self { Self { text: text.into(), tag: None, target: None } }

    pub fn tagged(text: impl Into<String>, tag: Tag) -> Self { Self { tag: Some(tag), ..Self::plain(text) } }

    pub fn leading_to(self, target: Target) -> Self { Self { target: Some(target), ..self } }
}

/// A targeted segment under the cursor takes precedence over the line's own target.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "napi", napi_derive::napi(object, object_from_js = false))]
pub struct Line {
    pub segments: Vec<Segment>,
    pub target: Option<Target>,
}

impl Line {
    pub fn plain(text: impl Into<String>) -> Self { Self::default().push(Segment::plain(text)) }

    pub fn push(mut self, segment: Segment) -> Self {
        self.segments.push(segment);
        self
    }

    pub fn leading_to(self, target: Target) -> Self { Self { target: Some(target), ..self } }
}

/// Lines `start + 1..=end` may fold away under line `start`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "napi", napi_derive::napi(object, object_from_js = false))]
pub struct Fold {
    pub start: u32,
    pub end: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "napi", napi_derive::napi(object, object_from_js = false))]
pub struct Page {
    pub lines: Vec<Line>,
    /// Sorted by start; folds nest or stay disjoint.
    pub folds: Vec<Fold>,
    /// The line to start the cursor on when there is no position to return to.
    pub cursor: u32,
    pub tabs: Option<Tabs>,
}

/// Lines `start..=end` draw `tabs` as text, for a frontend with tabs of its own to show in
/// their place.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "napi", napi_derive::napi(object, object_from_js = false))]
pub struct Tabs {
    pub start: u32,
    pub end: u32,
    pub tabs: Vec<Tab>,
}

impl Tabs {
    fn moved(self, by: u32) -> Self { Self { start: self.start + by, end: self.end + by, ..self } }
}

/// Something of the workspace holding a change, on the device rendering its pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckedOut<T> {
    /// Not the reader's to see: they reach the device as a server, not as their own.
    Hidden,
    Nowhere,
    In(T),
}

/// How many files each view of a change diffs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabCounts {
    pub diff: usize,
    pub review: usize,
    pub workspace: CheckedOut<usize>,
}

/// One tab of a [`Page::strip`]: `showing` for the page it heads, `muted` when it leads to
/// nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "napi", napi_derive::napi(object, object_from_js = false))]
pub struct Tab {
    pub text: String,
    pub showing: bool,
    pub muted: bool,
    pub target: Target,
}

impl Page {
    /// Headed by the change's title, then its metadata and next step, with its description last
    /// since it may run long. Parents are listed by id, as pointers out should be unique.
    /// `workspace` is the working directory of the workspace holding the change, if any. When `hints` are shown, the
    /// next step names the key frontends bind to taking it, where there is one and it is `viewer`'s to take:
    /// reviewing for its reviewers, acting on the change itself for owners, and stepping up to parents for anyone.
    pub fn show(
        id: &ChangeIdRef,
        change: &ChangeSnapshot,
        workspace: CheckedOut<&Path>,
        next_step: Option<&NextStep>,
        viewer: &Identity,
        hints: Hints,
        behind: &BTreeSet<ChangeId>,
    ) -> Self {
        let heading = Line::default().push(Segment::tagged(name(id, change.title.as_deref()), Tag::Heading));
        let mut lines = vec![heading.leading_to(Target::Title { change: id.to_owned() }), Line::default()];
        let status = match (change.archived, change.permanent) {
            (true, _) => "archived",
            (false, true) => "permanent",
            (false, false) => "open",
        };
        lines.push(list("Id:", std::iter::once(Segment::tagged(id.to_string(), Tag::ChangeId))));
        lines.push(
            list("Status:", std::iter::once(Segment::plain(status)))
                .leading_to(Target::Status { change: id.to_owned() }),
        );
        lines.push(
            list("Owners:", change.owners.iter().map(|owner| Segment::plain(owner.to_string())))
                .leading_to(Target::Owners { change: id.to_owned() }),
        );
        lines.push(
            list("Endorsed by:", change.endorsers.iter().map(|endorser| Segment::plain(endorser.to_string())))
                .leading_to(Target::Endorsers { change: id.to_owned() }),
        );
        lines.push(
            list("Reviewing:", std::iter::once(Segment::plain(change.reviewing.to_string())))
                .leading_to(Target::Reviewing { change: id.to_owned() }),
        );
        lines.push(
            list(
                "Parents:",
                change.parents.iter().map(|parent| {
                    Segment::tagged(parent.to_string(), Tag::ChangeId).leading_to(Target::Change {
                        change: parent.clone(),
                        context: false,
                        land: None,
                    })
                }),
            )
            .leading_to(Target::Parents { change: id.to_owned() }),
        );
        let revision = |revision: &RevisionId| Segment::tagged(revision.to_string(), Tag::Revision);
        lines.push(list("Tip:", std::iter::once(revision(&change.tip))));
        let mut bases = list("Bases:", change.bases.iter().map(revision));
        if !behind.is_empty() {
            let parents = behind.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
            bases = bases.push(Segment::plain("  ")).push(Segment::tagged(format!("behind {parents}"), Tag::Blocked));
        }
        lines.push(bases.leading_to(Target::Bases { change: id.to_owned() }));
        lines.extend(change.landed.iter().map(|landed| list("Landed at:", std::iter::once(revision(landed)))));
        let path = |path: &Path| Segment::plain(path.display().to_string());
        match workspace {
            CheckedOut::Hidden => {}
            CheckedOut::Nowhere => lines.push(list("Workspace:", std::iter::empty())),
            CheckedOut::In(workspace) => lines.push(list("Workspace:", std::iter::once(path(workspace)))),
        }
        lines.extend([Line::default(), Line::default()]);
        lines.push(self::next_step(next_step, change.owners.contains(viewer), viewer, hints));
        if let Some(NextStep::FixObligations { broken }) = next_step {
            for (file, why) in broken {
                lines.push(Line::default());
                lines.push(Line::default().push(Segment::tagged(format!("{file}:"), Tag::Blocked)));
                lines.extend(why.lines().map(Line::plain));
            }
        }
        lines.push(Line::default());
        let description = || Target::Description { change: id.to_owned() };
        match &change.description {
            Some(text) => lines.extend(text.lines().map(|line| Line::plain(line).leading_to(description()))),
            None => lines
                .push(Line::default().push(Segment::tagged("(no description)", Tag::Muted)).leading_to(description())),
        }
        Self { lines, ..Self::default() }
    }

    /// `change` as a land left it, which `landed` is and nothing changes: headed by its title
    /// then, with who owned and endorsed it, what landed and where, and its description last.
    /// Its id leads to the change as it now is.
    pub fn land(id: &ChangeIdRef, landed: &ChangeSnapshot) -> Self {
        let heading = Line::default()
            .push(Segment::tagged(name(id, landed.title.as_deref()), Tag::Heading))
            .push(Segment::tagged(AS_LANDED, Tag::Muted));
        let change = |change: &ChangeId| {
            Segment::tagged(change.to_string(), Tag::ChangeId).leading_to(Target::Change {
                change: change.clone(),
                context: false,
                land: None,
            })
        };
        let revision = |revision: &RevisionId| Segment::tagged(revision.to_string(), Tag::Revision);
        let person = |person: &Identity| Segment::plain(person.to_string());
        let mut lines = vec![
            heading,
            Line::default(),
            list("Id:", std::iter::once(change(&id.to_owned()))),
            list("Landed in:", landed.parents.iter().map(change)),
            list("Landed at:", landed.landed.iter().map(revision)),
            list("Owners:", landed.owners.iter().map(person)),
            list("Endorsed by:", landed.endorsers.iter().map(person)),
            list("Tip:", std::iter::once(revision(&landed.tip))),
            list("Bases:", landed.bases.iter().map(revision)),
            Line::default(),
        ];
        match &landed.description {
            Some(text) => lines.extend(text.lines().map(Line::plain)),
            None => lines.push(Line::default().push(Segment::tagged("(no description)", Tag::Muted))),
        }
        Self { lines, ..Self::default() }
    }

    /// The changes landed in a change, each leading to itself as that land left it, under a blank
    /// line that sets them off from the change's page above; empty when none have. A land is
    /// named by the title it landed under unless that is only its id.
    pub fn landed(landed: &Lands) -> Self {
        let mut lines = Vec::new();
        if !landed.latest.is_empty() {
            lines.extend([Line::default(), Line::default().push(Segment::tagged("Landed:", Tag::Label))]);
        }
        for land in &landed.latest {
            let mut line = Line::default().push(Segment::tagged(land.change.to_string(), Tag::ChangeId));
            if land.title != land.change.to_string() {
                line = line.push(Segment::plain(format!(" {}", land.title)));
            }
            let target = Target::Change { change: land.change.clone(), context: false, land: Some(land.commit) };
            lines.push(line.leading_to(target));
        }
        if landed.earlier {
            lines.push(Line::default().push(Segment::tagged("(earlier ones not shown)", Tag::Muted)));
        }
        Self { lines, ..Self::default() }
    }

    /// The files `at`'s `view` diffs, headed by the change's name; below, each file leads to
    /// its own diff and each folder to all under it. The cursor starts on the first file listed,
    /// so that diffs can be read in order from the top. Files and folders show their line counts
    /// where they were counted.
    pub fn files<'a>(
        at: impl Into<ChangeAt<'a>>,
        title: Option<&str>,
        view: DiffView,
        files: &[(ChangedFile, Option<LineCounts>)],
    ) -> Self {
        let ChangeAt { change, land } = at.into();
        let kind = view.kind();
        let target = |files: &[&ChangedFile]| Target::Diff {
            view,
            change: change.to_owned(),
            land,
            files: files.iter().map(|&file| file.clone()).collect(),
        };
        let tree = FileTree::new(files);
        let heading = Line::default()
            .push(Segment::tagged(name(change, title), Tag::Heading))
            .push(Segment::tagged(format!(" · {kind} files{}", as_landed(land)), Tag::Muted));
        let mut page = Self { lines: vec![heading, Line::default()], ..Self::default() };
        page.append(match files.is_empty() {
            true => Self::message(format!("no {kind} files")),
            false => tree.render_with_targets(|files| Some(target(files))),
        });
        if let Some(&first) = tree.listed_files().first() {
            let first = Some(target(&[first]));
            let row = page.lines.iter().position(|line| line.target == first).expect("every listed file has a row");
            page.cursor = u32::try_from(row).expect("pages are short");
        }
        page
    }

    /// The diffs of the `files` that `at`'s `view` diffs, headed by the change's name. Each
    /// file's row leads to its diff alone and folds its hunks away, and each hunk's header folds
    /// its lines. Lines read as a unified diff's, and are tagged by which side they are on.
    pub fn diff<'a>(
        at: impl Into<ChangeAt<'a>>,
        title: Option<&str>,
        view: DiffView,
        files: &[(ChangedFile, Hunks)],
    ) -> Self {
        let ChangeAt { change, land } = at.into();
        let kind = view.kind();
        let heading = Line::default()
            .push(Segment::tagged(name(change, title), Tag::Heading))
            .push(Segment::tagged(format!(" · {kind} lines{}", as_landed(land)), Tag::Muted));
        let mut page = Self { lines: vec![heading], cursor: 2, ..Self::default() };
        if files.is_empty() {
            page.lines.push(Line::default());
            page.append(Self::message(format!("no {kind} files")));
        }
        let row = |page: &Self| u32::try_from(page.lines.len()).expect("pages are short");
        for (file, hunks) in files {
            page.lines.push(Line::default());
            let start = row(&page);
            let target = Target::Diff { view, change: change.to_owned(), land, files: vec![file.clone()] };
            page.lines.push(file_row(file, Some(hunks.counts()), file.path().as_ref()).leading_to(target));
            let Hunks::Text(hunks) = hunks else { continue };
            for hunk in hunks {
                let header = row(&page);
                page.lines.push(Line::default().push(Segment::tagged(&hunk.header, Tag::Muted)));
                for (change, line) in &hunk.lines {
                    let text = String::from_utf8_lossy(line);
                    let text = format!("{}{}", change.prefix(), text.strip_suffix('\n').unwrap_or(&text));
                    page.lines.push(Line::default().push(match change {
                        LineChange::Context => Segment::plain(text),
                        LineChange::Added => Segment::tagged(text, Tag::Added),
                        LineChange::Removed => Segment::tagged(text, Tag::Deleted),
                    }));
                    if !line.ends_with(b"\n") {
                        page.append(Self::message("\\ No newline at end of file"));
                    }
                }
                page.folds.push(Fold { start: header, end: row(&page) - 1 });
            }
            if !hunks.is_empty() {
                page.folds.push(Fold { start, end: row(&page) - 1 });
            }
        }
        page.folds.sort_by_key(|fold| fold.start);
        page
    }

    /// A strip of tabs over a change's pages, its show page first, then one per view naming how
    /// many files it lists and, when `hints` are shown, the key frontends bind to it. The tab of
    /// `view`, the page showing (`None` for the show page), is underlined; a view with nothing to
    /// list is muted.
    pub fn change_tabs<'a>(
        at: impl Into<ChangeAt<'a>>,
        view: Option<DiffView>,
        counts: TabCounts,
        hints: Hints,
    ) -> Self {
        let ChangeAt { change, land } = at.into();
        let files = |tab: DiffView, key: char, name: &str, count: Option<usize>| {
            let hint = match hints {
                Hints::Shown => format!("[{key}] "),
                Hints::Hidden => String::new(),
            };
            Tab {
                text: match count {
                    Some(count) => format!("{hint}{name} {count}"),
                    None => format!("{hint}{name}"),
                },
                showing: view == Some(tab),
                muted: count.is_none_or(|count| count == 0),
                target: Target::Files { view: tab, change: change.to_owned(), land },
            }
        };
        let overview = Tab {
            text: "overview".to_owned(),
            showing: view.is_none(),
            muted: false,
            target: Target::Change { change: change.to_owned(), context: false, land },
        };
        let workspace = |count| files(DiffView::Workspace, 'w', "workspace", count);
        let workspace = match counts.workspace {
            CheckedOut::Hidden => None,
            CheckedOut::Nowhere => Some(workspace(None)),
            CheckedOut::In(count) => Some(workspace(Some(count))),
        };
        let views = [
            files(DiffView::Diff, 'd', "diff", Some(counts.diff)),
            files(DiffView::Review, 'r', "review", Some(counts.review)),
        ];
        Self::strip(std::iter::once(overview).chain(views).chain(workspace))
    }

    /// Tabs drawn as boxes sharing their borders, over a baseline left open under the one showing.
    pub fn strip(tabs: impl IntoIterator<Item = Tab>) -> Self {
        let tabs: Vec<Tab> = tabs.into_iter().collect();
        let width = |tab: &Tab| tab.text.chars().count() + 2;
        let showing = |i: Option<usize>| i.and_then(|i| tabs.get(i)).is_some_and(|tab| tab.showing);
        // The border left of tab `i`, as it meets the baseline.
        let foot = |i: usize| match (showing(i.checked_sub(1)), showing(Some(i))) {
            (true, _) => '└',
            (_, true) => '┘',
            _ => '┴',
        };
        let mut top = String::from(" ╭");
        let mut bottom = String::from("─");
        for (i, tab) in tabs.iter().enumerate() {
            top.push_str(&"─".repeat(width(tab)));
            top.push(if i + 1 == tabs.len() { '╮' } else { '┬' });
            bottom.push(foot(i));
            bottom.push_str(&(if tab.showing { " " } else { "─" }).repeat(width(tab)));
        }
        bottom.push(foot(tabs.len()));
        bottom.push('─');
        let border = |text: &str| Segment::tagged(text, Tag::Muted);
        let mut labels = Line::default().push(border(" │"));
        for Tab { text, showing, muted, target } in tabs.clone() {
            let tag = match (showing, muted) {
                (true, _) => Some(Tag::Heading),
                (false, true) => Some(Tag::Muted),
                (false, false) => None,
            };
            labels = labels
                .push(Segment { tag, ..Segment::plain(format!(" {text} ")).leading_to(target) })
                .push(border("│"));
        }
        let rule = |text: String| Line::default().push(Segment::tagged(text, Tag::Muted));
        Self {
            lines: vec![rule(top), labels, rule(bottom)],
            tabs: Some(Tabs { start: 0, end: 2, tabs }),
            ..Self::default()
        }
    }

    /// A page of one muted line, for when there is nothing to show.
    pub fn message(text: impl Into<String>) -> Self {
        Self { lines: vec![Line::default().push(Segment::tagged(text, Tag::Muted))], ..Self::default() }
    }

    /// Take `other`'s tabs, which lie `offset` lines down this page; a page has one strip of them.
    fn take_tabs(&mut self, other: Option<Tabs>, offset: u32) {
        let Some(tabs) = other else { return };
        assert!(self.tabs.is_none(), "a page has one strip of tabs");
        self.tabs = Some(tabs.moved(offset));
    }

    /// Continue with `other`'s lines, its folds and tabs moved down to them.
    pub fn append(&mut self, other: Self) {
        let offset = u32::try_from(self.lines.len()).expect("pages are short");
        self.take_tabs(other.tabs, offset);
        self.lines.extend(other.lines);
        self.folds
            .extend(other.folds.into_iter().map(|fold| Fold { start: fold.start + offset, end: fold.end + offset }));
    }

    /// Put `other`'s lines before line `at`, moving the folds, tabs and cursor from there on down
    /// past them.
    pub fn insert(&mut self, at: usize, other: Self) {
        let start = u32::try_from(at).expect("pages are short");
        let offset = u32::try_from(other.lines.len()).expect("pages are short");
        assert!(!self.folds.iter().any(|fold| fold.start < start && start <= fold.end), "line {at} is inside a fold");
        for fold in self.folds.iter_mut().filter(|fold| fold.start >= start) {
            *fold = Fold { start: fold.start + offset, end: fold.end + offset };
        }
        self.folds
            .extend(other.folds.into_iter().map(|fold| Fold { start: fold.start + start, end: fold.end + start }));
        self.folds.sort_by_key(|fold| fold.start);
        if self.cursor >= start {
            self.cursor += offset;
        }
        assert!(
            !self.tabs.as_ref().is_some_and(|tabs| tabs.start < start && start <= tabs.end),
            "line {at} is inside the tabs"
        );
        self.tabs = self.tabs.take().map(|tabs| if tabs.start >= start { tabs.moved(offset) } else { tabs });
        self.take_tabs(other.tabs, start);
        self.lines.splice(at..at, other.lines);
    }
}

/// `Next step: what to do`, preceded by the key taking it when `hints` are shown and it is
/// `viewer`'s to take.
fn next_step(step: Option<&NextStep>, owner: bool, viewer: &Identity, hints: Hints) -> Line {
    let Some(step) = step else { return list("Next step:", std::iter::empty()) };
    let mut line = Line::default().push(Segment::tagged("Next step:", Tag::Accent)).push(Segment::plain(" "));
    if let (Some(key), Hints::Shown) = (step.key(owner, viewer), hints) {
        line = line.push(Segment::tagged(format!("[{key}]"), Tag::Shortcut)).push(Segment::plain(" "));
    }
    line.segments.extend(step.segments());
    line
}

impl NextStep {
    /// The key taking the step, where it is `viewer`'s to take.
    fn key(&self, owner: bool, viewer: &Identity) -> Option<&'static str> {
        match self {
            Self::FixParents => owner.then_some("!pf"),
            Self::ResolveParentConflicts { .. } | Self::LandParents { .. } => Some("^"),
            Self::Rebase { .. } => owner.then_some("!r"),
            Self::Review { reviewers } => reviewers.contains(viewer).then_some("r"),
            Self::Endorse { owners } => owners.contains(viewer).then_some("!e"),
            Self::Land { .. } | Self::LandAgain { .. } => owner.then_some("!l"),
            Self::AddCode
            | Self::Queued { .. }
            | Self::ResolveConflicts { .. }
            | Self::FixObligations { .. }
            | Self::RequestReview
            | Self::AddOwners => None,
        }
    }

    /// Whether the step is `viewer`'s to take as an owner of the change, not one they wait on
    /// others for: fellow reviewers and endorsers, whoever is to mend or land its parents, or the
    /// forge's merge queue.
    pub fn awaits(&self, viewer: &Identity) -> bool {
        match self {
            Self::Review { reviewers } => reviewers.contains(viewer),
            Self::Endorse { owners } => owners.contains(viewer),
            Self::ResolveParentConflicts { .. } | Self::LandParents { .. } | Self::Queued { .. } => false,
            Self::AddCode
            | Self::FixParents
            | Self::ResolveConflicts { .. }
            | Self::Rebase { .. }
            | Self::FixObligations { .. }
            | Self::RequestReview
            | Self::AddOwners
            | Self::Land { .. }
            | Self::LandAgain { .. } => true,
        }
    }

    /// Whether the step is to mend what keeps the change from landing as it stands.
    pub fn blocked(&self) -> bool { matches!(self, Self::ResolveConflicts { .. } | Self::FixObligations { .. }) }

    /// What to do, each change it names leading there.
    pub fn segments(&self) -> Vec<Segment> {
        let (text, changes) = match self {
            Self::AddCode => ("add code".to_owned(), BTreeSet::new()),
            Self::FixParents => ("fix parents".to_owned(), BTreeSet::new()),
            Self::ResolveConflicts { files } => (format!("resolve conflicts in {}", joined(files)), BTreeSet::new()),
            Self::ResolveParentConflicts { parents } => ("resolve conflicts in".to_owned(), parents.clone().into()),
            Self::Rebase { parents } => ("rebase onto".to_owned(), parents.clone().into()),
            Self::FixObligations { broken } => {
                (format!("fix obligations in {}", joined(broken.keys())), BTreeSet::new())
            }
            Self::RequestReview => ("request review".to_owned(), BTreeSet::new()),
            Self::Review { reviewers } => (format!("review by {}", joined(reviewers)), BTreeSet::new()),
            Self::AddOwners => ("add owners".to_owned(), BTreeSet::new()),
            Self::Endorse { owners } => (format!("endorsement by {}", joined(owners)), BTreeSet::new()),
            Self::LandParents { parents } => ("land parents".to_owned(), parents.clone().into()),
            Self::Land { into } => ("land into".to_owned(), BTreeSet::from([into.clone()])),
            Self::Queued { into } => ("queued to land into".to_owned(), BTreeSet::from([into.clone()])),
            Self::LandAgain { into, reason } => {
                let why = reason.as_ref().map_or_default(|reason| format!(" ({reason})"));
                (format!("dropped from the merge queue{why}; land again into"), BTreeSet::from([into.clone()]))
            }
        };
        let mut segments = vec![Segment::tagged(text, Tag::Accent)];
        for (i, change) in changes.into_iter().enumerate() {
            segments.push(Segment::plain(if i == 0 { " " } else { ", " }));
            segments.push(Segment::tagged(change.to_string(), Tag::ChangeId).leading_to(Target::Change {
                change,
                context: false,
                land: None,
            }));
        }
        segments
    }
}

/// `Label: a, b` or `Label: (none)`.
fn list(label: &str, items: impl Iterator<Item = Segment>) -> Line {
    let mut line = Line::default().push(Segment::tagged(label, Tag::Label)).push(Segment::plain(" "));
    let mut items = items.peekable();
    if items.peek().is_none() {
        return line.push(Segment::tagged("(none)", Tag::Muted));
    }
    for (i, item) in items.enumerate() {
        if i > 0 {
            line = line.push(Segment::plain(", "));
        }
        line = line.push(item);
    }
    line
}

/// The page as plain text, one line per line.
impl fmt::Display for Page {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for line in &self.lines {
            for segment in &line.segments {
                f.write_str(&segment.text)?;
            }
            f.write_str("\n")?;
        }
        Ok(())
    }
}

/// What a change is called wherever it is shown: its title, or its id when it has none.
/// What a heading says of a change shown as a land left it.
const AS_LANDED: &str = " · as landed";

fn as_landed(land: Option<RevisionId>) -> &'static str { land.map_or("", |_| AS_LANDED) }

pub fn name(id: &ChangeIdRef, title: Option<&str>) -> String { title.map_or_else(|| id.to_string(), str::to_owned) }

/// `a, b, c`.
fn joined(items: impl IntoIterator<Item: fmt::Display>) -> String {
    items.into_iter().map(|item| item.to_string()).collect::<Vec<_>>().join(", ")
}
