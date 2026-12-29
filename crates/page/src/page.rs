//! What pages show, as data for each frontend to present in its own way: drawn as [`Text`], or as
//! whatever richer a frontend has.

use std::{collections::BTreeSet, fmt, num::NonZeroUsize, path::PathBuf};

use cabaret_config::Hints;
use cabaret_types::{
    ChangeAt, ChangeId, ChangeIdRef, ChangeSnapshot, ChangedFile, ConflictMarker, Cr, Hunks, Identity, Land, Lands,
    LineCounts, RepoPath, Result, RevisionId,
};
use nonempty_collections::{NEBTreeMap, NEBTreeSet};

use crate::{
    home::{Home, HomeSection},
    text::Text,
};

/// What a [`Route`] leads to.
pub enum Page {
    Home { home: Home, section: HomeSection },
    Change(ChangePage),
}

/// One page of a change, which its tabs lead between.
pub struct ChangePage {
    pub id: ChangeId,
    /// The commit that made the land the change is shown as left by; `None` for as it now is.
    pub land: Option<RevisionId>,
    pub title: Option<String>,
    pub tip: RevisionId,
    pub counts: TabCounts,
    pub body: ChangeBody,
}

pub enum ChangeBody {
    Overview(Box<Overview>),
    /// The files `view` diffs, with their line counts where they were counted.
    Files {
        view: DiffView,
        files: Vec<(ChangedFile, Option<LineCounts>)>,
    },
    /// The lines `view` diffs in each file.
    Diff {
        view: DiffView,
        files: Vec<(ChangedFile, Hunks)>,
    },
}

/// A change as a whole, over the changes landed in it.
pub struct Overview {
    pub change: ChangeSnapshot,
    /// `None` for a change as a land left it, which nothing changes.
    pub now: Option<Standing>,
    pub lands: Lands,
}

/// Where a change stands, to `viewer`.
pub struct Standing {
    pub viewer: Identity,
    /// The working directory of the workspace holding it.
    pub workspace: CheckedOut<PathBuf>,
    pub next_step: Option<NextStep>,
    /// The parents whose latest commits it has yet to take.
    pub behind: BTreeSet<ChangeId>,
    /// The lands since moved on from that the viewer has yet to finish reviewing, in the order
    /// they were made.
    pub left_landed: Vec<LeftLanded>,
    /// Those its tip holds, for its owners to resolve.
    pub conflicts: BTreeSet<ConflictMarker>,
    /// Those of every kind its tip adds, whoever they ask, in file then line order.
    pub crs: Vec<Cr>,
}

/// A change as a land left it, with files left to review.
pub struct LeftLanded {
    pub land: Land,
    pub files: NonZeroUsize,
}

impl ChangePage {
    pub fn at(&self) -> ChangeAt<'_> { ChangeAt { change: &self.id, land: self.land } }

    /// The view it lists or diffs the files of; `None` for the overview.
    pub fn view(&self) -> Option<DiffView> {
        match &self.body {
            ChangeBody::Overview(_) => None,
            ChangeBody::Files { view, .. } | ChangeBody::Diff { view, .. } => Some(*view),
        }
    }

    fn text(&self, hints: Hints) -> Text {
        let title = self.title.as_deref();
        let mut text = match &self.body {
            ChangeBody::Overview(overview) => overview.text(&self.id, hints),
            ChangeBody::Files { view, files } => Text::files(self.at(), title, *view, files),
            ChangeBody::Diff { view, files } => Text::diff(self.at(), title, *view, files),
        };
        // Under the heading, which names the change the tabs are of.
        text.insert(1, Text::change_tabs(self.at(), self.view(), self.counts, hints));
        text
    }
}

impl Overview {
    pub fn text(&self, id: &ChangeIdRef, hints: Hints) -> Text {
        let mut text = match &self.now {
            None => Text::land(id, &self.change),
            Some(standing) => Text::show(id, &self.change, standing, hints),
        };
        text.append(Text::landed(&self.lands));
        text
    }
}

impl Page {
    /// It drawn as text, naming the keys frontends bind when `hints` are shown.
    pub fn text(&self, hints: Hints) -> Result<Text> {
        match self {
            Self::Home { home, section } => Text::home_section(home, *section),
            Self::Change(page) => Ok(page.text(hints)),
        }
    }
}

/// The first thing standing between a change and landing, in the order they must be resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NextStep {
    /// It is archived, and its branch has since gained commits that nothing took in.
    Unarchive,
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
    /// Origin's branch has commits this one does not, as where a workspace's uncommitted changes
    /// kept syncing from bringing them.
    Sync,
    /// Everyone asked by the `CR`s it adds, not put off for later, which are fixed before it lands:
    /// nobody, where each is for a role without people, which leaves them to its owners.
    FixCrs {
        asked: BTreeSet<Identity>,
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

/// `a, b, c`.
fn joined(items: impl IntoIterator<Item: fmt::Display>) -> String {
    items.into_iter().map(|item| item.to_string()).collect::<Vec<_>>().join(", ")
}

impl NextStep {
    /// Whether the step is `viewer`'s to take as an owner of the change, not one they wait on
    /// others for: fellow reviewers and endorsers, whoever is to mend or land its parents, or the
    /// forge's merge queue.
    pub fn awaits(&self, viewer: &Identity) -> bool {
        match self {
            Self::FixCrs { asked } => asked.is_empty() || asked.contains(viewer),
            Self::Review { reviewers } => reviewers.contains(viewer),
            Self::Endorse { owners } => owners.contains(viewer),
            Self::ResolveParentConflicts { .. } | Self::LandParents { .. } | Self::Queued { .. } => false,
            Self::Unarchive
            | Self::AddCode
            | Self::FixParents
            | Self::ResolveConflicts { .. }
            | Self::Rebase { .. }
            | Self::FixObligations { .. }
            | Self::Sync
            | Self::RequestReview
            | Self::AddOwners
            | Self::Land { .. }
            | Self::LandAgain { .. } => true,
        }
    }

    /// What to do, followed by the changes it is to do with.
    pub fn phrase(&self) -> (String, BTreeSet<ChangeId>) {
        match self {
            Self::Unarchive => ("unarchive for commits made since".to_owned(), BTreeSet::new()),
            Self::AddCode => ("add code".to_owned(), BTreeSet::new()),
            Self::FixParents => ("fix parents".to_owned(), BTreeSet::new()),
            Self::ResolveConflicts { files } => (format!("resolve conflicts in {}", joined(files)), BTreeSet::new()),
            Self::ResolveParentConflicts { parents } => ("resolve conflicts in".to_owned(), parents.clone().into()),
            Self::Rebase { parents } => ("rebase onto".to_owned(), parents.clone().into()),
            Self::FixObligations { broken } => {
                (format!("fix obligations in {}", joined(broken.keys())), BTreeSet::new())
            }
            Self::Sync => ("sync with origin".to_owned(), BTreeSet::new()),
            Self::FixCrs { asked } if asked.is_empty() => ("fix CRs".to_owned(), BTreeSet::new()),
            Self::FixCrs { asked } => (format!("CR fixes by {}", joined(asked)), BTreeSet::new()),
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
        }
    }

    /// Whether the step is to mend what keeps the change from landing as it stands.
    pub fn blocked(&self) -> bool { matches!(self, Self::ResolveConflicts { .. } | Self::FixObligations { .. }) }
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
