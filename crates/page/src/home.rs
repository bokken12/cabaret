//! The home page: the changes waiting on the viewer, the changes the viewer is waiting on, then
//! those checked out on this device, each with their ancestors, drawn as rail art with one row
//! per change and x-position for depth in the stack.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    num::NonZeroUsize,
    path::PathBuf,
    time::Duration,
};

use cabaret_types::{ChangeId, Identity, Result, RevisionId};

use crate::{
    page::NextStep,
    text::{Fold, Line, Segment, Tab, Tag, Target, Text, as_landed, name},
};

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

impl Urgency {
    /// What to say of it beside a change, where the change's status leaves it unsaid.
    pub fn note(self) -> Option<&'static str> {
        match self {
            Self::CatchUp => Some("not blocking"),
            Self::Sole => Some("only you"),
            Self::Chore | Self::Shared | Self::Broken | Self::Asked => None,
        }
    }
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
    /// Its next step is for its owners to fix its tip: that holds conflicts or broken obligations.
    pub blocked: bool,
    /// Parents that are themselves nodes of the same graph.
    pub parents: BTreeSet<HomeKey>,
}

/// A selection of changes and their ancestors, closed under `parents`.
pub struct HomeGraph {
    pub nodes: BTreeMap<HomeKey, HomeNode>,
}

/// A change of a [`HomeGraph`] with the changes stacked on it, for a frontend that nests them.
pub struct HomeTree<'a> {
    pub id: &'a HomeKey,
    pub node: &'a HomeNode,
    /// The parents it is not drawn under, for a change with several.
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

/// Labels sit a fixed gutter right of their node, leaving room for status glyphs and stepping
/// with depth; rails wider than the gutter push them aside.
const LABEL_GUTTER: usize = 4;

/// Titles longer than this are cut short, so that the column beside them stays in view.
const TITLE_WIDTH: usize = 48;

