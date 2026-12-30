//! The home page: the changes waiting on the viewer, the changes the viewer is waiting on, then
//! those checked out on this device, each with their ancestors.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    num::NonZeroUsize,
    path::PathBuf,
    time::Duration,
};

use cabaret_types::{ChangeId, Identity, Result, RevisionId};
use serde::Serialize;
use strum::{Display, EnumString};
use ts_rs::TS;

use crate::page::NextStep;

/// What a section says of a change it is about, in the column beside its title.
pub struct HomeDetail {
    /// Nothing for a change the viewer owns that never lands, or one there only for its `CR`s.
    pub status: Option<HomeStatus>,
    /// The `CR`s it adds that bring it to the section: in the inbox those asking the viewer, unless
    /// the status is to fix them; in the outbox those the viewer wrote for others to act on.
    pub crs: usize,
    /// How soon the viewer should act on it, in the inbox alone.
    pub urgency: Option<Urgency>,
}

/// How soon a change in the inbox wants the viewer, least first: by how much it holds others up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgency {
    /// Review no land waits for.
    CatchUp,
    /// The viewer's own to move along.
    Chore,
    /// A land waits for the viewer's review or endorsement, among others'.
    Shared,
    /// A land waits for the review or endorsement of the viewer alone.
    Sole,
    /// The viewer's to mend before others can build on it or review it; see [`NextStep::blocked`].
    Broken,
    /// Someone else's `CR` asks the viewer.
    Asked,
}

impl From<HomeStatus> for HomeDetail {
    fn from(status: HomeStatus) -> Self { Self { status: Some(status), crs: 0, urgency: None } }
}

pub enum HomeStatus {
    /// The files the viewer has left to review.
    Review { files: NonZeroUsize },
    /// The viewer owns it and has reviewed every file, leaving it for them to endorse.
    Endorse,
    /// It adds `CR`s for the viewer to fix.
    FixCrs,
    /// The viewer owns it: what is to be done next, which in the inbox is theirs to do.
    Owned { next_step: NextStep },
    /// Where its workspace is, and what is to be found there.
    Workspace { path: PathBuf, state: WorkspaceState },
}

#[derive(Debug, Clone, Copy, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceState {
    Clean,
    /// Holding changes not yet committed.
    Uncommitted,
    /// Its directory is gone, leaving it to be pruned.
    Missing,
}

/// What a row of a home graph is of: a change as it now is, or as a land since moved on from left
/// it. Ordered by change, as it now is first, then by when it landed.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct HomeKey {
    pub change: ChangeId,
    pub land: Option<HomeLand>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct HomeLand {
    /// Which of the change's lands it is, counting from its first.
    pub nth: usize,
    /// The commit that made it.
    pub commit: RevisionId,
}

impl From<ChangeId> for HomeKey {
    fn from(change: ChangeId) -> Self { Self { change, land: None } }
}

/// A change in a home graph: one the graph is about, or an open ancestor shown as context.
pub struct HomeNode {
    pub title: Option<String>,
    /// `None` for an ancestor shown as context.
    pub detail: Option<HomeDetail>,
    pub archived: bool,
    /// Parents that are themselves nodes of the same graph.
    pub parents: BTreeSet<HomeKey>,
}

/// A selection of changes and their ancestors, closed under `parents`.
pub struct HomeGraph {
    pub nodes: BTreeMap<HomeKey, HomeNode>,
}

/// A change of a [`HomeGraph`] with the changes stacked on it.
pub struct HomeTree<'a> {
    pub id: &'a HomeKey,
    pub node: &'a HomeNode,
    /// The parents it is not nested under, for a change with several.
    pub other_parents: Vec<&'a HomeKey>,
    pub children: Vec<HomeTree<'a>>,
}

impl HomeGraph {
    /// Every change once, each under the deepest of its parents, siblings and roots as
    /// `ranked` has them.
    pub fn forest(&self) -> Result<Vec<HomeTree<'_>>> {
        fn tree<'a>(
            graph: &'a HomeGraph,
            id: &'a HomeKey,
            children: &BTreeMap<&'a HomeKey, Vec<&'a HomeKey>>,
            under: Option<&HomeKey>,
        ) -> HomeTree<'a> {
            let node = &graph.nodes[id];
            HomeTree {
                id,
                node,
                other_parents: node.parents.iter().filter(|parent| Some(*parent) != under).collect(),
                children: children
                    .get(id)
                    .into_iter()
                    .flatten()
                    .map(|child| tree(graph, child, children, Some(id)))
                    .collect(),
            }
        }

        let depths = depths(self)?;
        let mut children: BTreeMap<&HomeKey, Vec<&HomeKey>> = BTreeMap::new();
        let mut roots = Vec::new();
        for id in ranked(self, &depths) {
            // The first by id of those equally deep.
            match self.nodes[id].parents.iter().rev().max_by_key(|parent| depths[parent]) {
                Some(parent) => children.entry(parent).or_default().push(id),
                None => roots.push(id),
            }
        }
        Ok(roots.into_iter().map(|id| tree(self, id, &children, None)).collect())
    }

    /// How many changes it is about, leaving out the ancestors shown as context.
    pub fn count(&self) -> usize { self.nodes.values().filter(|node| node.detail.is_some()).count() }
}

/// How long ago this device last synced with origin.
pub enum LastSync {
    Never,
    Ago(Duration),
}

