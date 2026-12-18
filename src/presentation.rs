use std::{borrow::Cow, collections::BTreeSet};

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::model::{
    IssueSort, IssueStatus, IssueSummary, RankedIssue, RepositoryRef, SortColumn, branch_name,
};

const TABLE_COLUMNS: usize = 8;

pub(crate) fn render_next_json(
    repository: &RepositoryRef,
    selected: Option<&RankedIssue>,
) -> Result<String, serde_json::Error> {
    let value = selected.map(|ranked| {
        serde_json::json!({
            "repository": format!("{}/{}", repository.owner, repository.repo),
            "number": ranked.issue.number,
            "title": ranked.issue.title,
            "body": ranked.issue.body,
            "score": ranked.score,
            "readiness": ranked.readiness.label(),
            "branch_name": branch_name(ranked),
        })
    });
    serde_json::to_string(&value)
}

#[derive(Debug)]
pub(crate) enum DisplayError {
    TerminalWidthUnavailable,
    TerminalWidthTooSmall { width: usize },
    MissingIssueDetails,
    TerminalHeightTooSmall,
}

pub(crate) struct SortRegion {
    pub(crate) column: SortColumn,
    pub(crate) x_start: usize,
    pub(crate) x_end: usize,
    pub(crate) line: usize,
}

pub(crate) const SEARCH_BUTTON: &str = "   Search   ";

pub(crate) const LIST_BUTTONS: [&str; 4] =
    ["   HELP   ", "   QUIT   ", "   SEARCH   ", "   BACK   "];
pub(crate) const CREATE_BUTTON: &str = " Create branch ";
pub(crate) const CLOSE_BUTTON: &str = " Close ";

pub(crate) fn search_button_start(width: usize) -> usize {
    width.saturating_sub(SEARCH_BUTTON.len()) + 1
}

pub(crate) fn render_search_input(query: &str, width: usize) -> (String, usize) {
    let label = "Keywords> ";
    let field_width = width.saturating_sub(label.width() + 5 + SEARCH_BUTTON.len());
    let available = field_width.saturating_sub(1);
    let mut tail = "";
    for (start, _) in query.char_indices().rev() {
        let candidate = query.split_at(start).1;
        if candidate.width() > available {
            break;
        }
        tail = candidate;
    }
    let placeholder = "Type keywords...";
    let content = if query.is_empty() {
        &placeholder[..placeholder.len().min(available)]
    } else {
        tail
    };
    let (left, right) = ("\x1b[1m[\x1b[22m", "\x1b[1m]\x1b[22m");
    let padding = " ".repeat(field_width.saturating_sub(content.width()));
    let content = if query.is_empty() {
        format!("\x1b[90m{content}\x1b[39m")
    } else {
        content.to_owned()
    };
    let text = format!("{label}{left} {content}{padding} {right} \x1b[7m{SEARCH_BUTTON}\x1b[27m");
    let cursor = label.width() + 3 + tail.width();
    (text, cursor)
}

const HELP_TEXT: &str = include_str!(concat!(env!("OUT_DIR"), "/help.txt"));

pub(crate) struct Dialog {
    pub(crate) left: usize,
    pub(crate) top: usize,
    pub(crate) rows: usize,
    pub(crate) button_y: usize,
    pub(crate) width: usize,
    title: String,
    buttons: Vec<&'static str>,
    content: Vec<DialogLine>,
}

struct DialogLine {
    text: String,
    width: usize,
}

