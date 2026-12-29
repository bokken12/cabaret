use cabaret_types::{ChangedFile, Error, Pathspec, RepoPath, Result};
use gix::{
    Repository, Tree,
    bstr::{BStr, ByteSlice},
    merge::blob::builtin_driver::text::{Conflict, ConflictStyle},
    object::tree::Entry,
};

/// The file-level changes from `from`, nothing for a root, to `to`, with renames detected, in
/// path order.
pub(crate) fn changed_files(repo: &Repository, from: Option<&Tree<'_>>, to: &Tree<'_>) -> Result<Vec<ChangedFile>> {
    let mut files = repo
        .diff_tree_to_tree(from, Some(to), None)?
        .into_iter()
        // rewrite tracking reports moved directories alongside the files within them
        .filter(|change| !change.entry_mode().is_tree())
        .map(ChangedFile::try_from)
        .collect::<Result<Vec<_>>>()?;
    files.sort_by(|a, b| a.paths().last().cmp(&b.paths().last()));
    Ok(files)
}

/// Those of `files` matching `pathspecs` on either side, all when empty.
pub(crate) fn matching(
    repo: &Repository,
    mut files: Vec<ChangedFile>,
    pathspecs: &[Pathspec],
) -> Result<Vec<ChangedFile>> {
    let mut search = pathspec_search(repo, pathspecs)?;
    files.retain(|file| file.paths().any(|path| search.is_included(path.as_bstr(), Some(false))));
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

/// Conflicts kept in the file with default markers, in diff3 style to show what both sides
/// changed from. Diff3 rather than zealous diff3 keeps each side whole within the markers, so the
/// conflict's terms can be read back from the file.
pub fn diff3() -> Conflict {
    Conflict::Keep {
        style: ConflictStyle::Diff3,
        marker_size: Conflict::DEFAULT_MARKER_SIZE.try_into().expect("the default marker size is non-zero"),
    }
}

// CR-someday(joel): if we accumulate a lot of these functions, maybe wrap `Tree`?
/// What `tree` has at `path`; `None` when nothing is there. What is below a submodule is nothing of
/// this repository's, though gix's own lookup by path fails for want of the submodule's commit.
pub(crate) fn entry<'repo>(tree: &Tree<'repo>, path: &BStr) -> Result<Option<Entry<'repo>>> {
    let Some((directory, name)) = path.rsplit_once_str("/") else {
        return Ok(tree.find_entry(path.as_bytes()).map(|entry| entry.to_owned()));
    };
    match entry(tree, directory.as_bstr())? {
        Some(directory) if directory.mode().is_tree() => entry(&directory.object()?.into_tree(), name.as_bstr()),
        _ => Ok(None),
    }
}

/// The text of the file at `path` in `tree`, or why it is not text; `None` when nothing is there.
pub(crate) fn text(tree: &Tree<'_>, path: &RepoPath) -> Result<Option<std::result::Result<String, Error>>> {
    let Some(entry) = entry(tree, path.as_bstr())? else { return Ok(None) };
    let data = entry.object()?.try_into_blob()?.take_data();
    Ok(Some(String::from_utf8(data).map_err(Error::from)))
}