/// What one viewer sees on this device: the changes whose next move is theirs, the changes of
/// theirs waiting on anyone, the changes checked out in its workspaces, and how fresh its view of
/// origin is. A change of theirs waiting on them is in both of the first two.
pub struct Home {
    pub viewer: Identity,
    /// `None` without an origin to sync with.
    pub last_sync: Option<LastSync>,
    pub inbox: HomeGraph,
    pub outbox: HomeGraph,
    // TODO-someday(joel): just showing workspaces on this device is insufficient for many real workflows. Consider
    // adding remote workspaces, SSH'd devices, cloud agents, or other?
    /// `None` where the device's workspaces are not the viewer's to see: they reach it as a
    /// server, not as their own.
    pub workspaces: Option<HomeGraph>,
}

/// A graph of a [`Home`], each shown in its own section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display, EnumString)]
#[strum(serialize_all = "lowercase")]
#[cfg_attr(feature = "napi", napi_derive::napi(string_enum = "lowercase"))]
pub enum HomeSection {
    Inbox,
    Outbox,
    Workspaces,
}

impl HomeSection {
    pub fn heading(self) -> &'static str {
        match self {
            Self::Inbox => "Inbox",
            Self::Outbox => "Outbox",
            Self::Workspaces => "Workspaces",
        }
    }
}

impl Home {
    /// The sections it has, each with its graph.
    pub fn sections(&self) -> impl Iterator<Item = (HomeSection, &HomeGraph)> {
        let workspaces = self.workspaces.as_ref().map(|graph| (HomeSection::Workspaces, graph));
        [(HomeSection::Inbox, &self.inbox), (HomeSection::Outbox, &self.outbox)].into_iter().chain(workspaces)
    }

    pub fn graph(&self, section: HomeSection) -> Result<&HomeGraph> {
        let (_, graph) = self
            .sections()
            .find(|(shown, _)| *shown == section)
            .ok_or_else(|| format!("home has no {} here", section.heading().to_lowercase()))?;
        Ok(graph)
    }

    /// What to say of a section with nothing in it.
    pub fn nothing(&self, section: HomeSection) -> String {
        match section {
            HomeSection::Inbox => format!("nothing waiting on {}", self.viewer),
            HomeSection::Outbox => format!("{} is waiting on nothing", self.viewer),
            HomeSection::Workspaces => "no changes checked out in a workspace".to_owned(),
        }
    }

    /// How stale it may be, where there is an origin to be behind.
    pub fn freshness(&self) -> Option<String> {
        self.last_sync.as_ref().map(|last_sync| match last_sync {
            LastSync::Never => "never synced with origin".to_owned(),
            LastSync::Ago(age) => format!("synced with origin {}", ago(*age)),
        })
    }
}

/// `age` in its largest whole unit, up to days.
pub fn ago(age: Duration) -> String {
    const UNITS: [(u64, &str); 3] = [(86400, "day"), (3600, "hour"), (60, "minute")];
    let seconds = age.as_secs();
    match UNITS.into_iter().find(|(unit, _)| seconds >= *unit) {
        Some((unit, name)) => {
            let count = seconds / unit;
            format!("{count} {name}{} ago", if count == 1 { "" } else { "s" })
        }
        None => "just now".to_owned(),
    }
}

/// Depth is the longest parent chain below a change; roots sit at depth 0.
fn depths(graph: &HomeGraph) -> Result<BTreeMap<&HomeKey, usize>> {
    fn visit<'a>(
        graph: &'a HomeGraph,
        id: &'a HomeKey,
        memo: &mut BTreeMap<&'a HomeKey, Option<usize>>,
    ) -> Result<usize> {
        if let Some(state) = memo.get(id) {
            return match state {
                Some(depth) => Ok(*depth),
                None => Err(format!("parent cycle involving {}", id.change).into()),
            };
        }
        memo.insert(id, None);
        let mut depth = 0;
        for parent in &graph.nodes[id].parents {
            depth = depth.max(visit(graph, parent, memo)? + 1);
        }
        memo.insert(id, Some(depth));
        Ok(depth)
    }

    let mut memo = BTreeMap::new();
    for id in graph.nodes.keys() {
        visit(graph, id, &mut memo)?;
    }
    Ok(memo.into_iter().map(|(id, depth)| (id, depth.expect("every visit completed"))).collect())
}

/// Every change, those whose stack holds the most urgent first, then by id. A stack goes by the most
/// urgent change in it, so that one is not lost below less urgent ancestors.
fn ranked<'a>(graph: &'a HomeGraph, depths: &BTreeMap<&'a HomeKey, usize>) -> Vec<&'a HomeKey> {
    let mut urgency: BTreeMap<&HomeKey, Option<Urgency>> =
        graph.nodes.iter().map(|(id, node)| (id, node.detail.as_ref().and_then(|detail| detail.urgency))).collect();
    let mut ids: Vec<&HomeKey> = graph.nodes.keys().collect();
    // Children come before their parents, so each is settled before it is passed down.
    ids.sort_by_key(|id| Reverse(depths[id]));
    for &id in &ids {
        let above = urgency[id];
        for parent in &graph.nodes[id].parents {
            let below = urgency.get_mut(parent).expect("graphs are closed under parents");
            *below = above.max(*below);
        }
    }
    ids.sort_by_key(|&id| (Reverse(urgency[id]), id));
    ids
}
