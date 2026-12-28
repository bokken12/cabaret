use std::{collections::BTreeSet, io::Write};

use cabaret_lib::{
    Cabaret, ChangeAt, ChangeId, ChangeIdRef, Cr, CrKind, DiffView, Identity, Pathspec, Place, Result, Reviewing,
    RevisionId, name, safeguard::SafeguardKind,
};
use clap::{Subcommand, ValueHint};
use nonempty_collections::{IntoNonEmptyIterator, NEBTreeSet, NEVec, NonEmptyIterator};

use crate::{
    args::{change_completer, parse_revision, reviewing, revision_completer, safeguard_kind},
    diff::unified,
};

#[derive(Subcommand)]
pub enum OwnersCommand {
    /// Print each owner on a line of its own
    Show,
    Add {
        owner: Identity,
    },
    Remove {
        owner: Identity,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
    Set {
        owners: Vec<Identity>,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
}

#[derive(Subcommand)]
pub enum ParentsCommand {
    /// Print each parent's id on a line of its own
    Show,
    /// Insert a new change between this one and its parents
    Create {
        title: String,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
    Add {
        #[arg(add = change_completer())]
        parent: ChangeId,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
    Remove {
        #[arg(add = change_completer())]
        parent: ChangeId,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
    /// Replace the parents with these
    Set {
        #[arg(required = true, add = change_completer())]
        parents: Vec<ChangeId>,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
    /// Replace archived parents with their own and drop those already an ancestor of another
    Fix {
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
}

#[derive(Subcommand)]
pub enum ChangeCommand {
    Archive {
        #[arg(long, add = change_completer())]
        change: Option<ChangeId>,
        #[arg(long)]
        undo: bool,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
    Commit {
        #[arg(long, add = change_completer())]
        change: Option<ChangeId>,
        #[arg(value_hint = ValueHint::AnyPath)]
        pathspecs: Vec<Pathspec>,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
    /// Create a change, on the one checked out here unless told where. With `--revert`, it starts
    /// out undoing another.
    Create {
        /// Required but for a revert, which is otherwise titled for what it reverts.
        #[arg(required_unless_present = "revert")]
        title: Option<String>,
        /// The change's id, which names its branch, for when one is called for; generated otherwise.
        #[arg(long)]
        id: Option<ChangeId>,
        #[arg(long, add = change_completer())]
        parent: Vec<ChangeId>,
        #[arg(long, add = change_completer(), conflicts_with = "parent")]
        child: Option<ChangeId>,
        /// Undo what this change last landed, or all it has if it never landed. Unless told where, the
        /// new change goes on whatever has that work: what it landed into, or the unlanded change
        /// itself. Conflicts with other work there are left for you to resolve.
        #[arg(long, value_name = "CHANGE", add = change_completer())]
        revert: Option<ChangeId>,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
    /// Set the change's description, given or else read from stdin; blank clears it.
    Describe {
        #[arg(long, add = change_completer())]
        change: Option<ChangeId>,
        description: Option<String>,
    },
    /// List the files you have left to review, or show diffs of those matching the given pathspecs:
    /// each as the tip differs from the merge of the change's bases with the tip you last marked it reviewed at.
    Diff {
        #[arg(long, add = change_completer())]
        change: Option<ChangeId>,
        /// Show the change's whole diff from its bases, regardless of what you have reviewed.
        #[arg(long, conflicts_with = "workspace")]
        full: bool,
        /// Show what the change's workspace has on disk beyond its tip.
        #[arg(long, conflicts_with = "land")]
        workspace: bool,
        /// Read the change as the land that this commit made left it.
        #[arg(long, value_parser = parse_revision, add = revision_completer())]
        land: Option<RevisionId>,
        // TODO-someday(joel): cleverer repo-relative path completion
        #[arg(value_hint = ValueHint::AnyPath)]
        pathspecs: Vec<Pathspec>,
    },
    /// Drop the workspace's uncommitted changes at the given paths, back to the change's tip
    Discard {
        #[arg(long, add = change_completer())]
        change: Option<ChangeId>,
        #[arg(required = true, value_hint = ValueHint::AnyPath)]
        pathspecs: Vec<Pathspec>,
    },
    /// Approve the change as a whole, as every owner must before it lands. Unlike review, this
    /// holds however the change evolves after.
    Endorse {
        #[arg(long, add = change_completer())]
        change: Option<ChangeId>,
        #[arg(long)]
        undo: bool,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
    Land {
        #[arg(long, add = change_completer())]
        change: Option<ChangeId>,
        /// Say whether the change can land, and what refuses it if not, without landing it.
        #[arg(long)]
        dry_run: bool,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
    MakePermanent {
        #[arg(long, add = change_completer())]
        change: Option<ChangeId>,
        #[arg(long)]
        undo: bool,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
    /// Mark the files matching the given pathspecs as reviewed by you, among those left for you to review or
    /// marked by you before.
    Mark {
        #[arg(long, add = change_completer())]
        change: Option<ChangeId>,
        /// Revision reviewed up to; defaults to the change's tip.
        #[arg(long, value_parser = parse_revision, add = revision_completer())]
        tip: Option<RevisionId>,
        /// Mark the change as the land that this commit made left it.
        #[arg(long, value_parser = parse_revision, add = revision_completer())]
        land: Option<RevisionId>,
        // TODO-someday(joel): accept paths relative to the working directory
        #[arg(required = true, value_hint = ValueHint::AnyPath)]
        pathspecs: Vec<Pathspec>,
    },
    Owners {
        #[arg(long, global = true, add = change_completer())]
        change: Option<ChangeId>,
        #[command(subcommand)]
        command: OwnersCommand,
    },
    Parents {
        #[arg(long, global = true, add = change_completer())]
        change: Option<ChangeId>,
        #[command(subcommand)]
        command: ParentsCommand,
    },
    Rebase {
        #[arg(long, add = change_completer())]
        change: Option<ChangeId>,
        #[arg(add = change_completer())]
        onto: Option<ChangeId>,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
    /// Set who the change is up for review by.
    Reviewing {
        #[arg(long, add = change_completer())]
        change: Option<ChangeId>,
        #[arg(value_parser = reviewing())]
        reviewing: Reviewing,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
    Show {
        #[arg(long, add = change_completer())]
        change: Option<ChangeId>,
        /// Read the change as the land that this commit made left it.
        #[arg(long, value_parser = parse_revision, add = revision_completer())]
        land: Option<RevisionId>,
    },
    /// Put the change up for review by the next wider audience: owners from none, all from owners.
    Widen {
        #[arg(long, add = change_completer())]
        change: Option<ChangeId>,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
    /// Set the change's title; blank or omitted clears it.
    Title {
        #[arg(long, add = change_completer())]
        change: Option<ChangeId>,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
        title: Option<String>,
    },
    /// List the CRs the change adds, rather than moves, each as `path:line: text`: those to resolve
    /// within it. With `--soon` or `--someday`, list instead those put off, wherever in the
    /// repository the change has them. Only those asking you are listed: a `CR` or
    /// `CR(author)` asks the change's owners, a `CR(author for you@example.com)` asks you,
    /// and an `XCR(you@example.com)` asks you to confirm what was done about yours. A role in
    /// place of an email names everyone in it.
    Crs {
        #[arg(long, add = change_completer())]
        change: Option<ChangeId>,
        /// List those asking anyone.
        #[arg(long)]
        all: bool,
        /// List each `CR-soon` in the repository.
        #[arg(long)]
        soon: bool,
        /// List each `CR-someday` in the repository.
        #[arg(long)]
        someday: bool,
    },
}

impl ParentsCommand {
    fn run(self, cabaret: &Cabaret, change: &ChangeId) -> Result<()> {
        match self {
            ParentsCommand::Show => {
                for parent in &cabaret.snapshot(change)?.parents {
                    println!("{parent}");
                }
            }
            ParentsCommand::Create { title, allow } => {
                let id = ChangeId::generate();
                cabaret.create_parent(&id, &title, change, &cabaret.identity()?, &BTreeSet::from_iter(allow))?;
                println!("created {id} as parent of {change}");
            }
            ParentsCommand::Add { parent, allow } => {
                cabaret.add_parent(change, &parent, &BTreeSet::from_iter(allow))?;
            }
            ParentsCommand::Remove { parent, allow } => {
                cabaret.remove_parent(change, &parent, &BTreeSet::from_iter(allow))?;
            }
            ParentsCommand::Set { parents, allow } => {
                let parents = NEBTreeSet::try_from_set(parents.into_iter().collect()).expect("clap requires a parent");
                cabaret.set_parents(change, &parents, &BTreeSet::from_iter(allow))?;
            }
            ParentsCommand::Fix { allow } => cabaret.fix_parents(change, &BTreeSet::from_iter(allow))?,
        }
        Ok(())
    }
}

impl ChangeCommand {
    pub fn run(self, cabaret: &Cabaret) -> Result<()> {
        let or_current = |change: Option<ChangeId>| -> Result<ChangeId> {
            match change {
                Some(change) => Ok(change),
                None => Ok(cabaret.current_change()?.ok_or("no change is checked out here; pass --change")?),
            }
        };
        match self {
            ChangeCommand::Archive { change, undo, allow } => {
                let change = or_current(change)?;
                match undo {
                    false => {
                        cabaret.archive(&change, &BTreeSet::from_iter(allow))?;
                    }
                    true => {
                        cabaret.unarchive(&change, &BTreeSet::from_iter(allow))?;
                    }
                }
            }
            ChangeCommand::Commit { change, pathspecs, allow } => {
                let change = or_current(change)?;
                cabaret.commit(&change, &pathspecs, &BTreeSet::from_iter(allow))?;
                println!("committed to {change}");
            }
            ChangeCommand::Create { title, id, parent, child, revert, allow } => {
                let id = id.unwrap_or_else(ChangeId::generate);
                let allow = &BTreeSet::from_iter(allow);
                let parents = NEVec::try_from_vec(parent).map(|parents| parents.into_nonempty_iter().collect());
                let place = match (&child, &parents) {
                    (Some(_), Some(_)) => unreachable!("clap rejects --parent with --child"),
                    (Some(child), None) => Some(Place::Below(child)),
                    (None, Some(parents)) => Some(Place::On(parents)),
                    (None, None) => None,
                };
                match revert {
                    Some(reverted) => create_revert(cabaret, &id, title.as_deref(), &reverted, place, allow)?,
                    None => create(cabaret, &id, &title.expect("clap requires a title"), place, allow)?,
                }
            }
            ChangeCommand::Describe { change, description } => {
                let text = match description {
                    Some(text) => text,
                    None => std::io::read_to_string(std::io::stdin())?,
                };
                cabaret.set_description(&or_current(change)?, Some(text).filter(|text| !text.trim().is_empty()))?;
            }
            ChangeCommand::Diff { change, full, workspace, land, pathspecs } => {
                let view = match (full, workspace) {
                    (false, false) => DiffView::Review,
                    (true, false) => DiffView::Diff,
                    (false, true) => DiffView::Workspace,
                    (true, true) => unreachable!("clap rejects --full with --workspace"),
                };
                diff(cabaret, ChangeAt { change: &or_current(change)?, land }, view, &pathspecs)?;
            }
            ChangeCommand::Discard { change, pathspecs } => {
                let change = or_current(change)?;
                cabaret.discard(&change, &pathspecs)?;
                println!("discarded from {change}");
            }
            ChangeCommand::Endorse { change, undo, allow } => {
                endorse(cabaret, &or_current(change)?, undo, &BTreeSet::from_iter(allow))?;
            }
            ChangeCommand::Land { change, dry_run: true, allow } => {
                let change = or_current(change)?;
                let parent = cabaret.land_dry_run(&change, &BTreeSet::from_iter(allow))?;
                println!("{change} can land into {parent}");
            }
            ChangeCommand::Land { change, dry_run: false, allow } => {
                let change = or_current(change)?;
                println!("{}", cabaret.land(&change, &BTreeSet::from_iter(allow))?.report(&change));
            }
            ChangeCommand::MakePermanent { change, undo, allow } => {
                let change = or_current(change)?;
                cabaret.set_permanent(&change, !undo, &BTreeSet::from_iter(allow))?;
            }
            ChangeCommand::Mark { change, tip, land, pathspecs } => {
                let change = or_current(change)?;
                let files = cabaret.mark(ChangeAt { change: &change, land }, &pathspecs, tip)?;
                println!("marked {} of {change}'s files reviewed:", files.len());
                for file in &files {
                    println!("  {file}");
                }
            }
            ChangeCommand::Owners { change, command } => {
                let change = &or_current(change)?;
                match command {
                    OwnersCommand::Show => {
                        for owner in &cabaret.snapshot(change)?.owners {
                            println!("{owner}");
                        }
                    }
                    OwnersCommand::Add { owner } => cabaret.add_owner(change, &owner)?,
                    OwnersCommand::Remove { owner, allow } => {
                        cabaret.remove_owner(change, &owner, &BTreeSet::from_iter(allow))?;
                    }
                    OwnersCommand::Set { owners, allow } => {
                        cabaret.set_owners(change, &owners.into_iter().collect(), &BTreeSet::from_iter(allow))?;
                    }
                }
            }
            ChangeCommand::Parents { change, command } => command.run(cabaret, &or_current(change)?)?,
            ChangeCommand::Rebase { change, onto, allow } => {
                rebase(cabaret, &or_current(change)?, onto.as_deref(), &BTreeSet::from_iter(allow))?;
            }
            ChangeCommand::Reviewing { change, reviewing, allow } => {
                let change = or_current(change)?;
                cabaret.set_reviewing(&change, reviewing, &BTreeSet::from_iter(allow))?;
                println!("{change} reviewing: {reviewing}");
            }
            ChangeCommand::Widen { change, allow } => {
                let change = or_current(change)?;
                let reviewing = cabaret.widen_reviewing(&change, &BTreeSet::from_iter(allow))?;
                println!("{change} reviewing: {reviewing}");
            }
            ChangeCommand::Show { change, land } => {
                print!("{}", cabaret.show_text(ChangeAt { change: &or_current(change)?, land })?);
            }
            ChangeCommand::Title { change, allow, title } => {
                let title = title.filter(|title| !title.trim().is_empty());
                cabaret.set_title(&or_current(change)?, title, &BTreeSet::from_iter(allow))?;
            }
            ChangeCommand::Crs { change, all, soon, someday } => {
                crs(cabaret, &or_current(change)?, all, soon, someday)?;
            }
        }

        Ok(())
    }
}

fn create(
    cabaret: &Cabaret,
    id: &ChangeId,
    title: &str,
    place: Option<Place<'_>>,
    allow: &BTreeSet<SafeguardKind>,
) -> Result<()> {
    let owner = &cabaret.identity()?;
    match place {
        Some(Place::Below(child)) => {
            cabaret.create_parent(id, title, child, owner, allow)?;
            println!("created {id} as parent of {child}");
        }
        Some(Place::On(parents)) => {
            cabaret.create(id, title, parents, owner, allow)?;
            // TODO(joel): informative message
            println!("created {id}");
        }
        None => {
            let parent = cabaret.current_change()?.ok_or("no change is checked out here; pass --parent")?;
            cabaret.create(id, title, &NEBTreeSet::new(parent.clone()), owner, allow)?;
            println!("created {id} with parent {parent}");
        }
    }
    Ok(())
}

fn create_revert(
    cabaret: &Cabaret,
    id: &ChangeId,
    title: Option<&str>,
    reverted: &ChangeIdRef,
    place: Option<Place<'_>>,
    allow: &BTreeSet<SafeguardKind>,
) -> Result<()> {
    let words = |ids: Vec<String>| ids.join(", ");
    let conflicts = cabaret.create_revert(id, title, reverted, place, &cabaret.identity()?, allow)?;
    let parents = words(cabaret.snapshot(id)?.parents.iter().map(ToString::to_string).collect());
    println!("created {id} on {parents}, reverting {reverted}");
    if !conflicts.is_empty() {
        println!("conflicts in {}", words(conflicts.iter().map(ToString::to_string).collect()));
    }
    Ok(())
}

/// The files `at`'s `view` touches, or with pathspecs the diffs of those matching: reading
/// every diff at once is rarely wanted, so it takes asking for.
fn diff(cabaret: &Cabaret, at: ChangeAt<'_>, view: DiffView, pathspecs: &[Pathspec]) -> Result<()> {
    match pathspecs.is_empty() {
        true => print!("{}", cabaret.files_text(at, view, pathspecs)?),
        false => {
            let diff = cabaret.view_diff(at, view, pathspecs)?;
            let mut out = std::io::stdout().lock();
            let kind = view.kind();
            let name = name(at.change, cabaret.title(at)?.as_deref());
            writeln!(out, "{name} · {kind} files at {}\n", diff.tip)?;
            if diff.files.is_empty() {
                writeln!(out, "no {kind} files")?;
            }
            for file in &diff.files {
                let (before, after) = cabaret.sides(file)?;
                out.write_all(&unified(&file.file, before.as_ref(), after.as_ref()))?;
            }
        }
    }
    Ok(())
}

fn endorse(cabaret: &Cabaret, change: &ChangeIdRef, undo: bool, allow: &BTreeSet<SafeguardKind>) -> Result<()> {
    match undo {
        false => {
            cabaret.endorse(change, allow)?;
            println!("endorsed {change}");
        }
        true => {
            cabaret.unendorse(change)?;
            println!("withdrew endorsement of {change}");
        }
    }
    Ok(())
}

fn crs(cabaret: &Cabaret, change: &ChangeIdRef, all: bool, soon: bool, someday: bool) -> Result<()> {
    // Those put off outlive the change that adds them, so they are looked for everywhere.
    let mut crs = match soon || someday {
        false => cabaret.added_crs(change)?,
        true => cabaret.tree_crs(change)?,
    };
    crs.retain(|cr| match cr.kind {
        CrKind::Now => !(soon || someday),
        CrKind::Soon => soon,
        CrKind::Someday => someday,
    });
    if !all {
        let you = cabaret.identity()?;
        let owners = cabaret.snapshot(change)?.owners;
        crs.retain(|cr| cr.asks(&you, &owners));
    }
    if crs.is_empty() {
        match all {
            true => println!("no CRs in {change}"),
            false => println!("no CRs asking you in {change}"),
        }
    }
    for Cr { path, line, text, .. } in crs {
        println!("{path}:{line}: {text}");
    }
    Ok(())
}

fn rebase(
    cabaret: &Cabaret,
    change: &ChangeId,
    onto: Option<&ChangeIdRef>,
    allow: &BTreeSet<SafeguardKind>,
) -> Result<()> {
    let words = |ids: Vec<String>| ids.join(", ");
    let rebase = cabaret.rebase(change, onto, allow)?;
    match rebase.merged.is_empty() {
        true => println!("{change} is already up to date"),
        false => println!("rebased {change} onto {}", words(rebase.merged.iter().map(ToString::to_string).collect())),
    }
    if !rebase.conflicts.is_empty() {
        println!("conflicts in {}", words(rebase.conflicts.iter().map(ToString::to_string).collect()));
    }
    if !rebase.remaining.is_empty() {
        let remaining = words(rebase.remaining.iter().map(ToString::to_string).collect());
        println!("resolve them and rebase again to continue onto {remaining}");
    }
    Ok(())
}