impl Dialog {
    pub(crate) fn new(
        terminal_width: usize,
        terminal_height: usize,
        title: &str,
        text: &str,
        buttons: &[&'static str],
    ) -> Result<Self, DisplayError> {
        Self::with_dimensions(
            (terminal_width, terminal_height),
            (
                terminal_width.saturating_sub(4),
                terminal_height.saturating_sub(4),
            ),
            title,
            text,
            buttons,
        )
    }

    pub(crate) fn issue(
        width: usize,
        height: usize,
        title: &str,
        body: &str,
        branch: &str,
    ) -> Result<Self, DisplayError> {
        const BLUE: &str = "\x1b[38;2;97;175;239m";
        const RED: &str = "\x1b[38;2;224;108;117m";

        let mut dialog = Self::new(width, height, title, "", &[CLOSE_BUTTON, CREATE_BUTTON])?;
        for line in format!("{body}\n\nBranch: {branch}").lines() {
            let marker = line
                .split_once(' ')
                .map(|(prefix, _)| prefix)
                .filter(|prefix| matches!(*prefix, "#" | "##" | "###"));
            for (index, mut text) in wrap_line(line, dialog.width - 4).into_iter().enumerate() {
                let width = text.width();
                if let Some(marker) = marker {
                    if index == 0 {
                        text.insert_str(marker.len(), RED);
                        text.insert_str(0, BLUE);
                    } else {
                        text.insert_str(0, RED);
                    }
                    text.push_str("\x1b[39m");
                }
                dialog.content.push(DialogLine { text, width });
            }
        }
        Ok(dialog)
    }

    pub(crate) fn help(width: usize, height: usize) -> Result<Self, DisplayError> {
        let mut dialog = Self::new(width, height, "Help", "", &[CLOSE_BUTTON])?;
        dialog.content = wrap_help(HELP_TEXT, dialog.width - 4);
        Ok(dialog)
    }

    pub(crate) fn search(width: usize, height: usize) -> Result<Self, DisplayError> {
        let dialog = Self::with_dimensions(
            (width, height),
            (width * 3 / 4, 7),
            "Search",
            "",
            &[CLOSE_BUTTON],
        )?;
        if dialog.width < 37 {
            return Err(DisplayError::TerminalWidthTooSmall { width });
        }
        Ok(dialog)
    }

    fn with_dimensions(
        (terminal_width, terminal_height): (usize, usize),
        (width, height): (usize, usize),
        title: &str,
        text: &str,
        buttons: &[&'static str],
    ) -> Result<Self, DisplayError> {
        let buttons_width = buttons.iter().map(|button| button.len()).sum::<usize>()
            + buttons.len().saturating_sub(1);
        if width < 30 || width < buttons_width + 4 {
            return Err(DisplayError::TerminalWidthTooSmall {
                width: terminal_width,
            });
        }
        if height < 7 || height > terminal_height {
            return Err(DisplayError::TerminalHeightTooSmall);
        }
        let top = (terminal_height - height) / 2 + 1;
        Ok(Self {
            left: (terminal_width - width) / 2 + 1,
            top,
            rows: height - 6,
            button_y: top + height - 2,
            width,
            title: wrap_line(title, width - 4)
                .into_iter()
                .next()
                .unwrap_or_default(),
            buttons: buttons.to_vec(),
            content: text
                .lines()
                .flat_map(|line| wrap_line(line, width - 4))
                .map(|text| DialogLine {
                    width: text.width(),
                    text,
                })
                .collect(),
        })
    }

    pub(crate) fn max_scroll(&self) -> usize {
        self.content.len().saturating_sub(self.rows)
    }

    pub(crate) fn button_at(&self, x: usize, y: usize) -> Option<usize> {
        if y != self.button_y {
            return None;
        }
        let mut start = self.left + 2;
        for (index, button) in self.buttons.iter().enumerate() {
            if (start..start + button.len()).contains(&x) {
                return Some(index);
            }
            start += button.len() + 1;
        }
        None
    }

    pub(crate) fn content_contains(&self, x: usize, y: usize) -> bool {
        (self.left + 1..self.left + self.width - 1).contains(&x)
            && (self.top + 3..self.top + 3 + self.rows).contains(&y)
    }

    pub(crate) fn lines(&self, scroll: usize) -> Vec<String> {
        let mut lines = vec![format!("┌{}┐", "─".repeat(self.width - 2))];
        lines.push(format!("│ {} │", pad_cell(&self.title, self.width - 4)));
        lines.push(format!("│{}│", pad_cell("", self.width - 2)));
        for row in 0..self.rows {
            let (text, width) = self
                .content
                .get(scroll + row)
                .map_or(("", 0), |line| (line.text.as_str(), line.width));
            let padding = " ".repeat((self.width - 4).saturating_sub(width));
            lines.push(format!("│ {text}{padding} │"));
        }
        lines.push(format!("│{}│", pad_cell("", self.width - 2)));
        let buttons = self
            .buttons
            .iter()
            .map(|button| format!("\x1b[7m{button}\x1b[27m"))
            .collect::<Vec<_>>()
            .join(" ");
        let buttons_width = self
            .buttons
            .iter()
            .map(|button| button.len())
            .sum::<usize>()
            + self.buttons.len().saturating_sub(1);
        lines.push(format!(
            "│ {buttons}{}│",
            " ".repeat(self.width - 3 - buttons_width)
        ));
        lines.push(format!("└{}┘", "─".repeat(self.width - 2)));
        lines
    }
}

pub(crate) fn render_search_results(
    issues: &[RankedIssue],
    width: usize,
    branches: &Result<BTreeSet<u64>, String>,
    sort: IssueSort,
) -> Result<RenderedTable, DisplayError> {
    let mut table = render_issue_table(issues, width, branches, sort)?;
    if issues.is_empty() {
        table.text.push('\n');
        table.text.push_str(&pad_cell("No matching issues.", width));
    }
    Ok(table)
}

pub(crate) struct RenderedTable {
    pub(crate) text: String,
    pub(crate) header_line: usize,
    pub(crate) issues: Vec<IssueRegion>,
    pub(crate) branch_errors: Vec<String>,
    pub(crate) sort_headers: Vec<SortRegion>,
}

pub(crate) struct IssueRegion {
    pub(crate) lines: std::ops::Range<usize>,
    highlighted: Vec<String>,
}

impl RenderedTable {
    pub(crate) fn lines(&self, highlighted: Option<usize>) -> Vec<String> {
        let mut lines = self.text.lines().map(str::to_owned).collect::<Vec<_>>();
        if let Some(issue) = highlighted.and_then(|index| self.issues.get(index)) {
            for (line_index, highlighted_line) in issue.lines.clone().zip(&issue.highlighted) {
                if let Some(line) = lines.get_mut(line_index) {
                    line.clone_from(highlighted_line);
                }
            }
        }
        lines
    }
}

impl std::fmt::Display for DisplayError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TerminalWidthUnavailable => formatter.write_str("terminal width is unavailable"),
            Self::MissingIssueDetails => formatter.write_str("issue display details are missing"),
            Self::TerminalHeightTooSmall => {
                formatter.write_str("terminal is too short to show issue rows")
            }
            Self::TerminalWidthTooSmall { width } => write!(
                formatter,
                "terminal width {width} is too small for the table"
            ),
        }
    }
}

pub(crate) fn terminal_width() -> Result<usize, DisplayError> {
    terminal_dimensions().map(|(width, _)| width)
}

#[cfg(unix)]
pub(crate) fn terminal_dimensions() -> Result<(usize, usize), DisplayError> {
    let mut size = libc::winsize {
        ws_row: 0,
        ws_col: 0,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: TIOCGWINSZ writes a winsize to the supplied writable pointer.
    let result = unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &raw mut size) };
    if result != 0 || size.ws_col == 0 || size.ws_row == 0 {
        return Err(DisplayError::TerminalWidthUnavailable);
    }
    Ok((usize::from(size.ws_col), usize::from(size.ws_row)))
}

#[cfg(not(unix))]
pub(crate) fn terminal_dimensions() -> Result<(usize, usize), DisplayError> {
    Err(DisplayError::TerminalWidthUnavailable)
}

