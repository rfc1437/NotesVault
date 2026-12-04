//! What is read of a repository with libgit2. All of it runs on the worker's thread
//! (`crate::work`), and gives plain data of the core (`notes_core::git`).
use git2::{ErrorCode, Repository};
use notes_core::git::{Problem, Repo, State};
use notes_core::vaults::real;
use std::path::Path;

/// How the repository of the vault in `folder` stands.
pub(crate) fn state(folder: &Path) -> State {
    read(folder).unwrap_or_else(|e| State::Failed(Problem::Other(e.message().to_string())))
}

fn read(folder: &Path) -> Result<State, git2::Error> {
    // (the vault may be a folder of a larger repository: looked for upwards)
    let repo = match Repository::discover(folder) {
        Ok(repo) => repo,
        Err(e) if e.code() == ErrorCode::NotFound => return Ok(State::NoRepo),
        Err(e) => return Err(e),
    };
    // a repository without files of its own (a bare one) holds no vault
    let Some(root) = repo.workdir().and_then(real) else { return Ok(State::NoRepo) };
    let Some(prefix) = real(folder).and_then(|f| f.strip_prefix(&root).map(Path::to_path_buf).ok()) else { return Ok(State::NoRepo) };
    // (`HEAD` names a branch also where that has no commit yet, which `Repository::head` refuses)
    let head = repo.find_reference("HEAD")?;
    // (as bytes: git takes a branch name that is no UTF-8, shown with what cannot be read replaced)
    let branch = head.symbolic_target_bytes().and_then(|to| to.strip_prefix(b"refs/heads/")).map(|name| String::from_utf8_lossy(name).into_owned());
    Ok(State::Repo(Repo { root, prefix, branch }))
}
