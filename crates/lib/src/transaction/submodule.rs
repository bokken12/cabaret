//! Submodules as a workspace holds them: each a repository of its own, which is to be checked out
//! at the commit the workspace's tree records for it.
// TODO-someday(joel): each workspace clones its submodules afresh, as git has it; share one clone between them.

use std::{fs, process::Command};

use cabaret_types::Result;
use gix::{
    ObjectId, Repository,
    bstr::{BStr, BString},
};

/// The submodule of `repo` at `path`, or `None` when it is not initialised.
pub fn open(repo: &Repository, path: &BStr) -> Result<Option<Repository>> {
    let dir = repo.workdir().expect("workspaces have working directories").join(gix::path::from_bstr(path)?);
    match dir.join(".git").exists() {
        true => Ok(Some(gix::open(dir)?)),
        false => Ok(None),
    }
}

/// Whether git was interrupted between cloning the submodule at `path` and checking it out: it has
/// neither an index nor files, so nothing in it is anyone's work.
pub fn half_cloned(repo: &Repository, path: &BStr) -> Result<bool> {
    let Some(submodule) = open(repo, path)? else { return Ok(false) };
    let dir = submodule.workdir().expect("submodules have working directories");
    Ok(!submodule.index_path().exists() && dir.read_dir()?.count() == 1)
}

/// The commit checked out in the submodule at `path`, if someone moved it there from `recorded`.
/// One that `recorded` has moved on from is stale instead: taking that for a local change would
/// have the next commit undo a bump. Going back to an older commit thus takes a `git add`. Cloning
/// leaves one at its default branch until it is checked out, so where a half-cloned one is, is nobody's choice.
pub fn moved(repo: &Repository, path: &BStr, recorded: ObjectId) -> Result<Option<ObjectId>> {
    if half_cloned(repo, path)? {
        return Ok(None);
    }
    let Some(submodule) = open(repo, path)? else { return Ok(None) };
    let Some(head) = submodule.head()?.id().map(gix::Id::detach) else { return Ok(None) };
    let stale = match submodule.has_object(recorded) {
        true => submodule.merge_base(head, recorded)?.is_some_and(|base| base == head),
        // Never fetched, so nobody here chose to leave it.
        false => !unpublished(&submodule, [head])?,
    };
    Ok((!stale).then_some(head))
}

/// Whether `submodule` holds commits on HEAD or a branch that no remote is known to have.
pub fn has_unpublished(submodule: &Repository) -> Result<bool> {
    let mut tips: Vec<ObjectId> = submodule.head()?.id().map(gix::Id::detach).into_iter().collect();
    for branch in submodule.references()?.local_branches()? {
        tips.push(branch?.peel_to_commit()?.id);
    }
    unpublished(submodule, tips)
}

/// Whether any commit `tips` reach is one no remote is known to have.
fn unpublished(submodule: &Repository, tips: impl IntoIterator<Item = ObjectId>) -> Result<bool> {
    let mut published = Vec::new();
    for reference in submodule.references()?.remote_branches()? {
        published.push(reference?.peel_to_commit()?.id);
    }
    Ok(submodule.rev_walk(tips).with_hidden(published).all()?.next().transpose()?.is_some())
}

/// Remove the checkout at `path`, whose repository stays in the workspace's git dir. One with
/// local changes, or holding its repository itself, is left as an untracked directory.
pub fn remove(repo: &Repository, path: &BStr) -> Result<()> {
    let dir = repo.workdir().expect("workspaces have working directories").join(gix::path::from_bstr(path)?);
    let disposable = match open(repo, path)? {
        Some(submodule) => {
            dir.join(".git").is_file()
                && submodule.status(gix::progress::Discard)?.into_iter(None)?.next().transpose()?.is_none()
        }
        None => dir.read_dir()?.next().is_none(),
    };
    if disposable {
        fs::remove_dir_all(dir)?;
    }
    Ok(())
}

/// Check out the submodules at `paths` as the index records them, cloning or fetching as needed,
/// and over any local changes if `force`.
pub fn update(repo: &Repository, paths: &[BString], force: bool) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    // gix cannot update submodules yet.
    let mut command = Command::new("git");
    command.current_dir(repo.workdir().expect("workspaces have working directories"));
    command.args(["submodule", "--quiet", "update", "--init", "--recursive"]);
    if force {
        command.arg("--force");
    }
    command.arg("--");
    for path in paths {
        command.arg(gix::path::from_bstr(path)?.as_os_str());
    }
    let updated = command.output()?;
    if !updated.status.success() {
        Err(format!(
            "everything else is done, but updating submodules failed; retry with `git submodule update --init \
             --recursive`: {}",
            String::from_utf8_lossy(&updated.stderr).trim_end()
        ))?;
    }
    Ok(())
}
