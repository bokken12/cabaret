//! GitHub pull requests, read as the history of events that importing records in a change's log.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write as _,
    process::{Command, Stdio},
    time::Duration,
};

use cabaret_types::{
    ChangeId, ForgeChangeId, Identity, Result, Reviewing, RevisionId, TimestampS,
    log::{EventPlace, ForgeEvent, LogAction},
};
use curl::easy::{Easy, List};
use nonempty_collections::NEBTreeSet;
use serde::{
    Deserialize,
    de::{DeserializeOwned, IgnoredAny},
};
use serde_json::json;

/// The GraphQL query answered by a [`Response`]; takes `owner`, `name`, `number`, and `after`, the
/// cursor its page of events follows.
pub const TIMELINE_QUERY: &str = include_str!("timeline.graphql");

/// What GitHub answers a GraphQL request with: the `data` asked for, `errors`, or some of each.
#[derive(Debug, Deserialize)]
pub struct Response<D = Data> {
    pub data: Option<D>,
    #[serde(default)]
    pub errors: Vec<ResponseError>,
}

#[derive(Debug, Deserialize)]
pub struct ResponseError {
    pub message: String,
}

impl<D> Response<D> {
    /// What `found` finds in the data, unless GitHub answered with errors instead.
    fn found<T>(self, found: impl FnOnce(D) -> Option<T>) -> Result<T> {
        match self.data.and_then(found) {
            Some(found) if self.errors.is_empty() => Ok(found),
            _ => {
                let messages: Vec<_> = self.errors.into_iter().map(|error| error.message).collect();
                Err(format!("GitHub refused the query: {}", messages.join("; ")))?
            }
        }
    }
}

impl<P> Response<Data<P>> {
    /// The pull request asked for, unless GitHub answered with errors instead.
    pub fn pull_request(self) -> Result<P> {
        self.found(|data| data.repository.and_then(|repository| repository.pull_request))
    }
}

#[derive(Debug, Deserialize)]
pub struct Data<P = PullRequest> {
    pub repository: Option<Repository<P>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Repository<P = PullRequest> {
    pub pull_request: Option<P>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub id: String,
    pub number: ForgeChangeId,
    pub created_at: String,
    pub title: String,
    pub is_draft: bool,
    pub base_ref_name: String,
    pub head_ref_name: String,
    /// The head branch's tip, which stays as it was once merged or closed, whatever is pushed since.
    pub head_ref_oid: RevisionId,
    pub author: Option<Actor>,
    pub body: String,
    /// When the body last changed; `None` while it is as the pull request was opened with.
    pub last_edited_at: Option<String>,
    /// Who last changed the body.
    pub editor: Option<Actor>,
    pub review_requests: ReviewRequests,
    pub timeline_items: TimelineItems,
}

/// The reviews asked for and not yet given; GitHub takes no more than fit one page.
#[derive(Debug, Deserialize)]
pub struct ReviewRequests {
    pub nodes: Vec<ReviewRequest>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewRequest {
    /// Whether GitHub asked by itself, for `CODEOWNERS`, though its event names whoever set that off.
    pub as_code_owner: bool,
    /// `None` for one the token may not see.
    pub requested_reviewer: Option<Reviewer>,
}

/// A pull request's body as a description: line endings as git keeps them, and none when empty.
fn description(body: &str) -> Option<String> { Some(body.replace("\r\n", "\n")).filter(|body| !body.is_empty()) }

/// `None` wherever GitHub gives one stands for an account since deleted.
#[derive(Debug, Deserialize)]
pub struct Actor {
    pub login: String,
    /// What kind of account it is, where that was asked: of whoever opened, renamed, closed or
    /// reopened a pull request or changed its base, and of whoever asked for a review.
    #[serde(rename = "__typename")]
    pub kind: Option<String>,
}

impl Actor {
    /// Whether this is an app rather than a person, as whatever syncs for a repository may be.
    fn is_bot(&self) -> bool { self.kind.as_deref() == Some("Bot") }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineItems {
    pub page_info: PageInfo,
    pub nodes: Vec<TimelineItem>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageInfo {
    pub has_next_page: bool,
    pub end_cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "__typename", rename_all_fields = "camelCase")]
pub enum TimelineItem {
    RenamedTitleEvent {
        id: String,
        created_at: String,
        actor: Option<Actor>,
        previous_title: String,
        current_title: String,
    },
    BaseRefChangedEvent {
        id: String,
        created_at: String,
        actor: Option<Actor>,
        previous_ref_name: String,
        current_ref_name: String,
    },
    /// GitHub moving the pull request to another base because its own was merged and deleted.
    AutomaticBaseChangeSucceededEvent {
        id: String,
        created_at: String,
        actor: Option<Actor>,
        old_base: String,
        new_base: String,
    },
    ReviewRequestedEvent {
        id: String,
        created_at: String,
        actor: Option<Actor>,
        requested_reviewer: Option<Reviewer>,
    },
    ReviewRequestRemovedEvent {
        id: String,
        created_at: String,
        actor: Option<Actor>,
        requested_reviewer: Option<Reviewer>,
    },
    PullRequestReview {
        id: String,
        submitted_at: Option<String>,
        author: Option<Actor>,
        state: ReviewState,
        /// What the pull request's head was when the review was made, where GitHub still says.
        commit: Option<ReviewedCommit>,
    },
    IssueComment {
        id: String,
        created_at: String,
        author: Option<Actor>,
    },
    ReviewDismissedEvent {
        id: String,
        created_at: String,
        actor: Option<Actor>,
        review: Option<Review>,
    },
    ReadyForReviewEvent {
        id: String,
        created_at: String,
        actor: Option<Actor>,
    },
    ConvertToDraftEvent {
        id: String,
        created_at: String,
        actor: Option<Actor>,
    },
    ReopenedEvent {
        id: String,
        created_at: String,
        actor: Option<Actor>,
    },
    ClosedEvent {
        id: String,
        created_at: String,
        actor: Option<Actor>,
    },
    MergedEvent {
        id: String,
        created_at: String,
        actor: Option<Actor>,
        /// What the merge left in the base branch; `None` once GitHub no longer has it.
        commit: Option<MergeCommit>,
    },
    AddedToMergeQueueEvent {
        id: String,
        created_at: String,
        actor: Option<Actor>,
    },
    RemovedFromMergeQueueEvent {
        id: String,
        created_at: String,
        actor: Option<Actor>,
        reason: Option<String>,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
pub struct MergeCommit {
    pub oid: RevisionId,
    pub parents: Parents,
}

/// A commit's parents, in its own order.
#[derive(Debug, Deserialize)]
pub struct Parents {
    pub nodes: Vec<Parent>,
}

#[derive(Debug, Deserialize)]
pub struct Parent {
    pub oid: RevisionId,
}

/// A pull request's merge, as recording the land it made needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Merge {
    /// The head that was merged.
    pub revision: RevisionId,
    /// What the base branch was at when it took the merge.
    pub onto: RevisionId,
    /// What the merge left in the base branch.
    pub commit: RevisionId,
    /// Whether that leaves the head out of the base branch's history, as a squash or a rebase
    /// does, so that whatever was built on the head meets its work again under other commits.
    pub squashed: bool,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "__typename")]
pub enum Reviewer {
    User {
        login: String,
    },
    // TODO-someday(joel): a team asked to review has no identity to become an owner as.
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
pub struct ReviewedCommit {
    pub oid: RevisionId,
}

#[derive(Debug, Deserialize)]
pub struct Review {
    pub author: Option<Actor>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReviewState {
    Approved,
    ChangesRequested,
    #[serde(other)]
    Other,
}

// TODO-someday(joel): a login can be renamed, after which the same event imports as a different
// commit; the account's numeric id never changes, but is not what people write.
fn identity(actor: Option<&Actor>) -> Identity { account(actor.map_or("ghost", |actor| &actor.login)) }

/// The identity of the GitHub account `login`.
fn account(login: &str) -> Identity { Identity(format!("github:{login}")) }

fn time(timestamp: &str) -> Result<TimestampS> { Ok(timestamp.parse::<jiff::Timestamp>()?.as_second()) }

/// Makes a pull request's events, given them in order, telling those of one second apart.
#[derive(Clone)]
struct Events {
    forge_change: ForgeChangeId,
    /// How many events there have been in each second.
    counts: BTreeMap<TimestampS, u32>,
}

impl Events {
    fn next(&mut self, id: &str, at: &str, actor: Option<&Actor>, actions: Vec<LogAction>) -> Result<ForgeEvent> {
        let time = time(at)?;
        let count = self.counts.entry(time).or_default();
        let place = EventPlace { forge_change: self.forge_change, nth: *count };
        *count += 1;
        let by_app = actor.is_some_and(Actor::is_bot);
        Ok(ForgeEvent { id: id.parse()?, place, author: identity(actor), by_app, time, actions })
    }
}

impl PullRequest {
    /// The change this is the forge change of: the one named for its head branch.
    pub fn change(&self) -> Result<ChangeId> { Ok(self.head_ref_name.parse()?) }