pub(crate) fn wrap_line(line: &str, width: usize) -> Vec<String> {
    if line.is_empty() {
        return vec![String::new()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut current_width = 0;
    for character in line.chars().map(|character| {
        if character.is_control() {
            ' '
        } else {
            character
        }
    }) {
        let character_width = character.width().unwrap_or(0);
        if !current.is_empty() && current_width + character_width > width {
            lines.push(current);
            current = String::new();
            current_width = 0;
        }
        current.push(character);
        current_width += character_width;
    }
    lines.push(current);
    lines
}

fn wrap_help(text: &str, width: usize) -> Vec<DialogLine> {
    let mut rows = Vec::new();
    let mut style = (false, false);
    for line in text.trim_matches('\n').lines() {
        let mut row_style = style;
        let mut plain = String::new();
        let mut changes = Vec::new();
        let mut segments = line.split('\x1b');
        plain.extend(
            segments
                .next()
                .unwrap_or_default()
                .chars()
                .filter(|c| !c.is_control()),
        );
        for segment in segments {
            let Some((codes, text)) = segment.strip_prefix('[').and_then(|s| s.split_once('m'))
            else {
                continue;
            };
            for code in codes.split(';') {
                match code {
                    "" | "0" => style = (false, false),
                    "1" => style.0 = true,
                    "4" => style.1 = true,
                    "22" => style.0 = false,
                    "24" => style.1 = false,
                    _ => {}
                }
            }
            changes.push((plain.len(), style));
            plain.extend(text.chars().filter(|c| !c.is_control()));
        }

        let plain = plain.trim_end_matches(' ');
        let mut remaining = plain.trim_start_matches(' ');
        let indent = (plain.len() - remaining.len()).min(width - 4);
        let mut changes = changes.into_iter().peekable();
        loop {
            let offset = plain.len() - remaining.len();
            let (visible, rest) = remaining.split_at(help_wrap_at(remaining, width - indent));
            let visible = visible.trim_end_matches(char::is_whitespace);
            let mut row = " ".repeat(indent);
            let mut drawn_style = (false, false);
            for (index, character) in visible.char_indices() {
                while let Some((_, next_style)) = changes.next_if(|(at, _)| *at <= offset + index) {
                    row_style = next_style;
                }
                if drawn_style != row_style {
                    row.push_str(match row_style {
                        (false, false) => "\x1b[0m",
                        (true, false) => "\x1b[0;1m",
                        (false, true) => "\x1b[0;4m",
                        (true, true) => "\x1b[0;1;4m",
                    });
                    drawn_style = row_style;
                }
                row.push(character);
            }
            if drawn_style != (false, false) {
                row.push_str("\x1b[0m");
            }
            rows.push(DialogLine {
                text: row,
                width: indent + visible.width(),
            });
            remaining = rest.trim_start_matches(char::is_whitespace);
            if remaining.is_empty() {
                break;
            }
        }
    }
    rows
}

fn help_wrap_at(line: &str, width: usize) -> usize {
    if line.width() <= width {
        return line.len();
    }
    let end = line
        .char_indices()
        .map(|(index, _)| index)
        .take_while(|index| line.get(..*index).is_some_and(|part| part.width() <= width))
        .last()
        .unwrap_or_default();
    let (fitting, rest) = line.split_at(end);
    if rest.starts_with(char::is_whitespace) {
        return end;
    }
    fitting
        .rfind(char::is_whitespace)
        .filter(|&at| at > 0)
        .unwrap_or(end)
}

fn pad_cell(value: &str, width: usize) -> String {
    format!("{value}{}", " ".repeat(width.saturating_sub(value.width())))
}

fn horizontal_rule<const COLUMNS: usize>(
    left: char,
    junction: char,
    right: char,
    widths: [usize; COLUMNS],
) -> String {
    let cells = widths.map(|width| "─".repeat(width + 2));
    format!("{left}{}{right}", cells.join(&junction.to_string()))
}

fn table_row<const COLUMNS: usize>(
    cells: [&str; COLUMNS],
    widths: [usize; COLUMNS],
    highlighted: bool,
) -> String {
    let cells = cells.into_iter().zip(widths).map(|(cell, width)| {
        let padded = format!(" {} ", pad_cell(cell, width));
        if highlighted {
            format!("\x1b[30;104m{padded}\x1b[39;49m")
        } else {
            padded
        }
    });
    format!("│{}│", cells.collect::<Vec<_>>().join("│"))
}

pub(crate) fn style_table_line(line: &str, is_header: bool) -> Cow<'_, str> {
    if !is_header {
        return Cow::Borrowed(line);
    }
    let colored = line
        .trim_matches('│')
        .split('│')
        .map(|cell| format!("\x1b[38;2;8;124;181m{cell}\x1b[39m"))
        .collect::<Vec<_>>()
        .join("│");
    Cow::Owned(format!("│{colored}│"))
}

const SUMMARY_HEADERS: [&str; 5] = ["Repository", "Issue", "Title", "Status", "Updated"];
pub(crate) const SUMMARY_HEADER_LINE: usize = 1;

pub(crate) struct SummaryTable<'a> {
    pub(crate) text: String,
    issues: Vec<SummaryIssueRegion<'a>>,
    widths: [usize; 5],
}

struct SummaryIssueRegion<'a> {
    repository: &'a str,
    row: IssueRegion,
}

impl<'a> SummaryTable<'a> {
    pub(crate) fn line_count(&self) -> usize {
        self.text.lines().count()
    }

    pub(crate) fn issue_at(
        &self,
        (x, y): (usize, usize),
        scroll: usize,
        height: usize,
    ) -> Option<usize> {
        if !(1..=height).contains(&y) {
            return None;
        }
        let mut border = 1;
        let inside_cell = self.widths.iter().any(|width| {
            let left = border;
            border += width + 3;
            (left + 1..border).contains(&x)
        });
        if !inside_cell {
            return None;
        }
        let row = scroll.checked_add(y - 1)?;
        self.issues
            .iter()
            .position(|issue| issue.row.lines.contains(&row))
    }

    pub(crate) fn repository(&self, issue: usize) -> Option<&'a str> {
        self.issues.get(issue).map(|issue| issue.repository)
    }

    pub(crate) fn highlighted_line(&self, issue: usize, line: usize) -> Option<&str> {
        let row = &self.issues.get(issue)?.row;
        let offset = line.checked_sub(row.lines.start)?;
        row.highlighted.get(offset).map(String::as_str)
    }
}

fn summary_widths(
    widths: [usize; 5],
    terminal_width: Option<usize>,
) -> Result<[usize; 5], DisplayError> {
    let [repository, number, title, status, date] = widths;
    let fixed_width = number + status + date + SUMMARY_HEADERS.len() * 3 + 1;
    let Some(width) = terminal_width else {
        return Ok(widths);
    };
    let [repository_min, _, title_min, _, _] = SUMMARY_HEADERS.map(UnicodeWidthStr::width);
    if width < fixed_width + repository_min + title_min {
        return Err(DisplayError::TerminalWidthTooSmall { width });
    }
    let available = width - fixed_width;
    let repository_width = if available >= repository + title {
        repository
    } else {
        repository.min(
            (available / 2)
                .max(repository_min)
                .max(available.saturating_sub(title)),
        )
    };
    Ok([
        repository_width,
        number,
        available - repository_width,
        status,
        date,
    ])
}

fn wrap_summary_cell(value: String, width: usize) -> Vec<String> {
    if value.width() <= width {
        vec![value]
    } else {
        wrap_line(&value, width)
    }
}

pub(crate) fn render_all_issues(
    issues: &[IssueSummary],
    terminal_width: Option<usize>,
) -> Result<SummaryTable<'_>, DisplayError> {
    let mut widths = SUMMARY_HEADERS.map(UnicodeWidthStr::width);
    let mut groups: Vec<(&str, Vec<[String; 5]>)> = Vec::new();
    for issue in issues {
        let status = match issue.status {
            Some(IssueStatus::Backlog) => "Backlog",
            Some(IssueStatus::Todo) => "Todo",
            Some(IssueStatus::InProgress) => "In progress",
            Some(IssueStatus::InReview) => "In review",
            None => "",
        };
        let cells = [
            issue.repository.replace(char::is_control, " "),
            format!("#{}", issue.number),
            issue.title.replace(char::is_control, " "),
            status.to_owned(),
            issue.updated_at.jst_date.clone(),
        ];
        for (width, cell) in widths.iter_mut().zip(&cells) {
            *width = (*width).max(cell.width());
        }
        if let Some((_, rows)) = groups
            .iter_mut()
            .find(|(name, _)| *name == issue.repository)
        {
            rows.push(cells);
        } else {
            groups.push((&issue.repository, vec![cells]));
        }
    }

    let widths = summary_widths(widths, terminal_width)?;
    let separator = horizontal_rule('├', '┼', '┤', widths);
    let mut lines = vec![
        horizontal_rule('┌', '┬', '┐', widths),
        table_row(SUMMARY_HEADERS, widths, false),
    ];
    let mut regions = Vec::with_capacity(issues.len());
    for (repository, rows) in groups {
        lines.push(separator.clone());
        let [repository_width, _, title_width, _, _] = widths;
        for [repository_name, number, title, status, date] in rows {
            let wrapped = [
                wrap_summary_cell(repository_name, repository_width),
                vec![number],
                wrap_summary_cell(title, title_width),
                vec![status],
                vec![date],
            ];
            let height = wrapped.iter().map(Vec::len).max().unwrap_or(0);
            let first_line = lines.len();
            let mut highlighted = Vec::with_capacity(height);
            for line in 0..height {
                let values = wrapped
                    .each_ref()
                    .map(|cell| cell.get(line).map_or("", String::as_str));
                lines.push(table_row(values, widths, false));
                highlighted.push(table_row(values, widths, true));
            }
            regions.push(SummaryIssueRegion {
                repository,
                row: IssueRegion {
                    lines: first_line..lines.len(),
                    highlighted,
                },
            });
        }
    }
    lines.push(horizontal_rule('└', '┴', '┘', widths));
    Ok(SummaryTable {
        text: lines.join("\n"),
        issues: regions,
        widths,
    })
}

