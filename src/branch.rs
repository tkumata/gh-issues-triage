use std::{
    collections::BTreeSet,
    env, fs,
    io::{ErrorKind, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
};

use serde::{Deserialize, Serialize};

use crate::model::{RankedIssue, RepositoryRef, branch_name, issue_branch_number};

const LOCAL_MAIN: &str = "refs/heads/main";

#[derive(Debug, Serialize, Deserialize)]
struct Config {
    root: PathBuf,
}

fn config_path() -> Result<PathBuf, String> {
    let base = match env::var_os("XDG_CONFIG_HOME") {
        Some(path) if !path.is_empty() => PathBuf::from(path),
        _ => PathBuf::from(env::var_os("HOME").ok_or("HOME is not set")?).join(".config"),
    };
    Ok(base.join("gh-issues-triage/config.json"))
}

pub(crate) fn set_root(root: &Path) -> Result<(), String> {
    if !root.is_absolute() || !root.is_dir() {
        return Err("root must be an existing absolute directory".to_owned());
    }
    write_config(&config_path()?, root)
}

fn write_config(path: &Path, root: &Path) -> Result<(), String> {
    let json = serde_json::to_vec(&Config {
        root: root.to_path_buf(),
    })
    .map_err(|error| format!("cannot encode config: {error}"))?;
    let directory = path.parent().ok_or("invalid config path")?;
    fs::create_dir_all(directory)
        .map_err(|error| format!("cannot create config directory: {error}"))?;
    let (path, permissions) = config_destination(path)?;
    let directory = path.parent().ok_or("invalid config destination")?;
    let mut attempt = 0u64;
    let (temporary_path, mut file) = loop {
        let temporary_path =
            directory.join(format!(".config-{}-{attempt}.tmp", std::process::id()));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary_path)
        {
            Ok(file) => break (temporary_path, file),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => attempt += 1,
            Err(error) => return Err(format!("cannot create temporary config: {error}")),
        }
    };
    let written = file
        .write_all(&json)
        .and_then(|()| permissions.map_or(Ok(()), |mode| file.set_permissions(mode)))
        .and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = written.and_then(|()| fs::rename(&temporary_path, &path)) {
        if let Err(cleanup) = fs::remove_file(&temporary_path) {
            return Err(format!(
                "cannot save config: {error}; cannot remove temporary config: {cleanup}"
            ));
        }
        return Err(format!("cannot save config: {error}"));
    }
    Ok(())
}

fn config_destination(path: &Path) -> Result<(PathBuf, Option<fs::Permissions>), String> {
    let mut path = path.to_path_buf();
    for _ in 0..40 {
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_symlink() => {
                let target = fs::read_link(&path)
                    .map_err(|error| format!("cannot read config symlink: {error}"))?;
                path.set_file_name(target);
            }
            Ok(metadata) if metadata.is_file() => return Ok((path, Some(metadata.permissions()))),
            Ok(_) => return Err("config destination is not a regular file".to_owned()),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok((path, None)),
            Err(error) => return Err(format!("cannot check config destination: {error}")),
        }
    }
    Err("too many config symlinks".to_owned())
}

fn root() -> Result<PathBuf, String> {
    read_config(&config_path()?)
}

fn read_config(path: &Path) -> Result<PathBuf, String> {
    let bytes = fs::read(path).map_err(|error| format!("root is not configured: {error}"))?;
    let config: Config =
        serde_json::from_slice(&bytes).map_err(|error| format!("invalid config: {error}"))?;
    if !config.root.is_absolute() || !config.root.is_dir() {
        return Err("configured root is not an existing absolute directory".to_owned());
    }
    Ok(config.root)
}

fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|error| format!("cannot run git: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "git {} failed ({}): {}",
            args.join(" "),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn github_remote_matches(remote: &str, repository: &RepositoryRef) -> bool {
    let path = remote
        .strip_prefix("https://github.com/")
        .or_else(|| remote.strip_prefix("http://github.com/"))
        .or_else(|| {
            remote
                .strip_prefix("git@github.com:")
                .or_else(|| remote.strip_prefix("ssh://git@github.com/"))
        });
    path.is_some_and(|path| {
        path.trim_end_matches(".git").trim_end_matches('/')
            == format!("{}/{}", repository.owner, repository.repo)
    })
}

pub(crate) fn create_branch(
    repository: &RepositoryRef,
    issue: &RankedIssue,
) -> Result<String, String> {
    create_branch_at(&root()?, repository, issue)
}

pub(crate) fn local_issue_branches(repository: &RepositoryRef) -> Result<BTreeSet<u64>, String> {
    local_issue_branches_at(&root()?, repository)
}

fn local_issue_branches_at(
    root: &Path,
    repository: &RepositoryRef,
) -> Result<BTreeSet<u64>, String> {
    let directory = repository_directory(root, repository)?;
    let references = git(
        &directory,
        &["for-each-ref", "--format=%(refname)", "refs/heads/"],
    )?;
    Ok(references.lines().filter_map(issue_branch_number).collect())
}

fn repository_directory(root: &Path, repository: &RepositoryRef) -> Result<PathBuf, String> {
    if repository.repo == "." || repository.repo == ".." {
        return Err("repository name is not a valid directory name".to_owned());
    }
    let directory = root.join(&repository.repo);
    if !directory.is_dir() {
        return Err(format!(
            "repository directory does not exist: {}",
            directory.display()
        ));
    }
    let top_level = git(&directory, &["rev-parse", "--show-toplevel"])?;
    let top_level = PathBuf::from(top_level)
        .canonicalize()
        .map_err(|error| format!("cannot resolve repository root: {error}"))?;
    let directory = directory
        .canonicalize()
        .map_err(|error| format!("cannot resolve repository directory: {error}"))?;
    if top_level != directory {
        return Err("selected directory is not a Git repository root".to_owned());
    }
    let remote = git(&directory, &["config", "--get", "remote.origin.url"])?;
    if !github_remote_matches(&remote, repository) {
        return Err("remote.origin does not match the requested GitHub repository".to_owned());
    }
    Ok(directory)
}

fn create_branch_at(
    root: &Path,
    repository: &RepositoryRef,
    issue: &RankedIssue,
) -> Result<String, String> {
    let directory = repository_directory(root, repository)?;
    git(&directory, &["show-ref", "--verify", LOCAL_MAIN])
        .map_err(|error| format!("cannot verify local main branch: {error}"))?;
    let name = branch_name(issue);
    git(&directory, &["check-ref-format", "--branch", &name])
        .map_err(|_| "generated branch name is invalid".to_owned())?;
    git(
        &directory,
        &["checkout", "--no-track", "-b", &name, LOCAL_MAIN],
    )
    .map_err(|error| format!("could not create branch: {error}"))?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir() -> std::io::Result<PathBuf> {
        static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let sequence = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!(
            "gh-issues-triage-{}-{nonce}-{sequence}",
            process::id()
        ));
        fs::create_dir(&path)?;
        Ok(path)
    }

    fn run(repo: &Path, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
        git(repo, args)
            .map_err(std::io::Error::other)
            .map_err(Into::into)
    }

    fn check(condition: bool, message: &str) -> std::io::Result<()> {
        if condition {
            Ok(())
        } else {
            Err(std::io::Error::other(message))
        }
    }

    #[test]
    fn creates_from_main_checks_out_new_branch_and_rejects_duplicate_without_changes()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_dir()?;
        let repo = root.join("repo");
        fs::create_dir(&repo)?;
        run(&repo, &["init", "--initial-branch=main"])?;
        run(&repo, &["config", "user.email", "test@example.com"])?;
        run(&repo, &["config", "user.name", "Test"])?;
        fs::write(repo.join("file"), "main")?;
        run(&repo, &["add", "file"])?;
        run(&repo, &["commit", "-m", "initial"])?;
        let main_commit = run(&repo, &["rev-parse", "main"])?;
        run(
            &repo,
            &["remote", "add", "origin", "git@github.com:owner/repo.git"],
        )?;
        run(&repo, &["checkout", "-b", "work"])?;
        fs::write(repo.join("file"), "work")?;
        run(&repo, &["add", "file"])?;
        run(&repo, &["commit", "-m", "work change"])?;
        run(&repo, &["tag", "main"])?;
        let issue = RankedIssue {
            issue: crate::model::Issue {
                details: Some(crate::model::test_issue_details()),
                number: 42,
                title: String::new(),
                body: String::new(),
            },
            score: 1.0,
            prefix: "fix".to_owned(),
            readiness: crate::model::Readiness::NeedsInvestigation,
        };
        let reference = RepositoryRef {
            owner: "owner".into(),
            repo: "repo".into(),
        };
        check(
            create_branch_at(&root, &reference, &issue)? == "fix/issue-42",
            "branch name mismatch",
        )?;
        check(
            run(&repo, &["branch", "--show-current"])? == "fix/issue-42",
            "new branch was not checked out",
        )?;
        check(
            run(&repo, &["rev-parse", "fix/issue-42"])? == main_commit,
            "branch did not start at main",
        )?;
        check(
            fs::read_to_string(repo.join("file"))? == "main",
            "checked out branch does not contain main's file contents",
        )?;
        let branch_before_duplicate = run(&repo, &["branch", "--list"])?;
        let checkout_before_duplicate = run(&repo, &["branch", "--show-current"])?;
        check(
            create_branch_at(&root, &reference, &issue).is_err(),
            "duplicate branch was accepted",
        )?;
        check(
            run(&repo, &["branch", "--show-current"])? == checkout_before_duplicate,
            "duplicate attempt changed checkout",
        )?;
        check(
            run(&repo, &["branch", "--list"])? == branch_before_duplicate,
            "duplicate attempt changed local branches",
        )?;
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn saves_and_reloads_root_and_requires_repo_directory_to_be_git_root()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = temp_dir()?;
        let root = temp.join("projects");
        fs::create_dir(&root)?;
        let config = temp.join("config.json");
        check(read_config(&config).is_err(), "missing root was accepted")?;
        write_config(&config, &root)?;
        check(read_config(&config)? == root, "saved root did not reload")?;
        write_config(&config, &temp)?;
        check(
            read_config(&config)? == temp,
            "new root did not replace saved root",
        )?;

        let repo = root.join("repo");
        fs::create_dir(&repo)?;
        run(&repo, &["init", "--initial-branch=main"])?;
        run(&repo, &["config", "user.email", "test@example.com"])?;
        run(&repo, &["config", "user.name", "Test"])?;
        fs::write(repo.join("file"), "main")?;
        run(&repo, &["add", "file"])?;
        run(&repo, &["commit", "-m", "initial"])?;
        run(
            &repo,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/owner/repo.git",
            ],
        )?;
        let issue = RankedIssue {
            issue: crate::model::Issue {
                details: Some(crate::model::test_issue_details()),
                number: 8,
                title: String::new(),
                body: String::new(),
            },
            score: 1.0,
            prefix: "docs".to_owned(),
            readiness: crate::model::Readiness::NeedsInformation,
        };
        let enclosing_repo = temp.join("enclosing");
        fs::create_dir_all(enclosing_repo.join("repo"))?;
        run(&enclosing_repo, &["init", "--initial-branch=main"])?;
        run(
            &enclosing_repo,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/owner/repo.git",
            ],
        )?;
        check(
            create_branch_at(
                &enclosing_repo,
                &RepositoryRef {
                    owner: "owner".into(),
                    repo: "repo".into(),
                },
                &issue,
            )
            .is_err(),
            "nested directory was accepted as repository root",
        )?;
        check(
            create_branch_at(
                &root,
                &RepositoryRef {
                    owner: "other".into(),
                    repo: "repo".into(),
                },
                &issue,
            )
            .is_err(),
            "remote mismatch was accepted",
        )?;
        fs::remove_dir_all(temp)?;
        Ok(())
    }

    #[test]
    fn saves_to_config_symlink_without_replacing_it_or_changing_permissions()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = temp_dir()?;
        let config = temp.join("config.json");
        let target = temp.join("target.json");
        symlink("target.json", &config)?;
        write_config(&config, &temp)?;
        fs::set_permissions(&target, fs::Permissions::from_mode(0o640))?;
        let new_root = temp.join("projects");
        fs::create_dir(&new_root)?;
        write_config(&config, &new_root)?;
        check(config.is_symlink(), "config symlink was replaced")?;
        check(
            read_config(&target)? == new_root,
            "symlink target was not updated",
        )?;
        check(
            fs::metadata(&target)?.permissions().mode() & 0o777 == 0o640,
            "config permissions changed",
        )?;
        fs::remove_dir_all(temp)?;
        Ok(())
    }

    fn prepare_issue_branch_repository(repo: &Path) -> Result<(), Box<dyn std::error::Error>> {
        fs::create_dir(repo)?;
        run(repo, &["init", "--initial-branch=work"])?;
        run(repo, &["config", "user.email", "test@example.com"])?;
        run(repo, &["config", "user.name", "Test"])?;
        run(
            repo,
            &["remote", "add", "origin", "git@github.com:owner/repo.git"],
        )?;
        fs::write(repo.join("file"), "initial")?;
        run(repo, &["add", "file"])?;
        run(repo, &["commit", "-m", "initial"])?;
        for name in [
            "docs/issue-42",
            "fix/issue-420",
            "feat/issue-43",
            "chore/issue-44",
            "refactor/issue-45",
            "task/issue-47",
            "fix/issue-048",
            "fix/issue-+49",
            "fix/issue-50-extra",
        ] {
            run(repo, &["branch", name])?;
        }
        run(
            repo,
            &["update-ref", "refs/remotes/origin/fix/issue-46", "HEAD"],
        )?;
        fs::write(repo.join("file"), "uncommitted")?;
        Ok(())
    }

    #[test]
    fn reads_local_issue_branches_without_main_or_worktree_changes()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_dir()?;
        let repo = root.join("repo");
        prepare_issue_branch_repository(&repo)?;
        let before = run(&repo, &["status", "--porcelain"])?;
        let refs_before = run(&repo, &["for-each-ref", "--format=%(refname)"])?;
        let reference = RepositoryRef {
            owner: "owner".into(),
            repo: "repo".into(),
        };
        check(
            local_issue_branches_at(&root, &reference)? == BTreeSet::from([42, 43, 44, 45, 420]),
            "local Issue branches did not match exact supported names",
        )?;
        check(
            run(&repo, &["branch", "--show-current"])? == "work",
            "existence check changed checkout",
        )?;
        check(
            fs::read_to_string(repo.join("file"))? == "uncommitted",
            "existence check changed worktree contents",
        )?;
        check(
            run(&repo, &["status", "--porcelain"])? == before,
            "existence check changed worktree status",
        )?;
        check(
            run(&repo, &["for-each-ref", "--format=%(refname)"])? == refs_before,
            "existence check changed refs",
        )?;
        check(
            local_issue_branches_at(
                &root,
                &RepositoryRef {
                    owner: "other".into(),
                    repo: "repo".into(),
                },
            )
            .is_err(),
            "existence check accepted mismatched origin",
        )?;
        check(
            local_issue_branches_at(
                &root,
                &RepositoryRef {
                    owner: "owner".into(),
                    repo: "missing".into(),
                },
            )
            .is_err(),
            "existence check accepted missing repository",
        )?;
        run(&repo, &["remote", "remove", "origin"])?;
        check(
            local_issue_branches_at(&root, &reference)
                .is_err_and(|reason| reason.contains("git config --get remote.origin.url failed")),
            "missing origin did not provide a reason",
        )?;
        fs::rename(repo.join(".git"), repo.join("saved.git"))?;
        check(
            local_issue_branches_at(&root, &reference).is_err(),
            "existence check ignored Git failure",
        )?;
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn formats_branch_and_accepts_only_github_origin_forms() {
        let issue = RankedIssue {
            issue: crate::model::Issue {
                details: Some(crate::model::test_issue_details()),
                number: 42,
                title: String::new(),
                body: String::new(),
            },
            score: 1.0,
            prefix: "fix".to_owned(),
            readiness: crate::model::Readiness::Yes,
        };
        let repository = RepositoryRef {
            owner: "owner".into(),
            repo: "repo".into(),
        };
        assert_eq!(branch_name(&issue), "fix/issue-42");
        assert!(github_remote_matches(
            "git@github.com:owner/repo.git",
            &repository
        ));
        assert!(!github_remote_matches(
            "https://github.com/other/repo.git",
            &repository
        ));
    }
}
