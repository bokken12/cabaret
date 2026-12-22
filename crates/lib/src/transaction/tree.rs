use std::env;

use cabaret_types::{ChangedFile, Error, Pathspec, RepoPath, Result};
use gix::{
    Repository, Tree,
    config::tree::Core,
    merge::blob::builtin_driver::text::{Conflict, ConflictStyle},
};

/// The file-level changes from `from`, nothing for a root, to `to`, with renames detected and
/// restricted to those matching `pathspecs` on either side (all when empty), in path order.
pub(crate) fn changed_files(
    repo: &Repository,
    from: Option<&Tree<'_>>,
    to: &Tree<'_>,
    pathspecs: &[Pathspec],
) -> Result<Vec<ChangedFile>> {
    let mut search = pathspec_search(repo, pathspecs)?;
    let mut files = repo
        .diff_tree_to_tree(from, Some(to), None)?
        .into_iter()
        // rewrite tracking reports moved directories alongside the files within them
        .filter(|change| !change.entry_mode().is_tree())
        .map(ChangedFile::try_from)
        .collect::<Result<Vec<_>>>()?;
    files.retain(|file| file.paths().any(|path| search.is_included(path.as_bstr(), Some(false))));
    files.sort_by(|a, b| a.paths().last().cmp(&b.paths().last()));
    Ok(files)
}

/// A search for the paths `pathspecs` match, all when empty.
pub fn pathspec_search<'repo>(repo: &'repo Repository, pathspecs: &[Pathspec]) -> Result<gix::Pathspec<'repo>> {
    let search = |pathspecs: Vec<&Pathspec>| {
        gix::Pathspec::new(repo, false, pathspecs.iter().map(|spec| spec.0.to_bstring()), false, || {
            Err(gix::Error::from_error(gix::error::message("attribute pathspecs are not supported")))
        })
    };
    let all = search(pathspecs.iter().collect())?;
    // gix takes the `.` text of a pattern matching every path for a prefix every path must share,
    // so it matches none; the exclusions alone match the same paths.
    // TODO-someday(joel): drop once gix-pathspec's `common_prefix_len` skips nil patterns.
    if all.search().patterns().any(|pattern| pattern.is_nil() && !pattern.is_excluded()) {
        return Ok(search(pathspecs.iter().filter(|spec| spec.0.is_excluded()).collect())?);
    }
    Ok(all)
}

/// `repo` for merging in: with the merge drivers the user's git config defines, for `.gitattributes`
/// to name, but none of the rest that would shape a merge, such as a default driver, their own
/// attributes, or a diff algorithm. Merges are committed conflicts and all, so they should come out
/// the same whoever performs them.
// TODO-someday(joel): `info/attributes` and the system's attributes still apply, and the tree's own
// are read from the index of whichever workspace this runs in, not from what is merged.
pub fn merge_repo(repo: &Repository) -> Result<Repository> {
    let mut repo = repo.clone();
    let mut config = repo.config_snapshot_mut();
    let ids: Vec<_> = config
        .sections()
        .filter(|section| {
            let header = section.header();
            let named = |name: &str| header.name().eq_ignore_ascii_case(name.as_bytes());
            named("diff") || (named("merge") && header.subsection_name().is_none())
        })
        .map(|section| section.id())
        .collect();
    for id in ids {
        config.remove_section_by_id(id);
    }
    config.set_value(&Core::ATTRIBUTES_FILE, "/dev/null")?;
    config.commit()?;
    Ok(repo)
}

/// Options for merging trees in a [`merge_repo`].
pub fn merge_options(repo: &Repository) -> Result<gix::merge::tree::Options> {
    let mut options: gix::merge::plumbing::tree::Options = repo.tree_merge_options()?.into();
    options.blob_merge.text.conflict = diff3();
    // A driver's files are otherwise written in the workspace, whose watchers would see them.
    options.blob_merge_command_ctx.worktree_dir = None;
    options.blob_merge_command_ctx.git_dir = Some(env::temp_dir());
    Ok(options.into())
}

/// Conflicts kept in the file with default markers, in diff3 style to show what both sides
/// changed from. Diff3 rather than zealous diff3 keeps each side whole within the markers, so the
/// conflict's terms can be read back from the file.
pub fn diff3() -> Conflict {
    Conflict::Keep {
        style: ConflictStyle::Diff3,
        marker_size: Conflict::DEFAULT_MARKER_SIZE.try_into().expect("the default marker size is non-zero"),
    }
}

/// The text of the file at `path` in `tree`, or why it is not text; `None` when nothing is there.
pub(crate) fn text(tree: &Tree<'_>, path: &RepoPath) -> Result<Option<std::result::Result<String, Error>>> {
    let Some(entry) = tree.lookup_entry_by_path(path.as_ref())? else { return Ok(None) };
    let data = entry.object()?.try_into_blob()?.take_data();
    Ok(Some(String::from_utf8(data).map_err(Error::from)))
}