/// A graph of a [`Home`], each shown in its own section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

    /// A section's graph, or a muted line where it is empty.
    fn body(&self, section: HomeSection, graph: &HomeGraph) -> Result<Text> {
        match graph.nodes.is_empty() {
            true => Ok(Text::message(self.nothing(section))),
            false => Text::graph(graph),
        }
    }

    /// Its freshness as a muted line, after a blank one.
    fn footer(&self, page: &mut Text) {
        if let Some(freshness) = self.freshness() {
            page.lines.push(Line::default());
            page.append(Text::message(freshness));
        }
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

impl Text {
    /// Each graph under a heading that folds it away, with a muted line where one is empty.
    pub fn home(home: &Home) -> Result<Self> {
        let mut page = Self::default();
        for (i, (section, graph)) in home.sections().enumerate() {
            if i > 0 {
                page.lines.push(Line::default());
            }
            let body = home.body(section, graph)?;
            let line = |n: usize| u32::try_from(n).expect("a home page is short");
            let start = line(page.lines.len());
            page.folds.push(Fold { start, end: start + line(body.lines.len()) });
            page.lines.push(Line::default().push(Segment::tagged(section.heading(), Tag::Heading)));
            page.append(body);
        }
        home.footer(&mut page);
        Ok(page)
    }

    /// One graph of `home` under tabs leading to each section, counting the changes it is about.
    pub fn home_section(home: &Home, section: HomeSection) -> Result<Self> {
        let mut page = Self::strip(home.sections().map(|(tab, graph)| {
            let count = graph.count();
            Tab {
                text: format!("{} {count}", tab.heading().to_lowercase()),
                showing: tab == section,
                muted: count == 0,
                target: Target::Home { section: tab },
            }
        }));
        page.lines.push(Line::default());
        page.append(home.body(section, home.graph(section)?)?);
        home.footer(&mut page);
        Ok(page)
    }

    /// `○` marks the changes the graph is about, `◌` ancestors shown as context, and `»` a label
    /// that plumbing pushed right of its depth position. Each change is labelled by its title, or
    /// its id when untitled, and tagged apart when archived. What the graph says of the changes
    /// it is about stands in a column two spaces past the widest label. A row of a change as a land
    /// left it says so after its label.
    /// Connected components render one after another, each starting with a root on the left
    /// margin; every row leads to its change, and a change whose stack sits directly below it
    /// folds that stack away.
    pub fn graph(graph: &HomeGraph) -> Result<Self> {
        let depths = depths(graph)?;
        let mut rows = Vec::new();
        for component in components(graph, &ranked(graph, &depths)) {
            rows.extend(draw(graph, &component, &depths)?);
        }

        let labels: Vec<String> =
            rows.iter().map(|row| label(&row.id.change, graph.nodes[row.id].title.as_deref())).collect();
        let landed = |row: &Row| as_landed(row.id.land.map(|land| land.commit));
        let width = |row: &Row, label: &str| {
            row.art.chars().count() + usize::from(row.pushed) + label.chars().count() + landed(row).chars().count()
        };
        let column = rows.iter().zip(&labels).map(|(row, label)| width(row, label)).max().unwrap_or(0) + 2;

        let lines = rows
            .iter()
            .zip(labels)
            .map(|(row, label)| {
                let node = &graph.nodes[row.id];
                let mut line = Line::default().push(Segment::plain(&row.art));
                if row.pushed {
                    line = line.push(Segment::tagged("»", Tag::Muted));
                }
                let tag = match (node.archived, &node.detail) {
                    (true, _) => Tag::Archived,
                    (false, Some(_)) if node.blocked => Tag::Blocked,
                    (false, Some(_)) => Tag::ChangeId,
                    (false, None) => Tag::Muted,
                };
                let gap = column - width(row, &label);
                line = line.push(Segment::tagged(label, tag));
                if row.id.land.is_some() {
                    line = line.push(Segment::tagged(landed(row), Tag::Muted));
                }
                let detail = node.detail.as_ref().map_or_else(Vec::new, HomeDetail::segments);
                if !detail.is_empty() {
                    line = line.push(Segment::plain(" ".repeat(gap)));
                    line.segments.extend(detail);
                }
                line.leading_to(Target::Change {
                    change: row.id.change.clone(),
                    context: node.detail.is_none(),
                    land: row.id.land.map(|land| land.commit),
                })
            })
            .collect();
        Ok(Self { lines, folds: folds(graph, &rows), ..Self::default() })
    }
}

/// A change's name, cut to [`TITLE_WIDTH`] characters.
fn label(id: &ChangeId, title: Option<&str>) -> String {
    let name = name(id, title);
    match name.chars().count() > TITLE_WIDTH {
        true => name.chars().take(TITLE_WIDTH - 1).chain(['…']).collect(),
        false => name,
    }
}

impl HomeDetail {
    /// Its status, then its `CR`s where it has any, then how urgent it is where that needs saying.
    fn segments(&self) -> Vec<Segment> {
        let mut segments = self.status.as_ref().map_or_else(Vec::new, HomeStatus::segments);
        let noun = if self.crs == 1 { "CR" } else { "CRs" };
        let crs = (self.crs > 0).then(|| format!("{} {noun}", self.crs));
        let note = self.urgency.and_then(Urgency::note).map(str::to_owned);
        for said in crs.into_iter().chain(note) {
            if !segments.is_empty() {
                segments.push(Segment::tagged(" · ", Tag::Muted));
            }
            segments.push(Segment::tagged(said, Tag::Muted));
        }
        segments
    }
}

impl HomeStatus {
    fn segments(&self) -> Vec<Segment> {
        match self {
            Self::Review { files } => {
                let noun = if files.get() == 1 { "file" } else { "files" };
                vec![Segment::tagged(format!("{files} {noun}"), Tag::Muted)]
            }
            Self::Endorse => vec![Segment::tagged("endorse", Tag::Muted)],
            Self::FixCrs => vec![Segment::tagged("fix CRs", Tag::Muted)],
            Self::Owned { next_step: step } => {
                let mut segments = step.segments();
                if step.blocked() {
                    segments[0].tag = Some(Tag::Blocked);
                }
                segments
            }
            Self::Workspace { path, state } => {
                let mut segments = vec![Segment::tagged(path.display().to_string(), Tag::Muted)];
                let mark = match state {
                    WorkspaceState::Clean => None,
                    WorkspaceState::Uncommitted => Some(Segment::tagged("uncommitted", Tag::Modified)),
                    WorkspaceState::Missing => Some(Segment::tagged("missing", Tag::Blocked)),
                };
                segments.extend(mark.into_iter().flat_map(|mark| [Segment::plain(" "), mark]));
                segments
            }
        }
    }
}

/// A change folds exactly when its descendants sit contiguously after its own row and connect
/// to the graph only through it, hiding that block. Scattered descendants (which no single run
/// of lines could hide) and descendants shared with a change outside the block (which would
/// stay visible while its child vanished) leave it unfoldable. Such blocks nest or stay
/// disjoint: a block starting inside another belongs to a descendant, whose own descendants
/// the outer block already spans.
fn folds(graph: &HomeGraph, rows: &[Row]) -> Vec<Fold> {
    let row_of: BTreeMap<&HomeKey, usize> = rows.iter().enumerate().map(|(r, row)| (row.id, r)).collect();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); rows.len()];
    for (r, row) in rows.iter().enumerate() {
        for parent in &graph.nodes[row.id].parents {
            children[row_of[parent]].push(r);
        }
    }

    let mut folds = Vec::new();
    for start in 0..rows.len() {
        let mut descendant = vec![false; rows.len()];
        let mut frontier = children[start].clone();
        let mut count = 0;
        while let Some(r) = frontier.pop() {
            if !descendant[r] {
                descendant[r] = true;
                count += 1;
                frontier.extend(&children[r]);
            }
        }
        let end = start + count;
        let contiguous = count > 0 && (start + 1..=end).all(|r| descendant[r]);
        let only_through_start = |r: usize| {
            graph.nodes[rows[r].id].parents.iter().all(|parent| {
                let parent = row_of[parent];
                parent == start || descendant[parent]
            })
        };
        if contiguous && (start + 1..=end).all(only_through_start) {
            let line = |r: usize| u32::try_from(r).expect("a home page is short");
            folds.push(Fold { start: line(start), end: line(end) });
        }
    }
    folds
}