    /// How this was merged; `None` when it has not been, or GitHub no longer has the commit.
    // TODO-someday(joel): a rebase merge that had nothing to rewrite leaves the head itself in the
    // base branch, and is then measured from the head's parent rather than where it began.
    pub fn merge(&self) -> Result<Option<Merge>> {
        let commit = self.timeline_items.nodes.iter().find_map(|item| match item {
            TimelineItem::MergedEvent { commit, .. } => commit.as_ref(),
            _ => None,
        });
        let Some(commit) = commit else { return Ok(None) };
        let onto = commit.parents.nodes.first().ok_or_else(|| format!("merge commit {} has no parents", commit.oid))?;
        let squashed = commit.parents.nodes.get(1).is_none_or(|merged| merged.oid != self.head_ref_oid);
        Ok(Some(Merge { revision: self.head_ref_oid, onto: onto.oid, commit: commit.oid, squashed }))
    }

    /// The commits this was approved at and closed at, which recording those takes having.
    pub fn recorded(&self) -> BTreeSet<RevisionId> {
        let closed = self.closed().map(|_| self.head_ref_oid);
        let approved = self.timeline_items.nodes.iter().filter_map(|item| match item {
            TimelineItem::PullRequestReview { state: ReviewState::Approved, commit, .. } => commit.as_ref(),
            _ => None,
        });
        approved.map(|commit| commit.oid).chain(closed).collect()
    }

    /// The id of the event that closed this for good so far; `None` while it is open.
    fn closed(&self) -> Option<&str> {
        let last = self.timeline_items.nodes.iter().rev().find_map(|item| match item {
            TimelineItem::ClosedEvent { id, .. } => Some(Some(id.as_str())),
            TimelineItem::ReopenedEvent { .. } => Some(None),
            _ => None,
        });
        last.flatten()
    }

    /// The events of asking those whose review is still to come as code owners.
    fn asked_as_code_owners(&self) -> BTreeSet<&str> {
        let mut last = BTreeMap::new();
        for item in &self.timeline_items.nodes {
            if let TimelineItem::ReviewRequestedEvent {
                id, requested_reviewer: Some(Reviewer::User { login }), ..
            } = item
            {
                last.insert(login, id.as_str());
            }
        }
        let pending = self.review_requests.nodes.iter().filter(|request| request.as_code_owner);
        pending
            .filter_map(|request| match &request.requested_reviewer {
                Some(Reviewer::User { login }) => last.get(login).copied(),
                _ => None,
            })
            .collect()
    }

