//! Review of a change: who has what of it left to review, and what of that a land waits for.

use std::collections::{BTreeMap, BTreeSet};

use cabaret_types::{
    CrKind, FileDiff, Identity, Pathspec, RepoPath, Result, Reviewing, RevisionId, log::LogAction, safeguard::Safeguard,
};
use nonempty_collections::NEBTreeSet;

use crate::{crs, transaction::Change};

impl Change<'_> {
    /// Who the change is up for review by. A landed one is past being held back from anyone, so
    /// whoever it asks has their review of it left, whatever stage it landed at.
    pub fn up_for_review_by(&self) -> Reviewing {
        match self.landed_at() {
            Some(_) => Reviewing::All,
            None => self.reviewing,
        }
    }

    /// The files `reviewer` has left to review, restricted to `pathspecs` (all when empty); see
    /// [`Self::unread_diffs`]. An owner reviews every file, unless they wrote the change on its
    /// forge; see [`Self::reviews_every_file`]. Anyone else reviews the files that obligations ask
    /// them for, and only once the change is up for review by all; broken obligations ask nobody,
    /// being the owners' to fix first.
    pub fn review_diffs(&self, reviewer: &Identity, pathspecs: &[Pathspec]) -> Result<Vec<FileDiff>> {
        let mut diffs = self.unread_diffs(reviewer, pathspecs)?;
        if self.reviews_every_file(reviewer) {
            return Ok(diffs);
        }
        if self.up_for_review_by() != Reviewing::All {
            return Ok(Vec::new());
        }
        let asked = self.asked()?;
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
    pub fn unreviewed(&self) -> Result<BTreeSet<Identity>> {
        let mut reviewers = BTreeSet::new();
        for owner in self.owners.iter().filter(|owner| self.reviews_every_file(owner)) {
            if !self.unread(owner)?.is_empty() {
                reviewers.insert(owner.clone());
            }
        }
        reviewers.extend(self.asked()?.block.into_keys());
        Ok(reviewers)
    }

    /// The files each reviewer has left to review. The reviewers are the owners, who review every
    /// file, and whoever else obligations ask or has marked files, who reviews what obligations
    /// still ask them for.
    fn left_to_review(&self) -> Result<BTreeMap<Identity, BTreeSet<RepoPath>>> {
        let mut left: BTreeMap<Identity, BTreeSet<RepoPath>> =
            self.reviewers().into_iter().map(|reviewer| (reviewer.clone(), BTreeSet::new())).collect();
        let asked = self.asked()?;
        for (reviewer, files) in asked.block.into_iter().chain(asked.follow) {
            left.entry(reviewer).or_default().extend(files);
        }
        for owner in self.owners.iter().filter(|owner| self.reviews_every_file(owner)) {
            left.insert(owner.clone(), self.unread(owner)?);
        }
        Ok(left)
    }

    /// What of review keeps the change from landing into its one parent, whoever asks and whatever
    /// they would allow; nothing once its review lets it land.
    pub fn review_left(&self) -> Result<Vec<Safeguard>> {
        self.check_open()?;
        self.review_safeguards(self.txn().change(self.landing_parent()?)?)
    }

    /// What of review keeps the change from landing into `parent`: files its reviewers have left,
    /// `CR`s left to fix, obligations that cannot be read, owners yet to endorse or too few of them,
    /// so that nobody but its author need have read it, and review left of the parent itself.
    pub fn review_safeguards(&self, parent: &Change<'_>) -> Result<Vec<Safeguard>> {
        let mut safeguards = Vec::new();
        if let Some(reviewers) = NEBTreeSet::try_from_set(self.unreviewed()?) {
            safeguards.push(Safeguard::Unreviewed { reviewers });
        }
        let crs = crs::added(self)?.into_iter().filter(|cr| cr.kind == CrKind::Now);
        if let Some(files) = NEBTreeSet::try_from_set(crs.map(|cr| cr.path).collect()) {
            safeguards.push(Safeguard::UnfixedCrs { files });
        }
        let broken = self.asked()?.broken;
        if let Some(files) = NEBTreeSet::try_from_set(broken.into_keys().collect()) {
            safeguards.push(Safeguard::BrokenObligations { files });
        }
        if let Some(owners) = NEBTreeSet::try_from_set(self.unendorsed()) {
            safeguards.push(Safeguard::Unendorsed { owners });
        }
        let minimum = self.minimum_owners()?;
        if self.owners.len() < minimum {
            safeguards.push(Safeguard::FewOwners { owners: self.owners.len(), minimum });
        }
        // A root has no diff of its own to review.
        if !parent.is_root()
            && let Some(reviewers) = NEBTreeSet::try_from_set(parent.unreviewed()?)
        {
            safeguards.push(Safeguard::ParentUnreviewed { parent: self.txn().named(parent.id())?, reviewers });
        }
        Ok(safeguards)
    }

    /// Put the change up for review by all once its owners are done with it: each has reviewed every
    /// file and endorsed, and they are as many as it is to have. Only from review by owners:
    /// a change up for review by no one waits for an owner to endorse it. Asked only as an
    /// endorsement is made, so review never widens while nobody is acting on it.
    pub fn open_to_all(&mut self) -> Result<()> {
        if self.reviewing != Reviewing::Owners
            || !self.unendorsed().is_empty()
            || self.owners.len() < self.minimum_owners()?
        {
            return Ok(());
        }
        for owner in self.owners.iter().filter(|owner| self.reviews_every_file(owner)) {
            if !self.unread(owner)?.is_empty() {
                return Ok(());
            }
        }
        self.record(LogAction::SetReviewing { reviewing: Reviewing::All });
        Ok(())
    }
}

