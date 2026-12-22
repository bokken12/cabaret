//! Merging trees. Merges are committed, conflicts and all, so they must come out the same no matter
//! whose clone performs them: everything they depend on is in what is merged, and nothing in the
//! user's git config, attributes files, or workspace.

use std::{collections::BTreeSet, env, iter, path::PathBuf};

use cabaret_types::{MergeDriver, RepoPath, Result, RevisionId};
use gix::{
    ObjectId, Repository, Tree,
    attrs::{Search, search::MetadataCollection},
    bstr::{BStr, BString, ByteSlice},
    glob::pattern::Case,
    merge::{
        blob::{Platform, builtin_driver::text::Labels, pipeline::WorktreeRoots},
        plumbing::{
            self,
            submodule::Query,
            tree::{Context, Outcome, TreatAsUnresolved},
        },
    },
    prelude::Write,
    worktree::{
        Stack,
        stack::{
            State,
            state::{Attributes, attributes::Source},
        },
    },
};

use super::{
    mergiraf,
    tree::{diff3, shared_config},
};

/// The tree a merge made, and the files it left conflicted.
pub struct Merged {
    pub tree: ObjectId,
    pub conflicts: BTreeSet<RepoPath>,
}

/// Merge the revision `theirs` into `ours`.
pub fn commits(repo: &Repository, ours: RevisionId, theirs: RevisionId, labels: Labels<'_>) -> Result<Merged> {
    let (our_tree, their_tree) = (repo.find_commit(ours)?.tree()?, repo.find_commit(theirs)?.tree()?);
    merge(repo, &our_tree, &their_tree, |repo, blobs, options| {
        let commit_graph = repo.commit_graph_if_enabled()?;
        let options = plumbing::commit::Options {
            allow_missing_merge_base: false,
            tree_merge: options,
            use_first_merge_base: false,
        };
        let merged = plumbing::commit(
            ours.0,
            theirs.0,
            labels,
            &mut repo.revision_graph(commit_graph.as_ref()),
            &mut repo.diff_resource_cache_for_tree_diff()?,
            blobs,
            repo,
            &mut |id| id.to_string(),
            Context { submodule: Some(&mut |path, query| submodule_history(repo, path, query)) },
            options,
        )?;
        Ok(merged.tree_merge)
    })
}

/// Merge the tree `theirs` into `ours`, given the tree both were made from.
pub fn trees(
    repo: &Repository,
    base: ObjectId,
    ours: &Tree<'_>,
    theirs: &Tree<'_>,
    labels: Labels<'_>,
) -> Result<Merged> {
    merge(repo, ours, theirs, |repo, blobs, options| {
        Ok(plumbing::tree(
            &base,
            &ours.id,
            &theirs.id,
            labels,
            repo,
            |blob| repo.write_buf(gix::object::Kind::Blob, blob),
            &mut gix::diff::tree::State::default(),
            &mut repo.diff_resource_cache_for_tree_diff()?,
            blobs,
            Context { submodule: Some(&mut |path, query| submodule_history(repo, path, query)) },
            options,
        )?)
    })
}

/// Merge with `merge`, using the config and attributes of `theirs`: what a change's parent has
/// settled on applies as the change takes the parent in, and to its review alike.
fn merge(
    repo: &Repository,
    ours: &Tree<'_>,
    theirs: &Tree<'_>,
    merge: impl for<'a> FnOnce(&'a Repository, &mut Platform, plumbing::tree::Options) -> Result<Outcome<'a>>,
) -> Result<Merged> {
    let driver = shared_config(theirs)?.merge_driver;
    let repo = configured(repo, &driver)?;
    let mut blobs = repo.merge_resource_cache(WorktreeRoots::default())?;
    blobs.attr_stack = attributes(&repo, ours, theirs)?;

    let mut options: plumbing::tree::Options = repo.tree_merge_options()?.into();
    options.blob_merge.text.conflict = diff3();
    // Where a driver's files are written: by default the workspace, whose watchers would see them.
    options.blob_merge_command_ctx.worktree_dir = None;
    options.blob_merge_command_ctx.git_dir = Some(env::temp_dir());

    let mut outcome = match (merge(&repo, &mut blobs, options), driver) {
        // Checked only once it fails, as most merges have no file for the driver.
        (Err(error), MergeDriver::Mergiraf(version)) => return mergiraf::check(version).and(Err(error)),
        (outcome, _) => outcome?,
    };
    let conflicts = outcome
        .conflicts
        .iter()
        .filter(|conflict| conflict.is_unresolved(TreatAsUnresolved::default()))
        .flat_map(|conflict| [&conflict.ours, &conflict.theirs])
        .map(|change| RepoPath::from_bytes(change.location()))
        .collect::<Result<_>>()?;
    let tree = outcome.tree.write(|tree| repo.write_object(tree).map(gix::Id::detach))?;
    Ok(Merged { tree, conflicts })
}