#[cfg(test)]
#[test]
fn summary_clicks_follow_wrapped_issue_rows_and_scroll_offset() {
    let updated_at = crate::model::IssueDate::parse("2026-12-08T23:00:00Z").expect("valid date");
    let issues =
        [("owner/first", "日本語の長い"), ("owner/next", "Other")].map(|(repository, title)| {
            IssueSummary {
                repository: repository.to_owned(),
                number: 1,
                title: title.to_owned(),
                status: None,
                updated_at: updated_at.clone(),
            }
        });
    let width = 52;
    let table = render_all_issues(&issues, Some(width)).expect("summary fits the terminal");
    assert!(table.text.lines().all(|line| line.width() == width));
    for (position, scroll, expected) in [
        ((2, 2), 0, None),
        ((2, 3), 0, None),
        ((2, 4), 0, Some("owner/first")),
        ((1, 4), 0, None),
        ((14, 4), 0, None),
        ((width, 4), 0, None),
        ((2, 5), 0, None),
        ((2, 3), 2, Some("owner/first")),
        ((2, 4), 2, Some("owner/first")),
        ((2, 4), 3, None),
        ((2, 4), 4, Some("owner/next")),
        ((width + 1, 4), 4, None),
        ((2, 4), 5, None),
    ] {
        let repository = table
            .issue_at(position, scroll, 4)
            .and_then(|issue| table.repository(issue));
        assert_eq!(repository, expected);
    }

    let wider = render_all_issues(&issues, Some(80)).expect("summary fits after resizing");
    assert!(wider.text.lines().all(|line| line.width() == 80));
    assert_eq!(wider.issue_at((2, 5), 0, 8), None);
    assert_eq!(wider.issue_at((2, 6), 0, 8), Some(1));
    assert!(
        table
            .highlighted_line(0, 3)
            .is_some_and(|line| line.contains("\x1b[30;104m"))
    );
    assert!(table.highlighted_line(0, 4).is_some());
    assert!(table.highlighted_line(0, 6).is_none());
}

