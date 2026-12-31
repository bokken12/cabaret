//! One change, with all there is to say of it.
// CR-someday(joel): clean up?

use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroUsize,
    ops::Range,
};

use cabaret_page::{DiffView, NextStep};
use cabaret_types::{
    ChangeAt, ChangeId, ChangeIdRef, ChangedFile, ConflictMarker, Cr, CrKind, CrStanding, FileVersion, Hunks, Identity,
    Land, Lands, LineCounts, NamedChange, RepoPath, Result, Reviewing, RevisionId, ViewDiff,
};
use serde::Serialize;
use ts_rs::TS;

use crate::{
    cabaret::{
        Audience, Cabaret, behind, diffs, landed_left, listed_files, next_step, sides, unordered_view_diff, view_diff,
        viewed,
    },
    concerns::{CheckedOutAt, checked_out_at},
    crs,
    transaction::{Change, Transaction},
    version::Version,
    workspace::is_dedicated,
};

/// A change as it now is, or as a land left it.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub viewer: Identity,
    pub version: Version,
    /// The parent of a new change unless told otherwise.
    pub trunk: ChangeId,
    pub change: ChangeId,
    pub land: Option<RevisionId>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub archived: bool,
    /// The commit that landed it, if it has not moved on from there.
    pub landed: Option<RevisionId>,
    pub permanent: bool,
    pub reviewing: Reviewing,
    pub parents: BTreeSet<NamedChange>,
    pub tip: RevisionId,
    pub bases: BTreeSet<RevisionId>,
    pub reviewers: Vec<Reviewer>,
    /// How many files it changes.
    pub files: usize,
    /// How many of those the viewer has left to review.
    pub left: usize,
    /// The changes landed in it.
    pub lands: Landed,
    /// `None` for a change as a land left it, which nothing changes.
    pub now: Option<Now>,
}

/// Where a change stands, and what is to be done about it.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Now {
    pub next_step: Option<NextStep>,
    /// The parents whose latest commits it has yet to take.
    pub behind: BTreeSet<NamedChange>,
    /// The lands since moved on from that the viewer has yet to finish reviewing, in the order they
    /// were made.
    pub left_landed: Vec<LeftLand>,
    pub conflicts: BTreeSet<ConflictMarker>,
    /// Those its tip adds that are to be fixed before it lands, in file then line order: not those put off for later.
    pub crs: Vec<AddedCr>,
    /// Nothing for a viewer elsewhere, whose workspaces these are not.
    pub placement: Option<Placement>,
}

/// Whether a change is checked out on this device.
#[derive(Debug, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Placement {
    CheckedOut(CheckedOutAt),
    Nowhere {
        /// Whether the workspace that the asker has open could check it out, not being another change's own.
        switchable: bool,
    },
}

/// Someone who owns or reviews a change.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Reviewer {
    pub who: Identity,
    pub owner: bool,
    pub endorsed: bool,
    /// How many files are theirs to review or were reviewed by them, `left` included.
    pub files: usize,
    /// How many files they have left to review, whether or not it is yet up for review by them.
    pub left: usize,
    /// Whether a land waits for them to.
    pub blocks: bool,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LeftLand {
    pub land: Land,
    #[ts(as = "usize")]
    pub files: NonZeroUsize,
}

#[derive(Debug, Serialize, TS)]
pub struct Landed {
    /// Latest first.
    pub latest: Vec<Land>,
    /// Whether earlier ones were left out.
    pub earlier: bool,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AddedCr {
    pub path: RepoPath,
    /// Counted from one.
    pub line: u32,
    pub text: String,
    /// Nobody, for a role without people.
    pub asked: BTreeSet<Identity>,
}

/// The files a view diffs.
#[derive(Debug, Serialize, TS)]
pub struct Files {
    /// The tip they were diffed at, which is what reading them reviews.
    pub tip: RevisionId,
    /// What the workspace had saved, where that is what is diffed: what discarding any is to lose.
    pub saved: Option<RevisionId>,
    pub files: Vec<ListedFile>,
}

/// A file a view diffs, with its lines counted unless there were too many files to.
#[derive(Debug, Serialize, TS)]
pub struct ListedFile {
    pub file: ChangedFile,
    pub lines: Option<LineCounts>,
}

/// How a view diffs some of its files.
#[derive(Debug, Serialize, TS)]
pub struct Diffed {
    /// The tip they were diffed at, which is what reading them reviews.
    pub tip: RevisionId,
    pub bases: BTreeSet<RevisionId>,
    pub files: Vec<DiffedFile>,
}

#[derive(Debug, Serialize, TS)]
pub struct DiffedFile {
    pub file: ChangedFile,
    pub contents: Contents,
}

#[derive(Debug, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Contents {
    Binary,
    /// Too much to read.
    Large,
    Text {
        /// Empty where the file is not on this side.
        before: String,
        after: String,
        /// How they differ, as the hunks of a unified diff.
        hunks: String,
        /// Those of `after` that the change adds, rather than has from its parents, in line order.
        crs: Vec<DiffedCr>,
    },
}

