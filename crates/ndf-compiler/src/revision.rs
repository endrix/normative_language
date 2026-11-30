//! A project as it was at a Git revision (`ndf build --revision`).
//!
//! The project's files are read from the repository's objects, never from
//! its work tree: the subtree that holds the project at that commit is read
//! into a private index file and checked out into a temporary directory, so
//! the repository's own index, work tree and refs are left exactly as they
//! were, and uncommitted changes play no part. The directory is removed when
//! the [`RevisionTree`] is dropped.
//!
//! A graph dependency is read the same way, at the commit the revision's
//! `ndf.lock` pins, from the objects of the dependency's local checkout:
//! exact and clean by construction, wherever that checkout's HEAD is now. A
//! tool-only dependency is not read by a build, and an old revision has no
//! checkout of it to verify, so it is not checked. That makes a build at a
//! revision a non-release build.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

use crate::CompilerError;

/// A project's tree at a commit, checked out into a temporary directory.
pub struct RevisionTree {
    directory: TempDir,
    root: PathBuf,
    commit: String,
}

impl RevisionTree {
    /// The project root at the commit: where its `ndf.yaml` is.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The commit the revision names, 40 hexadecimal digits.
    pub fn commit(&self) -> &str {
        &self.commit
    }

    /// A directory beside the tree for anything else read at a commit.
    pub(crate) fn scratch(&self) -> &Path {
        self.directory.path()
    }
}

/// The project rooted at `root`, a directory in a Git work tree, as it was
/// at `revision` (anything `git rev-parse` names: a tag, a branch, a commit,
/// `HEAD~3`).
///
/// `NDF-REV-001` when `root` is not in a work tree or `revision` names no
/// commit of it; `NDF-REV-002` when the project had no `ndf.yaml` there then.
pub fn checkout_project(root: &Path, revision: &str) -> Result<RevisionTree, CompilerError> {
    let commit = resolve_commit(root, revision).ok_or_else(|| {
        contract(format!(
            "NDF-REV-001: not a revision of the repository that holds {}: {revision}",
            root.display()
        ))
    })?;
    let prefix = prefix(root)?;
    if !git(
        root,
        &["cat-file", "-e", &format!("{commit}:{prefix}ndf.yaml")],
    )?
    .status
    .success()
    {
        return Err(contract(format!(
            "NDF-REV-002: the project has no ndf.yaml at {revision} ({commit})"
        )));
    }
    let directory = tempfile::Builder::new()
        .prefix("ndf-revision-")
        .tempdir()
        .map_err(|source| CompilerError::Read {
            path: std::env::temp_dir(),
            source,
        })?;
    let tree = directory.path().join("tree");
    materialise(root, &commit, &tree, directory.path())?;
    Ok(RevisionTree {
        directory,
        root: tree,
        commit,
    })
}

/// Check out the subtree of `checkout` (a directory in a Git work tree) at
/// `commit` into `target`, through an index file in `scratch`.
///
/// `NDF-REV-003` when the repository does not have the commit: a dependency
/// checkout that was never fetched that far.
pub(crate) fn materialise(
    checkout: &Path,
    commit: &str,
    target: &Path,
    scratch: &Path,
) -> Result<(), CompilerError> {
    let Some(commit) = resolve_commit(checkout, commit) else {
        return Err(contract(format!(
            "NDF-REV-003: {} does not have commit {commit}; fetch it",
            checkout.display()
        )));
    };
    let prefix = prefix(checkout)?;
    // From the top of the work tree: below it, checkout-index writes only
    // the entries under the directory it runs in, and the index holds the
    // subtree's paths.
    let top = git(checkout, &["rev-parse", "--show-toplevel"])?;
    let top = PathBuf::from(String::from_utf8_lossy(&top.stdout).trim());
    let index = scratch.join(format!("index-{commit}"));
    let mut destination = target.to_string_lossy().into_owned();
    if !destination.ends_with('/') {
        destination.push('/');
    }
    for arguments in [
        vec!["read-tree".to_owned(), format!("{commit}:{prefix}")],
        vec![
            "checkout-index".to_owned(),
            "--all".to_owned(),
            format!("--prefix={destination}"),
        ],
    ] {
        let output = Command::new("git")
            .args(&arguments)
            .env("GIT_INDEX_FILE", &index)
            .current_dir(&top)
            .output()
            .map_err(|source| CompilerError::Read {
                path: checkout.to_path_buf(),
                source,
            })?;
        if !output.status.success() {
            return Err(contract(format!(
                "NDF-REV-001: git {} failed in {}: {}",
                arguments[0],
                checkout.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
    }
    // An empty project, or one whose files are all in submodules, writes
    // nothing: its root still exists.
    std::fs::create_dir_all(target).map_err(|source| CompilerError::Read {
        path: target.to_path_buf(),
        source,
    })
}

/// The commit `revision` names in the repository that holds `directory`.
fn resolve_commit(directory: &Path, revision: &str) -> Option<String> {
    let output = git(
        directory,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &format!("{revision}^{{commit}}"),
        ],
    )
    .ok()?;
    let commit = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (output.status.success() && commit.len() == 40).then_some(commit)
}

/// Where `directory` is in its work tree: `""` at the top, else `"a/b/"`.
fn prefix(directory: &Path) -> Result<String, CompilerError> {
    let output = git(directory, &["rev-parse", "--show-prefix"])?;
    if !output.status.success() {
        return Err(contract(format!(
            "NDF-REV-001: not in a Git work tree: {}",
            directory.display()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn git(directory: &Path, arguments: &[&str]) -> Result<Output, CompilerError> {
    Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .output()
        .map_err(|source| CompilerError::Read {
            path: directory.to_path_buf(),
            source,
        })
}

fn contract(message: String) -> CompilerError {
    CompilerError::Contract(message)
}