    /// This pull request's history as the events importing records, oldest first. Opening it is
    /// the first, under the pull request's own id, and sets what later events then change: GitHub
    /// keeps no event for it, so how it began is read back from the first event to change each.
    /// GitHub does not let an author approve their own, so the author endorses by having it ready
    /// for review: on opening it so, and on each later marking of it as ready. Each edit of the
    /// body is an event too, setting the description to the body it left. A merge is the forge
    /// landing the change, measured from `merge_base`, that of the revisions [`Self::merge`] names.
    /// What closed it says where it left the head. A comment changes nothing a change records, but on a
    /// closed pull request is an event without actions, as the log is how to tell that one is quiet.
    /// Every page of them must be read, as [`GitHub::pull_request`] reads them.
    ///
    /// The body is read only as it stands, GitHub letting no app see what it held before. So its last edit is the one
    /// event of it, and what it was opened with is known only until then.
    ///
    /// Review is read so that someone who only uses GitHub can meet what a change asks of them:
    ///
    /// - Whoever opened it wrote it, and is recorded as its forge author. An app that opened it did so for someone
    ///   else, so is neither that nor an owner, and nor is an account since deleted.
    /// - An approval reviews every file as the head then had it, and endorses. One of a commit among `lost`, those
    ///   origin no longer has, only endorses.
    /// - Someone a person asks to review becomes an owner, as does whoever reviews unasked. Someone an app asks does
    ///   not, nor by then reviewing: the app asks for whoever the change already asks.
    /// - Someone asked for `CODEOWNERS` becomes one only by reviewing, since any one of those it names will do. GitHub
    ///   says why it asked only until they review, so the event is recorded though it does nothing: importing it later
    ///   would make them an owner.
    pub fn events(&self, merge_base: Option<RevisionId>, lost: &BTreeSet<RevisionId>) -> Result<Vec<ForgeEvent>> {
        assert!(
            !self.timeline_items.page_info.has_next_page,
            "pull request {} is missing pages of its events",
            self.id
        );
        let items = &self.timeline_items.nodes;
        let title = items.iter().find_map(|item| match item {
            TimelineItem::RenamedTitleEvent { previous_title, .. } => Some(previous_title),
            _ => None,
        });
        let base = items.iter().find_map(|item| match item {
            TimelineItem::BaseRefChangedEvent { previous_ref_name: previous, .. }
            | TimelineItem::AutomaticBaseChangeSucceededEvent { old_base: previous, .. } => Some(previous),
            _ => None,
        });
        let draft = items.iter().find_map(|item| match item {
            TimelineItem::ReadyForReviewEvent { .. } => Some(true),
            TimelineItem::ConvertToDraftEvent { .. } => Some(false),
            _ => None,
        });
        let draft = draft.unwrap_or(self.is_draft);
        let author = self.author.as_ref().filter(|author| !author.is_bot()).map(|author| account(&author.login));
        // An earlier pull request from the branch may have been closed, archiving the change.
        let mut actions = vec![LogAction::Unarchive];
        if let Some(author) = &author {
            actions.push(LogAction::AddOwner { owner: author.clone() });
            actions.push(LogAction::SetForgeAuthor { author: author.clone() });
            if !draft {
                actions.push(LogAction::Endorse { endorser: author.clone() });
            }
        }
        actions.extend([
            LogAction::SetTitle { title: Some(title.unwrap_or(&self.title).clone()) },
            LogAction::AddParent { parent: base.unwrap_or(&self.base_ref_name).parse()? },
            LogAction::SetReviewing { reviewing: reviewing(draft) },
        ]);
        if self.last_edited_at.is_none() {
            actions.push(LogAction::SetDescription { description: description(&self.body) });
        }
        let mut in_timeline = Events { forge_change: self.number, counts: BTreeMap::new() };
        let mut events = vec![in_timeline.next(&self.id, &self.created_at, self.author.as_ref(), actions)?];
        // Counted apart, as GitHub does not say how they interleave and neither sets what the other does.
        let mut in_edits = in_timeline.clone();
        let land = match (self.merge()?, merge_base) {
            (Some(merge), Some(base)) => Some(LogAction::Land {
                revision: merge.revision,
                bases: NEBTreeSet::new(base),
                commit: merge.commit,
                into: Some(self.base_ref_name.parse()?),
            }),
            (Some(_), None) => Err(format!("pull request {} was merged, so takes a merge base to read", self.id))?,
            (None, _) => None,
        };
        // GitHub says where it stands closed, not where any earlier closing left it.
        let closed = self.closed().filter(|_| !lost.contains(&self.head_ref_oid)).map(|id| (id, self.head_ref_oid));
        // Counted apart too, so that a comment moves no other event of its second.
        let mut in_comments = in_timeline.clone();
        let mut is_closed = false;
        let mut asked_by_app = BTreeSet::new();
        let asked_as_code_owners = self.asked_as_code_owners();
        for item in items {
            match item {
                TimelineItem::ClosedEvent { .. } | TimelineItem::MergedEvent { .. } => is_closed = true,
                TimelineItem::ReopenedEvent { .. } => is_closed = false,
                TimelineItem::IssueComment { id, created_at: at, author }
                | TimelineItem::PullRequestReview {
                    id,
                    submitted_at: Some(at),
                    author,
                    state: ReviewState::Other,
                    ..
                } if is_closed => {
                    events.push(in_comments.next(id, at, author.as_ref(), Vec::new())?);
                }
                _ => {}
            }
            if let TimelineItem::ReviewRequestedEvent {
                actor,
                requested_reviewer: Some(Reviewer::User { login }),
                ..
            } = item
            {
                match actor.as_ref().is_some_and(Actor::is_bot) {
                    true => asked_by_app.insert(login),
                    false => asked_by_app.remove(login),
                };
            }
            let reading = Reading {
                author: author.as_ref(),
                land: land.as_ref(),
                closed,
                lost,
                asked_by_app: &asked_by_app,
                asked_as_code_owners: &asked_as_code_owners,
            };
            events.extend(item.event(&reading, &mut in_timeline)?);
        }
        if let Some(at) = &self.last_edited_at {
            // GitHub gives an edit an id only in the history, so one is made of what tells it apart.
            let id = format!("{}/body/{at}", self.id);
            let actions = vec![LogAction::SetDescription { description: description(&self.body) }];
            events.push(in_edits.next(&id, at, self.editor.as_ref(), actions)?);
        }
        Ok(events)
    }
}

/// The reason GitHub gives for removing from a merge queue the pull request it merged.
const QUEUE_MERGED: &str = "merged";

/// A draft is still being written; anything else is up for review.
fn reviewing(draft: bool) -> Reviewing {
    match draft {
        true => Reviewing::None,
        false => Reviewing::Owners,
    }
}

/// What reading one event of a pull request takes from the rest of it.
struct Reading<'a> {
    /// Who opened it, unless an app did, or an account since deleted.
    author: Option<&'a Identity>,
    /// What its merge records.
    land: Option<&'a LogAction>,
    /// The event that left it closed, and where its head then was.
    closed: Option<(&'a str, RevisionId)>,
    /// The commits reviews were made of that origin no longer has.
    lost: &'a BTreeSet<RevisionId>,
    /// The logins an app, and no person since, has asked to review it by now.
    asked_by_app: &'a BTreeSet<&'a String>,
    /// See [`PullRequest::asked_as_code_owners`].
    asked_as_code_owners: &'a BTreeSet<&'a str>,
}

impl TimelineItem {
    /// `None` for an event that changes nothing a change records.
    fn event(&self, reading: &Reading<'_>, events: &mut Events) -> Result<Option<ForgeEvent>> {
        let &Reading { author, land, closed, lost, asked_by_app, asked_as_code_owners } = reading;
        let by_app = |actor: &Option<Actor>| actor.as_ref().is_some_and(Actor::is_bot);
        let (id, at, actor, actions) = match self {
            Self::RenamedTitleEvent { id, created_at, actor, current_title, .. } => {
                (id, created_at, actor, vec![LogAction::SetTitle { title: Some(current_title.clone()) }])
            }
            Self::BaseRefChangedEvent {
                id,
                created_at,
                actor,
                previous_ref_name: previous,
                current_ref_name: current,
            }
            | Self::AutomaticBaseChangeSucceededEvent {
                id,
                created_at,
                actor,
                old_base: previous,
                new_base: current,
            } => (
                id,
                created_at,
                actor,
                vec![
                    LogAction::RemoveParent { parent: previous.parse()? },
                    LogAction::AddParent { parent: current.parse()? },
                ],
            ),
            Self::ReviewRequestedEvent {
                id,
                created_at,
                actor,
                requested_reviewer: Some(Reviewer::User { login }),
            } if !by_app(actor) => {
                let actions = match asked_as_code_owners.contains(id.as_str()) {
                    true => Vec::new(),
                    false => vec![LogAction::AddOwner { owner: account(login) }],
                };
                (id, created_at, actor, actions)
            }
            Self::ReviewRequestRemovedEvent {
                id,
                created_at,
                actor,
                requested_reviewer: Some(Reviewer::User { login }),
            } if !by_app(actor) => (id, created_at, actor, vec![LogAction::RemoveOwner { owner: account(login) }]),
            Self::PullRequestReview { id, submitted_at: Some(submitted_at), author, state, commit } => {
                let reviewer = identity(author.as_ref());
                let mut actions = Vec::new();
                if !author.as_ref().is_some_and(|author| asked_by_app.contains(&author.login)) {
                    actions.push(LogAction::AddOwner { owner: reviewer.clone() });
                }
                match state {
                    ReviewState::Approved => {
                        let at = commit.as_ref().map(|commit| commit.oid).filter(|commit| !lost.contains(commit));
                        actions.extend(at.map(|revision| LogAction::MarkAll { reviewer: reviewer.clone(), revision }));
                        actions.push(LogAction::Endorse { endorser: reviewer });
                    }
                    ReviewState::ChangesRequested => actions.push(LogAction::Unendorse { endorser: reviewer }),
                    ReviewState::Other => return Ok(None),
                }
                (id, submitted_at, author, actions)
            }
            Self::ReviewDismissedEvent { id, created_at, actor, review: Some(review) } => {
                (id, created_at, actor, vec![LogAction::Unendorse { endorser: identity(review.author.as_ref()) }])
            }
            Self::ReadyForReviewEvent { id, created_at, actor } => {
                let endorse = author.map(|author| LogAction::Endorse { endorser: author.clone() });
                let reviewing = LogAction::SetReviewing { reviewing: reviewing(false) };
                (id, created_at, actor, endorse.into_iter().chain([reviewing]).collect())
            }
            Self::ConvertToDraftEvent { id, created_at, actor } => {
                let unendorse = author.map(|author| LogAction::Unendorse { endorser: author.clone() });
                let reviewing = LogAction::SetReviewing { reviewing: reviewing(true) };
                (id, created_at, actor, unendorse.into_iter().chain([reviewing]).collect())
            }
            Self::ReopenedEvent { id, created_at, actor } => (id, created_at, actor, vec![LogAction::Unarchive]),
            Self::MergedEvent { id, created_at, actor, .. } => {
                let tip = match land {
                    Some(LogAction::Land { revision, .. }) => Some(*revision),
                    _ => None,
                };
                let archive = LogAction::Archive { tip };
                (id, created_at, actor, land.cloned().into_iter().chain([archive]).collect())
            }
            Self::ClosedEvent { id, created_at, actor } => {
                let tip = closed.filter(|(closing, _)| closing == id).map(|(_, head)| head);
                (id, created_at, actor, vec![LogAction::Archive { tip }])
            }
            Self::AddedToMergeQueueEvent { id, created_at, actor } => (id, created_at, actor, vec![LogAction::Enqueue]),
            // A queue that merges a pull request removes it too, which the merge says better.
            Self::RemovedFromMergeQueueEvent { reason: Some(reason), .. } if reason == QUEUE_MERGED => return Ok(None),
            Self::RemovedFromMergeQueueEvent { id, created_at, actor, reason } => {
                (id, created_at, actor, vec![LogAction::Dequeue { reason: reason.clone() }])
            }
            Self::ReviewRequestedEvent { .. }
            | Self::ReviewRequestRemovedEvent { .. }
            | Self::PullRequestReview { .. }
            | Self::IssueComment { .. }
            | Self::ReviewDismissedEvent { .. }
            | Self::Other => return Ok(None),
        };
        events.next(id, at, actor.as_ref(), actions).map(Some)
    }
}

/// A pull request as listing finds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Updated {
    pub number: ForgeChangeId,
    pub open: bool,
    pub head_ref_name: String,
    /// Whether the head branch lives in a fork rather than beside the base.
    pub is_cross_repository: bool,
    /// When anything about the pull request last changed, its events included.
    pub at: TimestampS,
}

#[derive(Debug, Deserialize)]
struct Listed {
    number: ForgeChangeId,
    state: String,
    updated_at: String,
    head: ListedBranch,
    base: ListedBranch,
}

#[derive(Debug, Deserialize)]
struct ListedBranch {
    #[serde(rename = "ref")]
    name: String,
    /// `None` for a fork since deleted.
    repo: Option<ListedRepository>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct ListedRepository {
    id: u64,
}

#[derive(Debug, Deserialize)]
struct MergedCommit {
    sha: RevisionId,
}

/// What asking GitHub to merge a pull request came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Merged {
    /// It was merged, leaving this commit in its base branch.
    Commit(RevisionId),
    /// It joined its base branch's merge queue, which merges it once its checks pass there, or
    /// removes it.
    Queued,
}

/// The query answered by a [`Queueing`]; takes `owner`, `name` and `number`.
const QUEUEING_QUERY: &str = "query ($owner: String!, $name: String!, $number: Int!) { \
     repository(owner: $owner, name: $name) { pullRequest(number: $number) { id isMergeQueueEnabled } } }";

/// Takes `id` and `head`.
const ENQUEUE_MUTATION: &str = "mutation ($id: ID!, $head: GitObjectID!) { \
     enqueuePullRequest(input: { pullRequestId: $id, expectedHeadOid: $head }) { mergeQueueEntry { id } } }";

/// Whether a pull request merges through a queue.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Queueing {
    id: String,
    is_merge_queue_enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Enqueued {
    enqueue_pull_request: Option<IgnoredAny>,
}

#[derive(Debug, Deserialize)]
struct Compared {
    merge_base_commit: ComparedCommit,
}

#[derive(Debug, Deserialize)]
struct ComparedCommit {
    sha: RevisionId,
}

/// The context the review check is posted under, on the head of each pull request.
pub const REVIEW_CHECK: &str = "cabaret/review";

/// The query answered by an [`Open`]; takes `owner`, `name`, `context`, the status asked after,
/// and `after`, the cursor its page of pull requests follows.
pub const HEADS_QUERY: &str = include_str!("heads.graphql");

/// What a commit status says of its commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusState {
    Success,
    Pending,
    Failure,
    Error,
}

impl StatusState {
    fn name(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Pending => "pending",
            Self::Failure => "failure",
            Self::Error => "error",
        }
    }
}

/// A commit status as posted: a state, and a line saying why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitStatus {
    state: StatusState,
    description: String,
}

impl CommitStatus {
    /// The most characters GitHub takes as a status's description.
    const DESCRIPTION: usize = 140;