/// One drawn row: the rail art, padded so the id follows it directly, and whether plumbing
/// pushed the id off its depth position (drawn as `»` in the last column of `art`'s padding).
struct Row<'a> {
    art: String,
    pushed: bool,
    id: &'a HomeKey,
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

/// Changes grouped by connectivity over parent edges, the groups and the changes in each in the
/// order of `ranked`.
fn components<'a>(graph: &'a HomeGraph, ranked: &[&'a HomeKey]) -> Vec<Vec<&'a HomeKey>> {
    let mut neighbors: BTreeMap<&HomeKey, Vec<&HomeKey>> = BTreeMap::new();
    for (id, node) in &graph.nodes {
        neighbors.entry(id).or_default();
        for parent in &node.parents {
            neighbors.entry(id).or_default().push(parent);
            neighbors.entry(parent).or_default().push(id);
        }
    }

    let mut all = Vec::new();
    let mut seen = BTreeSet::new();
    for &start in ranked {
        if !seen.insert(start) {
            continue;
        }
        let mut component = BTreeSet::from([start]);
        let mut frontier = vec![start];
        while let Some(id) = frontier.pop() {
            for &next in &neighbors[id] {
                if seen.insert(next) {
                    component.insert(next);
                    frontier.push(next);
                }
            }
        }
        all.push(ranked.iter().copied().filter(|id| component.contains(id)).collect());
    }
    all
}

/// Parents-before-children order, following each stack depth-first so linear runs stay
/// contiguous. Siblings and roots keep the order of `component`.
fn order_rows<'a>(graph: &'a HomeGraph, component: &[&'a HomeKey]) -> Vec<&'a HomeKey> {
    let mut children: BTreeMap<&HomeKey, Vec<&HomeKey>> = BTreeMap::new();
    let mut pending: BTreeMap<&HomeKey, usize> = BTreeMap::new();
    for &id in component {
        let node = &graph.nodes[id];
        pending.insert(id, node.parents.len());
        for parent in &node.parents {
            children.entry(parent).or_default().push(id);
        }
    }

    let mut rows = Vec::new();
    let mut stack: Vec<&HomeKey> = component.iter().copied().filter(|id| pending[id] == 0).rev().collect();
    while let Some(id) = stack.pop() {
        rows.push(id);
        let mut ready = Vec::new();
        for &child in children.get(id).into_iter().flatten() {
            let parents = pending.get_mut(child).expect("children are in the component");
            *parents -= 1;
            if *parents == 0 {
                ready.push(child);
            }
        }
        stack.extend(ready.iter().rev());
    }
    assert_eq!(rows.len(), component.len(), "an acyclic component orders fully");
    rows
}

fn draw<'a>(
    graph: &'a HomeGraph,
    component: &[&'a HomeKey],
    depths: &BTreeMap<&HomeKey, usize>,
) -> Result<Vec<Row<'a>>> {
    let rows = order_rows(graph, component);
    let row_of: BTreeMap<&HomeKey, usize> = rows.iter().enumerate().map(|(r, &id)| (id, r)).collect();
    let cols: Vec<usize> = rows.iter().map(|&id| 2 * depths[id]).collect();

    let mut drawer = Drawer::new(rows.len());
    for (r, &id) in rows.iter().enumerate() {
        drawer.grid.set(r, cols[r], if graph.nodes[id].detail.is_some() { '○' } else { '◌' });
    }
    let mut last_child_row: BTreeMap<usize, usize> = BTreeMap::new();
    for (r, &id) in rows.iter().enumerate() {
        for parent in &graph.nodes[id].parents {
            last_child_row.insert(row_of[parent], r);
        }
    }
    for (r, &id) in rows.iter().enumerate() {
        let mut parents: Vec<usize> = graph.nodes[id].parents.iter().map(|parent| row_of[parent]).collect();
        parents.sort_unstable();
        for rp in parents {
            if !drawer.edge(rp, cols[rp], r, cols[r], last_child_row[&rp] == r) {
                return Err(format!("could not route a parent edge into {}", id.change).into());
            }
        }
    }

    Ok(rows
        .iter()
        .enumerate()
        .map(|(r, &id)| {
            let art: String = drawer.grid.cells[r].iter().collect();
            let art = art.trim_end();
            let home = cols[r] + LABEL_GUTTER;
            let start = home.max(art.chars().count() + 2);
            let pushed = start > home;
            Row { art: format!("{art:<width$}", width = if pushed { start - 1 } else { start }), pushed, id }
        })
        .collect())
}

struct Grid {
    cells: Vec<Vec<char>>,
}

impl Grid {
    fn get(&self, row: usize, col: usize) -> char { self.cells[row].get(col).copied().unwrap_or(' ') }

    fn set(&mut self, row: usize, col: usize, glyph: char) {
        let row = &mut self.cells[row];
        if row.len() <= col {
            row.resize(col + 1, ' ');
        }
        row[col] = glyph;
    }

    fn width(&self) -> usize { self.cells.iter().map(Vec::len).max().unwrap_or(0) }
}

type Writes = Vec<(usize, usize, char)>;

struct Drawer {
    grid: Grid,
    /// Lowest row each parent's own-column rail has reached, keyed by the parent's row.
    rail_bottom: BTreeMap<usize, usize>,
    /// Lanes descending into each child as (birth row, column), keyed by the child's row.
    lanes: BTreeMap<usize, Vec<(usize, usize)>>,
}

impl Drawer {
    fn new(rows: usize) -> Self {
        Self { grid: Grid { cells: vec![Vec::new(); rows] }, rail_bottom: BTreeMap::new(), lanes: BTreeMap::new() }
    }

    /// Draws the edge (rp, cp) → (rc, cc), preferring in order: a rail down the parent's own
    /// column, joining an existing lane into the same child, a short hop into the indentation
    /// shadow left of the parent (nothing new lands right of a node, so labels stay on the
    /// depth grid), dropping straight into the child's column, then any routable column further
    /// right, then further left.
    ///
    /// A lane hanging off a horizontal run (`┬`) belongs to that row's node: trace the run to
    /// its circle.
    ///
    /// Joining is offered only on the parent's last outgoing edge: a join's `┤` walls off the
    /// rest of the parent's row, which must stay routable while more edges remain.
    fn edge(&mut self, rp: usize, cp: usize, rc: usize, cc: usize, join_allowed: bool) -> bool {
        const LEFT_SLACK: usize = 2;
        assert!(rp < rc && cp < cc, "edges point down and right");
        if self.rail(rp, cp, rc, cc) || (join_allowed && self.join(rp, cp, rc)) {
            return true;
        }
        if self.scan_left(rp, cp, rc, cc, cp.saturating_sub(LEFT_SLACK)) || self.lane(rp, cp, rc, cc, cc) {
            return true;
        }
        let mut col = cp + 1;
        let limit = self.grid.width().max(cc) + 2;
        while col <= limit {
            if col != cc && self.lane(rp, cp, rc, cc, col) {
                return true;
            }
            if !passable(self.grid.get(rp, col)) {
                break;
            }
            col += 1;
        }
        self.scan_left(rp, cp, rc, cc, 0)
    }

    /// Try lanes leftward from the parent down to `floor`, stopping at impassable cells.
    fn scan_left(&mut self, rp: usize, cp: usize, rc: usize, cc: usize, floor: usize) -> bool {
        let mut col = cp;
        while col > floor {
            col -= 1;
            if self.lane(rp, cp, rc, cc, col) {
                return true;
            }
            if !passable(self.grid.get(rp, col)) {
                return false;
            }
        }
        false
    }

    /// A rail down the parent's own column, elbowing right into the child: the file-tree shape.
    fn rail(&mut self, rp: usize, cp: usize, rc: usize, cc: usize) -> bool {
        let owned_until = self.rail_bottom.get(&rp).copied().unwrap_or(rp);
        let mut writes = Vec::new();
        for row in rp + 1..rc {
            let current = self.grid.get(row, cp);
            let next = if row <= owned_until {
                // Extending our own rail past earlier children and foreign crossings.
                match current {
                    '│' | '├' | '┼' => current,
                    '╰' => '├',
                    _ => return false,
                }
            } else {
                match current {
                    ' ' => '│',
                    '─' => '┼',
                    _ => return false,
                }
            };
            writes.push((row, cp, next));
        }
        let elbow = match self.grid.get(rc, cp) {
            ' ' => '╰',
            '─' => '┴',
            _ => return false,
        };
        writes.push((rc, cp, elbow));
        let Some(run) = self.horizontal(rc, cp, cc) else { return false };
        writes.extend(run);
        self.apply(writes);
        self.rail_bottom.insert(rp, rc);
        true
    }

    /// A lane born on the parent's row descending column `col`, entering the child vertically
    /// (`col == cc`) or elbowing into it along the child's row.
    fn lane(&mut self, rp: usize, cp: usize, rc: usize, cc: usize, col: usize) -> bool {
        if col == cp {
            return false;
        }
        let birth = match self.grid.get(rp, col) {
            ' ' if col > cp => '╮',
            ' ' => '╭',
            '─' => '┬',
            _ => return false,
        };
        let mut writes = vec![(rp, col, birth)];
        let Some(run) = self.horizontal(rp, cp, col) else { return false };
        writes.extend(run);
        for row in rp + 1..rc {
            let next = match self.grid.get(row, col) {
                ' ' => '│',
                '─' => '┼',
                _ => return false,
            };
            writes.push((row, col, next));
        }
        if col != cc {
            let arrival = match self.grid.get(rc, col) {
                ' ' if col > cc => '╯',
                ' ' => '╰',
                '─' => '┴',
                _ => return false,
            };
            writes.push((rc, col, arrival));
            let Some(run) = self.horizontal(rc, col, cc) else { return false };
            writes.extend(run);
        }
        self.apply(writes);
        self.lanes.entry(rc).or_default().push((rp, col));
        true
    }

    /// Merge into an existing lane already descending into the same child. The lane must have
    /// been born above the joining row: a `│` in its column could otherwise be a stranger.
    fn join(&mut self, rp: usize, cp: usize, rc: usize) -> bool {
        for (born, col) in self.lanes.get(&rc).cloned().unwrap_or_default() {
            if born >= rp || col == cp || self.grid.get(rp, col) != '│' {
                continue;
            }
            let Some(run) = self.horizontal(rp, cp, col) else { continue };
            let mut writes = run;
            writes.push((rp, col, if col > cp { '┤' } else { '├' }));
            self.apply(writes);
            return true;
        }
        false
    }

    /// A horizontal run across the cells strictly between two columns. Runs exist only on node
    /// rows, and every corner glyph on a node's row belongs to that node's own plumbing (foreign
    /// edges cross a row only as verticals), so runs merge through corners: births become `┬`,
    /// arrivals and elbows become `┴`. Only three-way junctions and the node itself block.
    fn horizontal(&self, row: usize, a: usize, b: usize) -> Option<Writes> {
        let mut writes = Vec::new();
        for col in a.min(b) + 1..a.max(b) {
            let next = match self.grid.get(row, col) {
                ' ' | '─' => '─',
                '│' | '┼' => '┼',
                '╮' | '╭' | '┬' => '┬',
                '╰' | '╯' | '┴' => '┴',
                _ => return None,
            };
            writes.push((row, col, next));
        }
        Some(writes)
    }

    fn apply(&mut self, writes: Writes) {
        for (row, col, glyph) in writes {
            self.grid.set(row, col, glyph);
        }
    }
}

/// Whether a horizontal run can cross this cell; the free-column scans stop at anything else.
fn passable(cell: char) -> bool {
    matches!(cell, ' ' | '─' | '│' | '┼' | '╮' | '╭' | '┬' | '╰' | '╯' | '┴')
}