/// A `CR` in a file as it now is.
#[derive(Debug, Serialize, TS)]
pub struct DiffedCr {
    /// Counted from one.
    pub line: u32,
    /// Where on the line it is, in UTF-16 code units.
    pub marker: Range<u32>,
    pub standing: CrStanding,
}

/// The most bytes that the files diffed together may have on both sides and still be shown.
const LARGE: usize = 8 << 20;

impl Contents {
    /// Takes what it shows from the bytes that there is `room` for.
    fn new(before: Option<&FileVersion>, after: Option<&FileVersion>, crs: Vec<DiffedCr>, room: &mut usize) -> Self {
        let size = [before, after].into_iter().flatten().map(|side| side.data.len()).sum();
        let Some(rest) = room.checked_sub(size) else { return Self::Large };
        let Hunks::Text(hunks) = Hunks::new(before, after) else { return Self::Binary };
        *room = rest;
        let text = |side: Option<&FileVersion>| side.map_or_default(|side| side.data.to_string());
        Self::Text {
            before: text(before),
            after: text(after),
            hunks: hunks.iter().map(|hunk| hunk.unified().to_string()).collect(),
            crs,
        }
    }
}

/// The `CR`s that the change `at` is of has added by the after side of `view`.
fn added_by<'txn>(txn: &'txn Transaction<'txn>, at: ChangeAt<'_>, view: DiffView) -> Result<Vec<Cr>> {
    let change = viewed(txn, at)?;
    match (view, at.land) {
        (DiffView::Workspace, _) => crs::find(&change, &change.saved_diffs(change.checked_out()?)?),
        // Those kept are of the change as it now is.
        (DiffView::Diff | DiffView::Review, Some(_)) => crs::find(&change, &diffs(&change, &[])?),
        (DiffView::Diff | DiffView::Review, None) => crs::added(&change),
    }
}

impl Cabaret {
    pub fn detail(&self, at: ChangeAt<'_>) -> Result<Detail> {
        let viewer = self.identity()?;
        let (version, trunk) = (self.version(Some(at.change))?, self.trunk()?);
        self.store.query(|txn| {
            let change = viewed(txn, at)?;
            let snapshot = change.snapshot()?;
            let now = match at.land {
                Some(_) => None,
                None => Some(now(txn, txn.change(at.change)?, &viewer, self.audience)?),
            };
            let Lands { latest, earlier } = change.lands()?;
            Ok(Detail {
                version,
                trunk,
                change: at.change.to_owned(),
                land: at.land,
                title: snapshot.title,
                description: snapshot.description,
                archived: snapshot.archived,
                landed: snapshot.landed,
                permanent: snapshot.permanent,
                reviewing: snapshot.reviewing,
                parents: named(txn, &snapshot.parents)?,
                tip: snapshot.tip,
                bases: snapshot.bases,
                reviewers: reviewers(&change)?,
                files: change.changed_files(&[])?.len(),
                left: change.review_diffs(&viewer, &[])?.len(),
                lands: Landed { latest, earlier },
                now,
                viewer,
            })
        })
    }