#[cfg(test)]
#[test]
fn renders_issue_summaries_in_repository_groups() {
    let updated_at = crate::model::IssueDate::parse("2026-12-08T23:00:00Z").expect("valid date");
    let issues = [
        ("owner/b", 4, "日本語\x1b", Some(IssueStatus::InReview)),
        ("owner/a", 2, "Second", None),
        ("owner/b", 3, "Older", Some(IssueStatus::InProgress)),
    ]
    .map(|(repository, number, title, status)| IssueSummary {
        repository: repository.to_owned(),
        number,
        title: title.to_owned(),
        status,
        updated_at: updated_at.clone(),
    });
    let table = render_all_issues(&issues, None).expect("unbounded summary table");
    assert_eq!(table.repository(1), Some("owner/b"));
    assert!(table.highlighted_line(0, 4).is_none());
    assert!(table.highlighted_line(1, 4).is_some());
    let table = table.text;
    let rows: Vec<_> = table
        .lines()
        .filter(|line| line.starts_with('│'))
        .map(|line| {
            line.trim_matches('│')
                .split('│')
                .map(str::trim)
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(
        rows,
        [
            vec!["Repository", "Issue", "Title", "Status", "Updated"],
            vec!["owner/b", "#4", "日本語", "In review", "2026-12-09"],
            vec!["owner/b", "#3", "Older", "In progress", "2026-12-09"],
            vec!["owner/a", "#2", "Second", "", "2026-12-09"],
        ]
    );
    assert_eq!(
        table.lines().filter(|line| line.starts_with('├')).count(),
        2
    );
    let width = table.lines().next().map_or(0, UnicodeWidthStr::width);
    assert!(table.lines().all(|line| line.width() == width));
    assert!(!table.contains('\x1b'));
    assert_eq!(
        render_all_issues(&[], None)
            .expect("unbounded empty summary table")
            .text
            .lines()
            .filter(|line| line.starts_with('│'))
            .count(),
        1
    );
}

fn branch_number_cell(
    number: u64,
    label_width: usize,
    branches: &Result<BTreeSet<u64>, String>,
) -> String {
    let status = match branches {
        Ok(numbers) if numbers.contains(&number) => "🌿",
        Ok(_) => "",
        Err(_) => "?",
    };
    format!("{} {status}", pad_cell(&format!("#{number}"), label_width))
}

#[cfg(test)]
fn render_table(issues: &[RankedIssue], width: usize) -> Result<String, DisplayError> {
    render_issue_table(issues, width, &Ok(BTreeSet::new()), IssueSort::default())
        .map(|table| table.text)
}

fn status_label(status: Option<IssueStatus>) -> &'static str {
    match status {
        Some(IssueStatus::Backlog) => "Backlog",
        Some(IssueStatus::Todo) => "Todo",
        Some(IssueStatus::InProgress) => "In-progress",
        Some(IssueStatus::InReview) => "In-Review",
        None => "-",
    }
}

fn table_widths(
    issues: &[RankedIssue],
    width: usize,
) -> Result<[usize; TABLE_COLUMNS], DisplayError> {
    let importance_width = issues
        .iter()
        .map(|issue| issue.score.to_string().width())
        .max()
        .unwrap_or(0)
        .max("重要度↓".width());
    let ready_width = issues
        .iter()
        .map(|issue| issue.readiness.label().width())
        .max()
        .unwrap_or(0)
        .max("Ready".width());
    let number_label_width = issues
        .iter()
        .map(|issue| format!("#{}", issue.issue.number).width())
        .max()
        .unwrap_or(0)
        .max("番号".width());
    let mut number_width = number_label_width;
    if !issues.is_empty() {
        number_width += 1 + "🌿".width();
    }
    number_width = number_width.max("番号↓".width());
    let status_width = issues
        .iter()
        .filter_map(|issue| issue.issue.details.as_ref())
        .map(|details| status_label(details.status).width())
        .max()
        .unwrap_or(0)
        .max("Status".width());
    let date_width = "YYYY-MM-DD".width();
    let borders_and_padding = TABLE_COLUMNS * 3 + 1;
    let fixed_width = importance_width
        + ready_width
        + number_width
        + status_width
        + date_width
        + borders_and_padding;
    let minimum_variable = "Author↓".width() + "Assignees".width() + "Issues".width();
    if width < fixed_width + minimum_variable {
        return Err(DisplayError::TerminalWidthTooSmall { width });
    }
    let spare = width - fixed_width - minimum_variable;
    let author_width = issues
        .iter()
        .filter_map(|issue| issue.issue.details.as_ref())
        .filter_map(|details| details.author.as_deref())
        .map(UnicodeWidthStr::width)
        .max()
        .unwrap_or(0)
        .clamp("Author↓".width(), "Author↓".width() + spare / 4);
    let assignees_width = issues
        .iter()
        .filter_map(|issue| issue.issue.details.as_ref())
        .map(|details| details.assignees.join(", ").width())
        .max()
        .unwrap_or(0)
        .clamp("Assignees".width(), "Assignees".width() + spare / 4);
    Ok([
        importance_width,
        ready_width,
        number_width,
        status_width,
        author_width,
        assignees_width,
        date_width,
        width - fixed_width - author_width - assignees_width,
    ])
}

fn table_header(
    widths: [usize; TABLE_COLUMNS],
    sort: IssueSort,
    line: usize,
) -> (String, Vec<SortRegion>) {
    let headers = [
        ("重要度", Some(SortColumn::Importance)),
        ("Ready", None),
        ("番号", Some(SortColumn::Number)),
        ("Status", None),
        ("Author", Some(SortColumn::Author)),
        ("Assignees", None),
        ("日付", Some(SortColumn::CreatedAt)),
        ("Issues", None),
    ];
    let labels = headers.map(|(label, column)| {
        if column == Some(sort.column) {
            format!("{label}{}", if sort.descending { "↓" } else { "↑" })
        } else {
            label.to_owned()
        }
    });
    let mut x_start = 2;
    let mut sort_headers = Vec::new();
    for ((_, column), width) in headers.into_iter().zip(widths) {
        if let Some(column) = column {
            sort_headers.push(SortRegion {
                column,
                x_start,
                x_end: x_start + width + 1,
                line,
            });
        }
        x_start += width + 3;
    }
    (
        table_row(labels.each_ref().map(String::as_str), widths, false),
        sort_headers,
    )
}

fn render_issue(
    ranked: &RankedIssue,
    details: &crate::model::IssueDetails,
    widths: [usize; TABLE_COLUMNS],
    branches: &Result<BTreeSet<u64>, String>,
    first_line: usize,
) -> (Vec<String>, IssueRegion) {
    let assignees = if details.assignees.is_empty() {
        "-".to_owned()
    } else {
        details.assignees.join(", ")
    };
    let cells = [
        vec![ranked.score.to_string()],
        vec![ranked.readiness.label().to_owned()],
        vec![branch_number_cell(
            ranked.issue.number,
            widths[2] - 1 - "🌿".width(),
            branches,
        )],
        vec![status_label(details.status).to_owned()],
        wrap_line(details.author.as_deref().unwrap_or("-"), widths[4]),
        wrap_line(&assignees, widths[5]),
        vec![details.created_at.jst_date.clone()],
        ranked
            .issue
            .title
            .lines()
            .flat_map(|line| wrap_line(line, widths[7]))
            .collect(),
    ];
    let height = cells.iter().map(Vec::len).max().unwrap_or(0);
    let mut rows = Vec::new();
    let mut highlighted = Vec::new();
    for row in 0..height {
        let values = cells
            .each_ref()
            .map(|cell| cell.get(row).map_or("", String::as_str));
        rows.push(table_row(values, widths, false));
        highlighted.push(table_row(values, widths, true));
    }
    (
        rows,
        IssueRegion {
            lines: first_line..first_line + height,
            highlighted,
        },
    )
}

pub(crate) fn render_issue_table(
    issues: &[RankedIssue],
    width: usize,
    branches: &Result<BTreeSet<u64>, String>,
    sort: IssueSort,
) -> Result<RenderedTable, DisplayError> {
    let details = issues
        .iter()
        .map(|issue| {
            issue
                .issue
                .details
                .as_ref()
                .ok_or(DisplayError::MissingIssueDetails)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let widths = table_widths(issues, width)?;
    let mut lines = wrap_line("重要度: 0（低）〜4（高）", width)
        .into_iter()
        .map(|line| pad_cell(&line, width))
        .collect::<Vec<_>>();
    lines.push(horizontal_rule('┌', '┬', '┐', widths));
    let header_line = lines.len();
    let (header, sort_headers) = table_header(widths, sort, header_line);
    lines.push(header);
    if issues.is_empty() {
        lines.push(horizontal_rule('└', '┴', '┘', widths));
        return Ok(RenderedTable {
            text: lines.join("\n"),
            header_line,
            issues: Vec::new(),
            branch_errors: branch_errors(branches, width),
            sort_headers,
        });
    }
    lines.push(horizontal_rule('├', '┼', '┤', widths));
    let mut issue_regions = Vec::new();
    for (issue_index, (ranked, details)) in issues.iter().zip(details).enumerate() {
        let (rows, region) = render_issue(ranked, details, widths, branches, lines.len());
        lines.extend(rows);
        issue_regions.push(region);
        if issue_index + 1 < issues.len() {
            lines.push(horizontal_rule('├', '┼', '┤', widths));
        }
    }
    lines.push(horizontal_rule('└', '┴', '┘', widths));
    debug_assert!(lines.iter().all(|line| line.width() == width));
    Ok(RenderedTable {
        text: lines.join("\n"),
        header_line,
        issues: issue_regions,
        branch_errors: branch_errors(branches, width),
        sort_headers,
    })
}

fn branch_errors(branches: &Result<BTreeSet<u64>, String>, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    if let Err(reason) = branches {
        for line in format!("ブランチ確認不能: {reason}").lines() {
            lines.extend(wrap_line(line, width));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_status_between_number_and_author_without_a_sort_region() {
        let statuses = [
            (Some(IssueStatus::Backlog), "Backlog"),
            (Some(IssueStatus::Todo), "Todo"),
            (Some(IssueStatus::InProgress), "In-progress"),
            (Some(IssueStatus::InReview), "In-Review"),
            (None, "-"),
        ];
        let issues = statuses.map(|(status, _)| {
            let mut ranked = issue(42, "issue title", "");
            ranked.issue.details = Some(crate::model::IssueDetails {
                status,
                ..crate::model::test_issue_details()
            });
            ranked
        });
        let sort = IssueSort {
            column: SortColumn::Author,
            descending: false,
        };
        let table = render_issue_table(&issues, 90, &Ok(BTreeSet::new()), sort)
            .expect("the status column fits the terminal");
        assert!(table.text.lines().all(|line| line.width() == 90));
        let header = table.text.lines().nth(2).expect("the table has a header");
        assert!(
            header
                .split('│')
                .map(str::trim)
                .skip(3)
                .take(3)
                .eq(["番号", "Status", "Author↑"])
        );
        let status_start = header
            .split_inclusive('│')
            .take(4)
            .map(UnicodeWidthStr::width)
            .sum::<usize>();
        let status_end = status_start + header.split('│').nth(4).unwrap_or("").width();
        assert_eq!(table.sort_headers.len(), 4);
        assert!(
            table
                .sort_headers
                .iter()
                .all(|region| region.x_end <= status_start || region.x_start > status_end)
        );
        for (region, (_, expected)) in table.issues.iter().zip(statuses) {
            let row = table
                .text
                .lines()
                .nth(region.lines.start)
                .expect("issue row");
            assert_eq!(row.split('│').nth(4).map(str::trim), Some(expected));
        }
    }

    #[test]
    fn renders_wrapped_metadata_jst_and_sort_directions_without_control_sequences() {
        let mut ranked = issue(42, "title", "body");
        let mut details = crate::model::test_issue_details();
        details.author = Some("long_author_\x1b[31m日本語".into());
        details.assignees = vec![
            "alice".into(),
            "long_assignee_\x1b[31m".into(),
            "zoe".into(),
        ];
        ranked.issue.details = Some(details);
        let sort = IssueSort {
            column: SortColumn::Author,
            descending: false,
        };
        let table = render_issue_table(&[ranked], 100, &Ok(BTreeSet::new()), sort);
        assert!(table.is_ok());
        let Ok(table) = table else { return };
        assert!(table.text.contains("Author↑"));
        assert!(table.text.contains("2026-10-23"));
        assert!(table.text.lines().all(|line| line.width() == 100));
        assert!(
            !table
                .text
                .chars()
                .any(|character| character.is_control() && character != '\n')
        );
        let mut author = String::new();
        let mut assignees = String::new();
        for region in &table.issues {
            for line in table
                .text
                .lines()
                .skip(region.lines.start)
                .take(region.lines.len())
            {
                author.push_str(line.split('│').nth(5).unwrap_or("").trim());
                assignees.push_str(line.split('│').nth(6).unwrap_or("").trim());
            }
        }
        assert_eq!(author.replace(' ', ""), "long_author_[31m日本語");
        assert_eq!(assignees.replace(' ', ""), "alice,long_assignee_[31m,zoe");
        let unassigned = render_issue_table(
            &[issue(1, "title", "")],
            100,
            &Ok(BTreeSet::new()),
            IssueSort::default(),
        );
        assert!(unassigned.is_ok());
        let Ok(unassigned) = unassigned else { return };
        assert!(unassigned.text.contains("重要度↓"));
        assert!(
            unassigned
                .issues
                .first()
                .and_then(|region| unassigned.text.lines().nth(region.lines.start))
                .and_then(|line| line.split('│').nth(6))
                .is_some_and(|cell| cell.trim() == "-")
        );
    }

    #[test]
    fn search_field_keeps_unicode_tail_placeholder_and_cursor_in_bounds() {
        for width in [33, 40, 60, 100] {
            for query in [
                String::new(),
                " ".into(),
                "日本🙂".into(),
                format!("{}末尾🙂", "長い検索語".repeat(20)),
            ] {
                let (line, cursor) = render_search_input(&query, width);
                let visible = line
                    .replace("\x1b[7m", "")
                    .replace("\x1b[27m", "")
                    .replace("\x1b[1m", "")
                    .replace("\x1b[22m", "")
                    .replace("\x1b[90m", "")
                    .replace("\x1b[39m", "");
                assert_eq!(visible.width(), width);
                assert!(!visible.chars().any(char::is_control));
                assert!(visible.starts_with("Keywords> [ "));
                assert!(visible.ends_with(SEARCH_BUTTON));
                assert_eq!(line.contains("\x1b[90m"), query.is_empty());
                assert!(cursor < search_button_start(width));
                if query.ends_with("末尾🙂") && width >= 40 {
                    assert!(visible.contains("末尾🙂"));
                }
                if query.is_empty() {
                    assert_eq!(cursor, 13);
                }
            }
        }
    }

    #[test]
    fn renders_json_without_terminal_sanitizing_or_score_rounding() {
        let repository = RepositoryRef {
            owner: "owner".into(),
            repo: "repo".into(),
        };
        for body in ["", "本文\n\"引用\"\t\u{1b}"] {
            for (prefix, branch_name) in [
                ("refactor", "refactor/issue-42"),
                ("fix", "fix/issue-42"),
                ("feat", "feat/issue-42"),
                ("chore", "chore/issue-42"),
                ("docs", "docs/issue-42"),
            ] {
                let mut ranked = issue(42, "タイトル🙂", body);
                ranked.score = 3.612_345;
                ranked.prefix = prefix.to_owned();
                ranked.issue.details = Some(crate::model::IssueDetails {
                    status: Some(IssueStatus::Todo),
                    ..crate::model::test_issue_details()
                });
                let output = render_next_json(&repository, Some(&ranked));
                assert!(output.is_ok());
                let Ok(output) = output else { return };
                assert!(!output.chars().any(char::is_control));
                let expected = serde_json::json!({
                    "repository": "owner/repo",
                    "number": 42,
                    "title": "タイトル🙂",
                    "body": body,
                    "score": 3.612_345,
                    "readiness": "Yes",
                    "branch_name": branch_name,
                });
                assert!(matches!(serde_json::from_str::<serde_json::Value>(&output),
                    Ok(value) if value == expected));
            }
        }
        assert!(matches!(render_next_json(&repository, None), Ok(output) if output == "null"));
    }

    #[test]
    fn search_dialog_fits_five_content_rows_and_keeps_close_clickable() {
        for height in [7, 11, 24, 40] {
            let dialog = Dialog::search(100, height);
            assert!(dialog.is_ok());
            let Ok(dialog) = dialog else { return };
            let lines = dialog.lines(0);
            assert_eq!(lines.len(), 7);
            assert_eq!(dialog.rows, 1);
            assert_eq!(dialog.top, (height - 7) / 2 + 1);
            assert_eq!(dialog.button_y, dialog.top + 5);
            assert!(lines.get(1).is_some_and(|line| line.contains("Search")));
            for row in [2, 4] {
                assert_eq!(lines.get(row), Some(&format!("│{}│", " ".repeat(73))));
            }
            assert!(lines.get(5).is_some_and(|line| line.contains(CLOSE_BUTTON)));
            assert_eq!(dialog.button_at(dialog.left + 2, dialog.button_y), Some(0));
            assert_eq!(dialog.button_at(dialog.left + 2, dialog.top + 3), None);
        }
        assert!(Dialog::search(100, 6).is_err());
        assert!(Dialog::search(49, 24).is_err());
    }

    #[test]
    fn issue_heading_colors_follow_wrapped_text_and_stop_at_the_border() {
        let blue = "\x1b[38;2;97;175;239m";
        let red = "\x1b[38;2;224;108;117m";
        let reset = "\x1b[39m";
        for prefix in ["#", "##", "###"] {
            let body = format!(
                "{prefix} {}\x1b[31m\n#42\n#### text\nx # text",
                "日".repeat(16)
            );
            let dialog = Dialog::issue(34, 11, "#42 title", &body, "fix/issue-42").expect("fits");
            for scroll in 0..=dialog.max_scroll() {
                let line = dialog.lines(scroll).remove(3);
                let plain = line.replace(blue, "").replace(red, "").replace(reset, "");
                assert_eq!(plain.width(), dialog.width);
                assert!(!line.contains("\x1b[31m"));
                match scroll {
                    0 => assert!(line.starts_with(&format!("│ {blue}{prefix}{red} 日"))),
                    1 => assert!(line.starts_with(&format!("│ {red}日"))),
                    _ => assert!(!line.contains('\x1b')),
                }
                assert_eq!(line.contains(reset), scroll < 2);
            }
        }
    }

    #[test]
    fn dialog_dimensions_fixed_buttons_and_unicode_content_stay_in_bounds() {
        for (width, height) in [(34, 11), (80, 24), (101, 31), (120, 40)] {
            let dialog = Dialog::new(
                width,
                height,
                "本文\x1b[31m",
                &"日本語🙂\x1b[31m\n".repeat(100),
                &[CLOSE_BUTTON, CREATE_BUTTON],
            )
            .expect("dialog fits the supported terminal dimensions");
            assert_eq!(dialog.width, width - 4);
            assert_eq!(dialog.lines(0).len(), height - 4);
            assert_eq!((dialog.left, dialog.top), (3, 3));
            for scroll in [0, dialog.max_scroll()] {
                let lines = dialog.lines(scroll);
                assert!(lines.iter().all(|line| {
                    line.replace("\x1b[7m", "").replace("\x1b[27m", "").width() == dialog.width
                }));
                assert!(!lines.join("").contains("\x1b[31m"));
                assert!(
                    lines
                        .get(dialog.button_y - dialog.top)
                        .is_some_and(|line| line.contains(CREATE_BUTTON))
                );
            }
            assert_dialog_button_bounds(&dialog);
        }
        assert!(Dialog::new(33, 24, "", "", &[CLOSE_BUTTON]).is_err());
        assert!(Dialog::new(80, 10, "", "", &[CLOSE_BUTTON]).is_err());
    }

    fn assert_dialog_button_bounds(dialog: &Dialog) {
        let close = dialog.left + 2;
        assert_eq!(dialog.button_at(close, dialog.button_y), Some(0));
        assert_eq!(
            dialog.button_at(close + CLOSE_BUTTON.len() - 1, dialog.button_y),
            Some(0)
        );
        assert_eq!(
            dialog.button_at(close + CLOSE_BUTTON.len(), dialog.button_y),
            None
        );
        assert_eq!(
            dialog.button_at(close + CLOSE_BUTTON.len() + 1, dialog.button_y),
            Some(1)
        );
        assert!(dialog.content_contains(close, dialog.top + 3));
        assert!(!dialog.content_contains(close, dialog.button_y));
    }

    #[test]
    fn help_wrap_preserves_indentation_words_and_styles() {
        let rows = wrap_help("  \x1b[1mAB 日本語🌿\x1b[4mXYZ\n  続き\x1b[0m!", 10);
        assert_eq!(
            rows.iter()
                .map(|row| (row.text.as_str(), row.width))
                .collect::<Vec<_>>(),
            [
                ("  \x1b[0;1mAB\x1b[0m", 4),
                ("  \x1b[0;1m日本語🌿\x1b[0m", 10),
                ("  \x1b[0;1;4mXYZ\x1b[0m", 5),
                ("  \x1b[0;1;4m続き\x1b[0m!", 7),
            ]
        );
    }

    #[test]
    fn embedded_help_fits_the_dialog_at_supported_widths() {
        for width in [34, 80, 120] {
            let dialog = Dialog::help(width, 24);
            assert!(dialog.is_ok());
            let Ok(dialog) = dialog else {
                return;
            };
            let first = dialog.lines(0).join("\n");
            assert!(first.contains("\x1b[0;1mgh-issues-triage(1)\x1b[0m"));
            assert!(first.contains("\x1b[0;1mNAME\x1b[0m"));
            assert!(first.contains("\x1b[0;1mSYNOPSIS\x1b[0m"));
            for text in [
                "一覧画面の操作",
                "\x1b[0;4mh\x1b[0m",
                "🌿",
                "事前調査が必要",
            ] {
                assert!(dialog.content.iter().any(|row| row.text.contains(text)));
            }
            let last = dialog.lines(dialog.max_scroll()).join("\n");
            assert!(last.contains("\x1b[0;4mgh-issues-triage(1)\x1b[0m"));
            for scroll in 0..=dialog.max_scroll() {
                for row in dialog.lines(scroll) {
                    let plain = ["0", "0;1", "0;4", "0;1;4", "7", "27"]
                        .iter()
                        .fold(row, |row, code| row.replace(&format!("\x1b[{code}m"), ""));
                    assert_eq!(plain.width(), dialog.width);
                }
            }
        }
    }

    #[test]
    fn list_rows_use_natural_title_height_and_exclude_body_and_actions() {
        let title = "長いタイトル🙂".repeat(40);
        let table = render_issue_table(
            &[issue(42, &title, "本文だけの秘密"), issue(7, "next", "")],
            100,
            &Ok(BTreeSet::new()),
            IssueSort::default(),
        );
        assert!(table.is_ok());
        let Ok(table) = table else {
            return;
        };
        assert!(table.issues.first().is_some_and(|row| row.lines.len() > 10));
        assert!(!table.text.contains("本文だけの秘密"));
        assert!(!table.text.contains("Branch:"));
        assert!(!table.text.contains("Create branch"));
        assert!(table.text.lines().all(|line| line.width() == 100));
    }

    fn issue(number: u64, title: &str, body: &str) -> RankedIssue {
        RankedIssue {
            issue: crate::model::Issue {
                details: Some(crate::model::test_issue_details()),
                number,
                title: title.to_owned(),
                body: body.to_owned(),
            },
            score: 3.6,
            prefix: "fix".to_owned(),
            readiness: crate::model::Readiness::Yes,
        }
    }

    #[test]
    fn wraps_unicode_newlines_and_renders_empty_table() {
        let issue = issue(42, "タイトル🙂", "本文\n長い日本語");
        for width in [90, 100, 120] {
            assert!(matches!(
                render_table(std::slice::from_ref(&issue), width),
                Ok(output) if output.lines().all(|line| line.width() == width)
            ));
        }
        assert!(matches!(
            render_table(std::slice::from_ref(&issue), 100),
            Ok(output) if output.contains("タイトル") && !output.contains("本文")
        ));
        assert!(matches!(render_table(&[], 100), Ok(output)
            if output.lines().count() == 4
                && output.contains("Ready")
                && output.lines().next().is_some_and(|line| line.trim() == "重要度: 0（低）〜4（高）")));
        assert!(render_table(&[], 10).is_err());
        assert!(render_table(std::slice::from_ref(&issue), 36).is_err());
    }

    #[test]
    fn displays_all_readiness_values_only_on_the_first_line() {
        use crate::model::Readiness;
        let issues = [
            Readiness::Yes,
            Readiness::NeedsInformation,
            Readiness::NeedsInvestigation,
        ]
        .map(|readiness| {
            let mut issue = issue(42, "タイトル🙂", "本文\n続き");
            issue.readiness = readiness;
            issue
        });
        for width in [100, 120] {
            let table = render_issue_table(
                &issues,
                width,
                &Ok(BTreeSet::from([42])),
                IssueSort::default(),
            );
            assert!(table.is_ok());
            let Ok(table) = table else { return };
            assert!(table.text.lines().all(|line| line.width() == width));
            for (ranked, region) in issues.iter().zip(&table.issues) {
                for (offset, line) in table
                    .text
                    .lines()
                    .skip(region.lines.start)
                    .take(region.lines.len())
                    .enumerate()
                {
                    assert_eq!(
                        line.split('│').nth(2).map(str::trim),
                        Some(if offset == 0 {
                            ranked.readiness.label()
                        } else {
                            ""
                        })
                    );
                }
            }
        }
        assert!(matches!(
            render_table(&issues, 50),
            Err(DisplayError::TerminalWidthTooSmall { width: 50 })
        ));
    }

    #[test]
    fn sanitizes_control_characters_before_width_calculation() {
        let unsafe_input = issue(42, "title\u{1b}[31m", "line\r\t");
        let safe_input = issue(42, "title [31m", "line  ");
        let unsafe_table = render_issue_table(
            &[unsafe_input],
            100,
            &Ok(BTreeSet::new()),
            IssueSort::default(),
        );
        let safe_table = render_issue_table(
            &[safe_input],
            100,
            &Ok(BTreeSet::new()),
            IssueSort::default(),
        );
        assert!(
            matches!((unsafe_table, safe_table), (Ok(unsafe_table), Ok(safe_table))
            if !unsafe_table.text.chars().any(|character| character.is_control() && character != '\n')
                && unsafe_table.text.lines().all(|line| line.width() == 100)
                && unsafe_table.text.contains("title [31m")
                && unsafe_table.text == safe_table.text)
        );
    }

    #[test]
    fn aligns_branch_states_and_keeps_errors_outside_issue_regions() {
        let issues = [
            issue(4, "first", "body"),
            issue(42, "next", ""),
            issue(420, "last", ""),
        ];
        for width in [90, 100, 120] {
            let table = render_issue_table(
                &issues,
                width,
                &Ok(BTreeSet::from([4, 420])),
                IssueSort::default(),
            );
            assert!(table.is_ok());
            let Ok(table) = table else { return };
            let numbers = table
                .issues
                .iter()
                .filter_map(|region| {
                    table
                        .text
                        .lines()
                        .nth(region.lines.start)?
                        .split('│')
                        .nth(3)
                })
                .collect::<Vec<_>>();
            assert_eq!(numbers, [" #4   🌿 ", " #42     ", " #420 🌿 "]);
            assert!(table.text.lines().all(|line| line.width() == width));
            assert_eq!(table.branch_errors, [] as [String; 0]);
            for (index, region) in table.issues.iter().enumerate() {
                let lines = table.lines(Some(index));
                assert!(
                    lines
                        .get(region.lines.start)
                        .is_some_and(|line| line.contains("\x1b[30;104m"))
                );
            }
            let unknown = render_issue_table(
                &issues,
                width,
                &Err("root missing\n\x1b[31m".into()),
                IssueSort::default(),
            );
            assert!(unknown.is_ok());
            let Ok(unknown) = unknown else { return };
            for region in &unknown.issues {
                assert!(
                    unknown
                        .text
                        .lines()
                        .nth(region.lines.start)
                        .is_some_and(|line| line
                            .split('│')
                            .nth(3)
                            .is_some_and(|cell| cell.contains('?')))
                );
            }
            assert!(
                unknown
                    .branch_errors
                    .concat()
                    .contains("ブランチ確認不能: root missing [31m")
            );
            assert!(
                unknown
                    .branch_errors
                    .iter()
                    .all(|line| line.width() <= width && !line.chars().any(char::is_control))
            );
        }
        let empty = render_issue_table(&[], 100, &Err("root missing".into()), IssueSort::default());
        assert!(empty.is_ok());
        let Ok(empty) = empty else { return };
        assert_eq!(
            empty.branch_errors.concat(),
            "ブランチ確認不能: root missing"
        );
    }

    #[test]
    fn highlights_issue_cells_and_preserves_borders() {
        let table = render_issue_table(
            &[
                issue(42, "タイトル│🙂", "本文\n\x1b[31m"),
                issue(43, "next", "body"),
            ],
            90,
            &Ok(BTreeSet::new()),
            IssueSort::default(),
        )
        .expect("the issue table fits the terminal");
        let plain = table.text.lines().map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(table.lines(None), plain);
        for (selected, region) in table.issues.iter().enumerate() {
            let highlighted = table.lines(Some(selected));
            for (line_index, (line, original)) in highlighted.iter().zip(&plain).enumerate() {
                if region.lines.contains(&line_index) {
                    assert_eq!(line.matches("\x1b[30;104m").count(), 8);
                    assert_eq!(line.matches("\x1b[39;49m").count(), 8);
                    assert!(line.starts_with("│\x1b[30;104m "));
                    assert!(line.ends_with(" \x1b[39;49m│"));
                    assert_eq!(line.matches("\x1b[39;49m│").count(), 8);
                    let uncolored = line.replace("\x1b[30;104m", "").replace("\x1b[39;49m", "");
                    assert_eq!(&uncolored, original);
                    assert_eq!(uncolored.width(), 90);
                } else {
                    assert_eq!(line, original);
                }
            }
        }
        assert!(plain.iter().any(|line| line.contains("│🙂")));
    }

    #[test]
    fn empty_table_renders_without_highlighting() {
        let empty = render_issue_table(&[], 100, &Ok(BTreeSet::new()), IssueSort::default())
            .expect("the empty table fits the terminal");
        assert!(empty.issues.is_empty());
        assert_eq!(empty.lines(None).join("\n"), empty.text);
    }
}