    /// `state` because of `description`, cut short where GitHub would refuse its length.
    pub fn new(state: StatusState, description: &str) -> Self {
        let description = match description.chars().count() > Self::DESCRIPTION {
            true => description.chars().take(Self::DESCRIPTION - 1).chain(['…']).collect(),
            false => description.to_owned(),
        };
        Self { state, description }
    }
}

/// How posting a commit status went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Posting {
    Posted,
    /// GitHub takes no more for now.
    RateLimited,
}

/// An open pull request's head, and what the review check last said of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    pub head_ref_name: String,
    /// Whether the head branch lives in a fork rather than beside the base.
    pub is_cross_repository: bool,
    pub is_draft: bool,
    pub commit: RevisionId,
    /// `None` when nothing has been posted on `commit`.
    pub status: Option<CommitStatus>,
}

/// A page of a repository's open pull requests.
#[derive(Debug, Deserialize)]
pub struct Open {
    repository: Option<OpenRepository>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenRepository {
    pull_requests: OpenPullRequests,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenPullRequests {
    page_info: PageInfo,
    nodes: Vec<OpenPullRequest>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenPullRequest {
    head_ref_name: String,
    is_cross_repository: bool,
    is_draft: bool,
    commits: HeadCommits,
}

/// The last of a pull request's commits, which is its head.
#[derive(Debug, Deserialize)]
struct HeadCommits {
    nodes: Vec<HeadCommitNode>,
}

#[derive(Debug, Deserialize)]
struct HeadCommitNode {
    commit: HeadCommit,
}

#[derive(Debug, Deserialize)]
struct HeadCommit {
    oid: RevisionId,
    status: Option<Statuses>,
}

#[derive(Debug, Deserialize)]
struct Statuses {
    context: Option<Posted>,
}

#[derive(Debug, Deserialize)]
struct Posted {
    state: String,
    description: Option<String>,
}

impl Posted {
    /// `None` for a state nothing here posts, which whatever is posted next replaces.
    fn status(self) -> Option<CommitStatus> {
        let state = match self.state.as_str() {
            "SUCCESS" => StatusState::Success,
            "PENDING" => StatusState::Pending,
            "FAILURE" => StatusState::Failure,
            "ERROR" => StatusState::Error,
            _ => return None,
        };
        Some(CommitStatus { state, description: self.description.unwrap_or_default() })
    }
}

impl Response<Open> {
    /// The heads of the page of open pull requests asked for, and where the next page is, unless
    /// GitHub answered with errors instead.
    pub fn heads(self) -> Result<(Vec<Head>, PageInfo)> {
        let page = self.found(|open| open.repository)?.pull_requests;
        let heads = page.nodes.into_iter().map(|pull_request| {
            let [head] = <[HeadCommitNode; 1]>::try_from(pull_request.commits.nodes)
                .map_err(|_| format!("GitHub gave no one head of {}", pull_request.head_ref_name))?;
            Ok(Head {
                head_ref_name: pull_request.head_ref_name,
                is_cross_repository: pull_request.is_cross_repository,
                is_draft: pull_request.is_draft,
                commit: head.commit.oid,
                status: head.commit.status.and_then(|statuses| statuses.context).and_then(Posted::status),
            })
        });
        Ok((heads.collect::<Result<_>>()?, page.page_info))
    }
}

const API: &str = "https://api.github.com";
const MEDIA_TYPE: &str = "application/vnd.github+json";

/// What has been read of a connection that GitHub serves a page at a time.
struct Page<Node> {
    nodes: Vec<Node>,
    /// Where the next page starts. Asking again from the end of the last page gives an empty one.
    after: Option<String>,
}

impl<Node> Default for Page<Node> {
    fn default() -> Self { Self { nodes: Vec::new(), after: None } }
}

impl<Node> Page<Node> {
    /// Take in a page, returning whether another follows it.
    fn take(&mut self, nodes: &mut Vec<Node>, info: &PageInfo) -> Result<bool> {
        self.nodes.append(nodes);
        if info.has_next_page && info.end_cursor.is_none() {
            Err("GitHub promised a next page without saying where it starts")?;
        }
        if let Some(cursor) = &info.end_cursor {
            self.after = Some(cursor.clone());
        }
        Ok(info.has_next_page)
    }
}

/// How many pull requests one page of a listing holds, the most GitHub allows.
const PER_PAGE: usize = 100;

/// A repository on GitHub, reached through its API.
pub struct GitHub {
    token: String,
    owner: String,
    name: String,
}

impl GitHub {
    /// The owner and name of the repository `url` fetches from; `None` when it is not GitHub's.
    pub fn repository(url: &str) -> Option<(&str, &str)> {
        let path = ["git@github.com:", "ssh://git@github.com/", "https://github.com/"]
            .iter()
            .find_map(|prefix| url.strip_prefix(prefix))?;
        let (owner, name) = path.strip_suffix('/').unwrap_or(path).split_once('/')?;
        let name = name.strip_suffix(".git").unwrap_or(name);
        (!owner.is_empty() && !name.is_empty() && !name.contains('/')).then_some((owner, name))
    }

    /// Reach `owner`'s repository `name` as whoever `GITHUB_TOKEN` authenticates, or else whoever
    /// `gh` is logged in as, or else whoever git pushes there as over HTTPS; `None` when none of
    /// them names anyone. Asked anew each time, as a GitHub App's tokens last an hour.
    pub fn connect(owner: &str, name: &str) -> Result<Option<Self>> {
        Ok(token()?.map(|token| Self { token, owner: owner.to_owned(), name: name.to_owned() }))
    }

    /// The pull requests changed at or after `since`, open or not; without `since`, those open now.
    pub fn updated(&self, since: Option<TimestampS>) -> Result<Vec<Updated>> {
        let state = match since {
            Some(_) => "all",
            None => "open",
        };
        let mut updated = Vec::new();
        for page in 1.. {
            let url = format!(
                "{API}/repos/{}/{}/pulls?state={state}&sort=updated&direction=desc&per_page={PER_PAGE}&page={page}",
                self.owner, self.name
            );
            let listed: Vec<Listed> = self.request("GET", &url, None)?;
            let full = listed.len() == PER_PAGE;
            for pull_request in listed {
                let at = time(&pull_request.updated_at)?;
                if since.is_some_and(|since| at < since) {
                    return Ok(updated);
                }
                updated.push(Updated {
                    number: pull_request.number,
                    open: pull_request.state == "open",
                    is_cross_repository: pull_request.head.repo != pull_request.base.repo,
                    head_ref_name: pull_request.head.name,
                    at,
                });
            }
            if !full {
                break;
            }
        }
        Ok(updated)
    }

    /// Pull request `number` with every page of its events.
    pub fn pull_request(&self, number: ForgeChangeId) -> Result<PullRequest> {
        let mut events = Page::default();
        loop {
            let variables = json!({
                "owner": self.owner,
                "name": self.name,
                "number": number,
                "after": events.after,
            });
            let mut pull_request = self.graphql::<Data>(TIMELINE_QUERY, &variables)?.pull_request()?;
            let more_events =
                events.take(&mut pull_request.timeline_items.nodes, &pull_request.timeline_items.page_info)?;
            if !more_events {
                pull_request.timeline_items.nodes = events.nodes;
                return Ok(pull_request);
            }
        }
    }

    /// The merge base of `onto` and `head`, as a merged pull request's land is measured from.
    pub fn merge_base(&self, onto: RevisionId, head: RevisionId) -> Result<RevisionId> {
        let url = format!("{API}/repos/{}/{}/compare/{onto}...{head}?per_page=1", self.owner, self.name);
        Ok(self.request::<Compared>("GET", &url, None)?.merge_base_commit.sha)
    }

    /// The number of the pull request whose head is the branch `head` of this repository: the
    /// open one, or unless only `open` will do, whichever changed most recently.
    pub fn find(&self, head: &str, open: bool) -> Result<Option<ForgeChangeId>> {
        let state = match open {
            true => "open",
            false => "all",
        };
        let head = Easy::new().url_encode(format!("{}:{head}", self.owner).as_bytes());
        let url = format!(
            "{API}/repos/{}/{}/pulls?head={head}&state={state}&sort=updated&direction=desc&per_page=1",
            self.owner, self.name
        );
        let listed: Vec<Listed> = self.request("GET", &url, None)?;
        Ok(listed.first().map(|pull_request| pull_request.number))
    }

    /// Open a pull request to merge the branch `head` into the branch `base`, its body `body`
    /// if given, returning its number.
    pub fn open(&self, head: &str, base: &str, title: &str, body: Option<&str>) -> Result<ForgeChangeId> {
        let url = format!("{API}/repos/{}/{}/pulls", self.owner, self.name);
        let mut fields = serde_json::Map::from_iter([
            ("head".to_owned(), json!(head)),
            ("base".to_owned(), json!(base)),
            ("title".to_owned(), json!(title)),
        ]);
        fields.extend(body.map(|body| ("body".to_owned(), json!(body))));
        let opened: Listed = self.request("POST", &url, Some(&serde_json::to_vec(&fields)?))?;
        Ok(opened.number)
    }

    /// Set pull request `number`'s title, base branch and body.
    pub fn edit(&self, number: ForgeChangeId, title: &str, base: &str, body: &str) -> Result<()> {
        self.patch(number, &json!({ "title": title, "base": base, "body": body }))
    }

    /// Close pull request `number` without merging it.
    pub fn close(&self, number: ForgeChangeId) -> Result<()> { self.patch(number, &json!({ "state": "closed" })) }

    /// Open pull request `number` again, which GitHub refuses once it is merged, and while its head
    /// branch is gone or has another pull request open into the same base.
    pub fn reopen(&self, number: ForgeChangeId) -> Result<()> { self.patch(number, &json!({ "state": "open" })) }

    fn patch(&self, number: ForgeChangeId, fields: &serde_json::Value) -> Result<()> {
        let url = format!("{API}/repos/{}/{}/pulls/{number}", self.owner, self.name);
        self.request::<IgnoredAny>("PATCH", &url, Some(&serde_json::to_vec(fields)?))?;
        Ok(())
    }

    /// Merge pull request `number` into its base branch by a merge commit with `title` over
    /// `message`. A base branch with a merge queue takes it only through the queue, which merges
    /// as it is configured to and words the commit itself. GitHub refuses unless the pull
    /// request's head is `head`, so nothing pushed since is merged unseen.
    // TODO-someday(joel): a repository that allows no merge commits refuses; it is to be asked
    // for a squash instead, and the caller told so.
    // TODO-someday(joel): a queue refuses a pull request whose required checks have yet to pass;
    // it is to be asked to merge once they do, as GitHub's auto-merge does.
    pub fn merge(&self, number: ForgeChangeId, head: RevisionId, title: &str, message: &str) -> Result<Merged> {
        let variables = json!({ "owner": self.owner, "name": self.name, "number": number });
        let queueing: Queueing = self.graphql::<Data<Queueing>>(QUEUEING_QUERY, &variables)?.pull_request()?;
        if queueing.is_merge_queue_enabled {
            let variables = json!({ "id": queueing.id, "head": head.to_string() });
            self.graphql::<Enqueued>(ENQUEUE_MUTATION, &variables)?.found(|enqueued| enqueued.enqueue_pull_request)?;
            return Ok(Merged::Queued);
        }
        let url = format!("{API}/repos/{}/{}/pulls/{number}/merge", self.owner, self.name);
        let fields = json!({
            "merge_method": "merge",
            "sha": head.to_string(),
            "commit_title": title,
            "commit_message": message,
        });
        Ok(Merged::Commit(self.request::<MergedCommit>("PUT", &url, Some(&serde_json::to_vec(&fields)?))?.sha))
    }

    /// The head of every open pull request, each with what the review check last said of it, the
    /// most recently changed first.
    pub fn heads(&self) -> Result<Vec<Head>> {
        let mut heads = Page::default();
        loop {
            let variables =
                json!({ "owner": self.owner, "name": self.name, "context": REVIEW_CHECK, "after": heads.after });
            let (mut page, info) = self.graphql::<Open>(HEADS_QUERY, &variables)?.heads()?;
            if !heads.take(&mut page, &info)? {
                return Ok(heads.nodes);
            }
        }
    }

    /// Have the review check say `status` of `commit`.
    pub fn post_review_check(&self, commit: RevisionId, status: &CommitStatus) -> Result<Posting> {
        let url = format!("{API}/repos/{}/{}/statuses/{commit}", self.owner, self.name);
        let fields =
            json!({ "context": REVIEW_CHECK, "state": status.state.name(), "description": status.description });
        let answer = send(Some(&self.token), MEDIA_TYPE, "POST", &url, Some(&serde_json::to_vec(&fields)?))?;
        if rate_limited(answer.status, &answer.body) {
            return Ok(Posting::RateLimited);
        }
        answer.read::<IgnoredAny>(&url)?;
        Ok(Posting::Posted)
    }

    /// What GitHub answers the GraphQL `query` given `variables`.
    fn graphql<D: DeserializeOwned>(&self, query: &str, variables: &serde_json::Value) -> Result<Response<D>> {
        let body = serde_json::to_vec(&json!({ "query": query, "variables": variables }))?;
        self.request("POST", &format!("{API}/graphql"), Some(&body))
    }

    /// What GitHub answers to `method` at `url`, sent with `body` if given.
    fn request<T: DeserializeOwned>(&self, method: &str, url: &str, body: Option<&[u8]>) -> Result<T> {
        request(Some(&self.token), MEDIA_TYPE, method, url, body)
    }
}

/// How long a request may go with nothing arriving, connecting included, before it fails: past
/// the ten seconds after which GitHub itself gives up on answering one.
const STALLED: Duration = Duration::from_secs(30);

/// What GitHub answered a request with, taken or refused.
struct Answer {
    status: u32,
    body: Vec<u8>,
}

impl Answer {
    /// What it holds, unless it refuses what was sent to `url`.
    fn read<T: DeserializeOwned>(&self, url: &str) -> Result<T> {
        if !(200..300).contains(&self.status) {
            let body = String::from_utf8_lossy(&self.body);
            Err(format!("GitHub answered {} at {url}: {}", self.status, body.trim_end()))?;
        }
        Ok(serde_json::from_slice(&self.body)?)
    }
}

/// Whether an answer of `status` and `body` refuses a request for coming after too many others.
/// GitHub also answers 403 to what is not permitted, and only its message tells the two apart.
pub fn rate_limited(status: u32, body: &[u8]) -> bool {
    status == 429 || status == 403 && String::from_utf8_lossy(body).contains("rate limit")
}

/// What GitHub answers to `method` at `url`, as [`send`] sends it, unless it refuses.
fn request<T: DeserializeOwned>(
    token: Option<&str>,
    accept: &str,
    method: &str,
    url: &str,
    body: Option<&[u8]>,
) -> Result<T> {
    send(token, accept, method, url, body)?.read(url)
}

/// Send `method` to `url`, with `body` if given, as whoever `token` authenticates and asking for
/// the media type `accept`.
fn send(token: Option<&str>, accept: &str, method: &str, url: &str, body: Option<&[u8]>) -> Result<Answer> {
    let mut headers = List::new();
    if let Some(token) = token {
        headers.append(&format!("Authorization: Bearer {token}"))?;
    }
    headers.append(&format!("Accept: {accept}"))?;
    if body.is_some() {
        headers.append("Content-Type: application/json")?;
    }
    // GitHub refuses requests that do not say what sent them.
    headers.append("User-Agent: cabaret")?;
    let mut easy = Easy::new();
    easy.url(url)?;
    easy.connect_timeout(STALLED)?;
    // Not a limit on the whole, which would fail a long answer that is still arriving.
    easy.low_speed_limit(1)?;
    easy.low_speed_time(STALLED)?;
    easy.http_headers(headers)?;
    if let Some(body) = body {
        easy.post_fields_copy(body)?;
    }
    easy.custom_request(method)?;
    let mut answer = Vec::new();
    {
        let mut transfer = easy.transfer();
        transfer.write_function(|data| {
            answer.extend_from_slice(data);
            Ok(data.len())
        })?;
        transfer.perform()?;
    }
    Ok(Answer { status: easy.response_code()?, body: answer })
}

/// An OAuth app registered with GitHub, through which someone proves which account is theirs.
#[derive(Debug, Clone)]
pub struct OAuthApp {
    client_id: String,
    client_secret: String,
    /// Where people sign in, and where the API is.
    site: String,
    api: String,
}

/// What GitHub answers a code with: it says a refused one with a success, as an `error`.
#[derive(Deserialize)]
struct Granted {
    access_token: Option<String>,
    error_description: Option<String>,
}

#[derive(Deserialize)]
struct User {
    login: String,
}

impl OAuthApp {
    pub fn new(client_id: String, client_secret: String) -> Self {
        Self::at(client_id, client_secret, "https://github.com".to_owned(), API.to_owned())
    }

    /// An app of a GitHub whose `site` and `api` are elsewhere than github.com's.
    pub fn at(client_id: String, client_secret: String, site: String, api: String) -> Self {
        Self { client_id, client_secret, site, api }
    }

    /// Where to send someone to sign in. GitHub sends them on to the app's callback URL with a
    /// `code` and this `state`, which is to be something only their browser was told. No scope
    /// is asked for: which account is theirs is all that is wanted.
    pub fn authorize_url(&self, state: &str) -> String {
        let encode = |text: &str| Easy::new().url_encode(text.as_bytes());
        format!("{}/login/oauth/authorize?client_id={}&state={}", self.site, encode(&self.client_id), encode(state))
    }

    /// Whoever GitHub granted `code` to, as importing writes them.
    pub fn identity(&self, code: &str) -> Result<Identity> {
        let fields = json!({ "client_id": self.client_id, "client_secret": self.client_secret, "code": code });
        let url = format!("{}/login/oauth/access_token", self.site);
        // Asked for anything else, this endpoint answers as a form.
        let granted: Granted = request(None, "application/json", "POST", &url, Some(&serde_json::to_vec(&fields)?))?;
        let Some(token) = granted.access_token else {
            Err(format!("GitHub refused the sign-in: {}", granted.error_description.unwrap_or_default()))?
        };
        let user: User =
            request(Some(&token), "application/vnd.github+json", "GET", &format!("{}/user", self.api), None)?;
        Ok(account(&user.login))
    }
}

fn token() -> Result<Option<String>> {
    if let Ok(token) = std::env::var("GITHUB_TOKEN")
        && !token.is_empty()
    {
        return Ok(Some(token));
    }
    match Command::new("gh").args(["auth", "token"]).output() {
        Ok(gh) if gh.status.success() => Ok(Some(String::from_utf8(gh.stdout)?.trim().to_owned())),
        _ => git_credential(),
    }
}

/// The password git's credential helpers hold for GitHub, which is a token, without asking anyone
/// for one they lack.
fn git_credential() -> Result<Option<String>> {
    let mut git = Command::new("git")
        .args(["credential", "fill"])
        .env("GIT_TERMINAL_PROMPT", "0")
        // Set but empty, so that no other askpass program is looked for.
        .env("GIT_ASKPASS", "")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    git.stdin.take().expect("stdin is piped").write_all(b"protocol=https\nhost=github.com\n\n")?;
    let filled = git.wait_with_output()?;
    if !filled.status.success() {
        return Ok(None);
    }
    Ok(String::from_utf8(filled.stdout)?.lines().find_map(|line| line.strip_prefix("password=")).map(str::to_owned))
}