    /// How `at`'s `view` diffs the files at `paths`, in their order, without any that it does not, as
    /// once they are reviewed.
    pub fn diffed(&self, at: ChangeAt<'_>, view: DiffView, paths: &[RepoPath]) -> Result<Diffed> {
        self.store.query(|txn| {
            // All of them, as a rename is only seen as one with its source in view.
            let ViewDiff { tip, files, .. } = unordered_view_diff(txn, self.audience, at, view, &[])?;
            let mut diffs: BTreeMap<_, _> = files.into_iter().map(|diff| (diff.file.path().clone(), diff)).collect();
            let mut room = LARGE;
            let viewer = self.identity()?;
            let change = viewed(txn, at)?;
            let roles = change.roles()?;
            // Which takes reading everything the change touches, and few files hold any.
            let mut added = None;
            let files = paths.iter().filter_map(|path| diffs.remove(path)).map(|diff| {
                let (before, after) = sides(txn, &diff)?;
                let path = diff.file.path();
                let holds = after.as_ref().is_some_and(|after| !Cr::all(path, &after.data, &roles).is_empty());
                if holds && added.is_none() {
                    added = Some(added_by(txn, at, view)?);
                }
                let crs = added.iter().flatten().filter(|cr| cr.path == *path).map(|cr| DiffedCr {
                    line: cr.line,
                    marker: cr.marker.clone(),
                    standing: cr.standing(&viewer, &change.owners),
                });
                let crs = crs.collect();
                let contents = Contents::new(before.as_ref(), after.as_ref(), crs, &mut room);
                Ok(DiffedFile { file: diff.file, contents })
            });
            let bases = change.snapshot()?.bases;
            Ok(Diffed { tip, bases, files: files.collect::<Result<_>>()? })
        })
    }

    /// The files `at`'s `view` diffs, in the order to read them.
    pub fn files(&self, at: ChangeAt<'_>, view: DiffView) -> Result<Files> {
        self.store.query(|txn| {
            let diff = view_diff(txn, self.audience, at, view, &[])?;
            let (tip, saved) = (diff.tip, diff.saved);
            let files = listed_files(txn, diff.files)?;
            Ok(Files { tip, saved, files: files.into_iter().map(|(file, lines)| ListedFile { file, lines }).collect() })
        })
    }
}

fn named<'txn>(txn: &'txn Transaction<'txn>, changes: &BTreeSet<ChangeId>) -> Result<BTreeSet<NamedChange>> {
    changes.iter().map(|change| txn.named(change)).collect()
}

fn placement<'txn>(txn: &'txn Transaction<'txn>, change: &ChangeIdRef) -> Result<Placement> {
    if let Some(at) = checked_out_at(txn, |id| **id == *change)?.into_values().next() {
        return Ok(Placement::CheckedOut(at));
    }
    let switchable = match txn.current_workspace()? {
        Some(current) => !is_dedicated(txn, txn.workspace(current.to_ref())?),
        None => false,
    };
    Ok(Placement::Nowhere { switchable })
}

fn now<'txn>(
    txn: &'txn Transaction<'txn>,
    change: &Change<'txn>,
    viewer: &Identity,
    audience: Audience,
) -> Result<Now> {
    // Those of a change no longer open went with it, or were dropped.
    let (crs, conflicts) = match change.archived {
        true => (Vec::new(), BTreeSet::new()),
        false => (crs::added(change)?, change.conflicts()?),
    };
    let next_step = next_step(txn, change.id(), viewer, &crs)?;
    let left_landed = landed_left(txn, change, viewer)?.into_iter().map(|(land, landed, files)| {
        let title = landed.title.clone().unwrap_or_else(|| change.id().to_string());
        LeftLand { land: Land { change: change.id().to_owned(), commit: land, title }, files }
    });
    let placement = match audience {
        Audience::Elsewhere => None,
        Audience::Here => Some(placement(txn, change.id())?),
    };
    Ok(Now {
        next_step,
        behind: named(txn, &behind(txn, change.id())?)?,
        left_landed: left_landed.collect(),
        conflicts,
        crs: crs
            .into_iter()
            .filter(|cr| cr.kind == CrKind::Now)
            .map(|cr| AddedCr {
                asked: cr.asked_of(&change.owners).clone(),
                path: cr.path,
                line: cr.line,
                text: cr.text,
            })
            .collect(),
        placement,
    })
}

/// Its owners, then whoever else reviews it.
fn reviewers(change: &Change<'_>) -> Result<Vec<Reviewer>> {
    let left = change.left_to_review()?;
    let blocking = change.unreviewed()?;
    let people = left.keys().chain(&change.owners).chain(&change.endorsers).collect::<BTreeSet<_>>();
    let changed: BTreeSet<RepoPath> = change.changed_files(&[])?.iter().map(|file| file.path().clone()).collect();
    let none = BTreeSet::new();
    let mut reviewers = people
        .into_iter()
        .map(|who| {
            let left = left.get(who).unwrap_or(&none);
            let read = &changed - &change.unread(who)?;
            Ok(Reviewer {
                who: who.clone(),
                owner: change.owners.contains(who),
                endorsed: change.endorsers.contains(who),
                files: (&read | left).len(),
                left: left.len(),
                blocks: blocking.contains(who),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    reviewers.sort_by_key(|reviewer| !reviewer.owner);
    Ok(reviewers)
}