/// `repo` with `driver` for its merge driver, and none of the git config that would choose another,
/// renames, or diff algorithm.
fn configured(repo: &Repository, driver: &MergeDriver) -> Result<Repository> {
    let mut repo = repo.clone();
    let mut config = repo.config_snapshot_mut();
    let ids: Vec<_> = config
        .sections()
        .filter(|section| {
            ["merge", "diff"].iter().any(|name| section.header().name().eq_ignore_ascii_case(name.as_bytes()))
        })
        .map(|section| section.id())
        .collect();
    for id in ids {
        config.remove_section_by_id(id);
    }
    if let MergeDriver::Mergiraf(version) = driver {
        config.set_raw_value("merge.default", "mergiraf")?;
        config.set_raw_value("merge.mergiraf.driver", mergiraf::command(*version).as_str())?;
    }
    config.commit()?;
    Ok(repo)
}

/// The attributes `theirs` gives the files merging it into `ours` may have to merge, all of which
/// differ between the two. Only their directories are searched, not the whole of a large tree.
fn attributes(repo: &Repository, ours: &Tree<'_>, theirs: &Tree<'_>) -> Result<Stack> {
    let mut directories = BTreeSet::from([BString::default()]);
    for change in repo.diff_tree_to_tree(ours, theirs, gix::diff::Options::default())? {
        let mut path = change.location();
        while let Some(end) = path.rfind_byte(b'/') {
            path = &path[..end];
            if !directories.insert(path.to_owned()) {
                break;
            }
        }
    }
    let mut files = Vec::new();
    for mut path in directories {
        if !path.is_empty() {
            path.push(b'/');
        }
        path.extend_from_slice(b".gitattributes");
        if let Some(entry) = theirs.lookup_entry_by_path(gix::path::from_bstr(path.as_bstr())?)?
            && entry.mode().is_blob()
        {
            files.push((path, entry.object_id()));
        }
    }
    // Looked up by binary search.
    files.sort();

    let mut collection = MetadataCollection::default();
    let builtin = Search::new_globals(iter::empty::<PathBuf>(), &mut Vec::new(), &mut collection)?;
    let state = State::AttributesStack(Attributes::new(builtin, None, Source::IdMapping, collection));
    // The root is only to resolve paths against; nothing is read from disk.
    Ok(Stack::new(repo.git_dir(), state, Case::Sensitive, Vec::new(), files))
}

/// Answer `query` about the submodule at `path`, so that bumps of it, one ahead of the other, merge.
fn submodule_history(repo: &Repository, path: &BStr, query: Query<'_>) -> gix::Result<Option<bool>> {
    let Some(submodule) = submodule(repo, path)? else { return Ok(None) };
    Ok(Some(match query {
        Query::CommitsAvailable(commits) => commits.iter().all(|commit| submodule.has_object(commit)),
        Query::IsAncestor { ancestor, descendant } => submodule.is_ancestor(ancestor, descendant)?,
    }))
}

fn submodule(repo: &Repository, path: &BStr) -> gix::Result<Option<Repository>> {
    for submodule in repo.submodules()?.into_iter().flatten() {
        if submodule.path()?.as_bstr() == path {
            return submodule.open();
        }
    }
    Ok(None)
}
