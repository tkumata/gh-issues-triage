use crate::model::{IssueStatus, RepositoryRef};

pub(crate) const USAGE: &str = concat!(
    "gh-issues-triage ",
    env!("CARGO_PKG_VERSION"),
    "\n\n使い方:\n",
    "  gh-issues-triage\n",
    "  gh-issues-triage <owner>/<repo> [--status <status>]\n",
    "  gh-issues-triage next <owner>/<repo> --format json [--status <status>]\n",
    "  gh-issues-triage config set-root <absolute-directory>\n",
    "  gh-issues-triage [-h | --help]\n",
    "  gh-issues-triage next [-h | --help]\n",
    "\n引数:\n",
    "  引数なし                         閲覧可能なリポジトリの Open Issue を一覧表示\n",
    "  <owner>/<repo>                 GitHub アカウント / GitHub リポジトリ名\n",
    "  next <owner>/<repo> --format json  着手可能な最重要 Issue を JSON で出力\n",
    "  --status <status>              Open Issue をステータスで絞り込み\n",
    "                                  backlog, todo, in-progress, in-review\n",
    "  config set-root <directory>    リポジトリの親ディレクトリ (初回に一度設定が必要)\n",
    "  -h, --help                     このヘルプを表示"
);

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Help,
    AllIssues,
    Repository(RepositoryRef, Option<IssueStatus>),
    Next(RepositoryRef, Option<IssueStatus>),
    SetRoot(std::path::PathBuf),
}

pub(crate) fn parse_args(args: &[String]) -> Result<Command, String> {
    match args {
        [help] if matches!(help.as_str(), "-h" | "--help") => Ok(Command::Help),
        [next, help] if next == "next" && matches!(help.as_str(), "-h" | "--help") => {
            Ok(Command::Help)
        }
        [] => Ok(Command::AllIssues),
        [value] => Ok(Command::Repository(parse_repository(value)?, None)),
        [repository, status, value] if status == "--status" => Ok(Command::Repository(
            parse_repository(repository)?,
            Some(parse_status(value)?),
        )),
        [next, repository, format, value]
            if next == "next" && format == "--format" && value == "json" =>
        {
            Ok(Command::Next(parse_repository(repository)?, None))
        }
        [next, repository, format, output, status, value]
            if next == "next"
                && format == "--format"
                && output == "json"
                && status == "--status" =>
        {
            Ok(Command::Next(
                parse_repository(repository)?,
                Some(parse_status(value)?),
            ))
        }
        [config, set_root, directory] if config == "config" && set_root == "set-root" => {
            let path = std::path::PathBuf::from(directory);
            if !path.is_absolute() || !path.is_dir() {
                return Err("root must be an existing absolute directory".to_owned());
            }
            Ok(Command::SetRoot(path))
        }
        _ => Err("exactly one repository is required".to_owned()),
    }
}

fn parse_status(value: &str) -> Result<IssueStatus, String> {
    match value {
        "backlog" => Ok(IssueStatus::Backlog),
        "todo" => Ok(IssueStatus::Todo),
        "in-progress" => Ok(IssueStatus::InProgress),
        "in-review" => Ok(IssueStatus::InReview),
        _ => Err("--status must be backlog, todo, in-progress, or in-review".to_owned()),
    }
}

pub(crate) fn parse_repository(value: &str) -> Result<RepositoryRef, String> {
    let mut parts = value.split('/');
    let owner = parts.next().unwrap_or_default();
    let repo = parts.next().unwrap_or_default();

    if owner.is_empty()
        || repo.is_empty()
        || owner == "."
        || owner == ".."
        || repo == "."
        || repo == ".."
        || parts.next().is_some()
    {
        return Err("repository must use the <owner>/<repo> format".to_owned());
    }
    if value.chars().any(char::is_whitespace) {
        return Err("repository must not contain whitespace".to_owned());
    }

    Ok(RepositoryRef {
        owner: owner.to_owned(),
        repo: repo.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn accepts_repository() {
        assert_eq!(
            parse_args(&args(&["octo-org/widgets"])),
            Ok(Command::Repository(
                RepositoryRef {
                    owner: "octo-org".to_owned(),
                    repo: "widgets".to_owned()
                },
                None
            ))
        );
    }

    #[test]
    fn accepts_help() {
        for flag in ["-h", "--help"] {
            assert_eq!(parse_args(&args(&[flag])), Ok(Command::Help));
            assert_eq!(parse_args(&args(&["next", flag])), Ok(Command::Help));
        }
        assert!(parse_args(&args(&["--help", "extra"])).is_err());
    }

    #[test]
    fn accepts_next_json_and_rejects_invalid_next_arguments() {
        assert_eq!(
            parse_args(&args(&["next", "owner/repo", "--format", "json"])),
            Ok(Command::Next(
                RepositoryRef {
                    owner: "owner".to_owned(),
                    repo: "repo".to_owned(),
                },
                None
            ))
        );
        for values in [
            vec!["next"],
            vec!["next", "--format", "json"],
            vec!["next", "owner/repo"],
            vec!["next", "owner/repo", "--format"],
            vec!["next", "owner/repo", "--format", "text"],
            vec!["next", "owner/repo", "--unknown", "json"],
            vec!["next", "owner/repo", "--format", "json", "extra"],
            vec!["next", "owner/repo", "--format", "json", "--format", "json"],
            vec!["next", "owner/repo/extra", "--format", "json"],
            vec!["next", "owner/..", "--format", "json"],
            vec!["next", "/repo", "--format", "json"],
            vec!["owner/repo", "--format", "json"],
        ] {
            assert!(parse_args(&args(&values)).is_err(), "{values:?}");
        }
    }

    #[test]
    fn accepts_only_one_supported_status_for_both_commands() {
        for (value, expected) in [
            ("backlog", IssueStatus::Backlog),
            ("todo", IssueStatus::Todo),
            ("in-progress", IssueStatus::InProgress),
            ("in-review", IssueStatus::InReview),
        ] {
            assert!(matches!(
                parse_args(&args(&["owner/repo", "--status", value])),
                Ok(Command::Repository(_, Some(status))) if status == expected
            ));
            assert!(matches!(
                parse_args(&args(&["next", "owner/repo", "--format", "json", "--status", value])),
                Ok(Command::Next(_, Some(status))) if status == expected
            ));
        }
        for mut command in [
            vec!["owner/repo"],
            vec!["next", "owner/repo", "--format", "json"],
        ] {
            command.push("--status");
            assert!(parse_args(&args(&command)).is_err());
            command.push("done");
            assert!(parse_args(&args(&command)).is_err());
            command.pop();
            command.extend(["todo", "--status", "backlog"]);
            assert!(parse_args(&args(&command)).is_err());
        }
    }

    #[test]
    fn rejects_invalid_repositories() {
        for value in [
            "login",
            "logout",
            "/repo",
            "owner/",
            "owner/repo/extra",
            "owner//repo",
            "../repo",
            "owner/..",
            "owner/.",
        ] {
            assert!(parse_args(&args(&[value])).is_err(), "{value}");
        }
    }

    #[test]
    fn only_an_empty_argument_list_selects_all_issues() {
        assert_eq!(parse_args(&[]), Ok(Command::AllIssues));
        assert!(parse_args(&args(&["--status", "todo"])).is_err());
        assert!(parse_args(&args(&["login", "extra"])).is_err());
    }
}