/// Carry review across the land of `child` into `parent`, which the land moved from `before`
/// to its tip, so that nobody reads the child's work twice. It is carried for whoever
/// reviews either change, by what they had left of each before the land, one who does not review a
/// change having nothing left of it:
///
/// - Nothing left of the child, or nothing left of the parent: what the land brought them to review in the parent is
///   marked reviewed at the landed tip. Files they already had left of the parent stay left, and with them what the
///   child did to those files. For one who does not own the parent, so does what the child never asked them for and
///   they did not read there: the land may ask it of them first, by obligations only one side had.
/// - Something left of both: what they had left of the child is marked reviewed at its tip, since they will read it as
///   part of the parent. So too when obligations of both block on them for what they had left of the child, whatever
///   they had left of the parent: allowing the land past them there does not allow the parent's.
pub fn carry_review<'txn>(child: &mut Change<'txn>, parent: &mut Change<'txn>, before: RevisionId) -> Result<()> {
    let left_of_child = child.left_to_review()?;
    let blocking_child = child.asked()?.block;
    let left_before = parent.at(before).left_to_review()?;
    let left_landed = parent.left_to_review()?;
    let blocking_landed = parent.asked()?.block;
    let changed_by_child: BTreeSet<RepoPath> =
        child.changed_files(&[])?.into_iter().map(|file| file.path().clone()).collect();
    let landed = parent.tip;
    let none = BTreeSet::new();
    let reviewers: BTreeSet<&Identity> =
        left_of_child.keys().chain(left_before.keys()).chain(left_landed.keys()).collect();
    for reviewer in reviewers {
        let [left_of_child, left_before, left_landed] =
            [&left_of_child, &left_before, &left_landed].map(|left| left.get(reviewer).unwrap_or(&none));
        let owed = blocking_child
            .get(reviewer)
            .is_some_and(|files| blocking_landed.get(reviewer).is_some_and(|landed| files.is_subset(landed)));
        let (land, change, files) = match left_of_child.is_empty() || (left_before.is_empty() && !owed) {
            true => {
                let mut files = left_landed - left_before;
                if !parent.reviews_every_file(reviewer) {
                    let unread = child.unread(reviewer)?;
                    files.retain(|file| {
                        left_of_child.contains(file) || (changed_by_child.contains(file) && !unread.contains(file))
                    });
                }
                (None, &mut *parent, files)
            }
            false => (Some(landed), &mut *child, left_of_child.clone()),
        };
        let revision = change.tip;
        for file in files {
            change.record(LogAction::Mark { reviewer: reviewer.clone(), file, revision, land });
        }
    }
    Ok(())
}
