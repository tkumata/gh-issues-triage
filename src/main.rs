use std::{
    collections::BTreeSet,
    env,
    fmt::{self, Display, Formatter},
    io::{self, IsTerminal, Read, Write},
    process,
    time::Duration,
};

use reqwest::blocking::Client;

mod auth;
mod branch;
mod cli;
mod credentials;
mod github;
mod jev;
mod model;
mod presentation;

use auth::AuthError;
use cli::{Command, USAGE, parse_args, parse_repository};
use credentials::CredentialError;
use github::{GithubError, fetch_all_issues, fetch_issues};
use jev::{JevError, triage_issues, typesafe_api_key};
use model::{
    Issue, IssueSort, IssueStatus, IssueSummary, RankedIssue, RepositoryRef, SortColumn,
    branch_name, next_ready_issue, search_issues,
};
use presentation::{
    CLOSE_BUTTON, CREATE_BUTTON, Dialog, DisplayError, LIST_BUTTONS, RenderedTable,
    SUMMARY_HEADER_LINE, SummaryTable, render_all_issues, render_issue_table, render_next_json,
    render_search_input, render_search_results, search_button_start, style_table_line,
    terminal_dimensions, terminal_width,
};

const USER_AGENT: &str = "gh-issues-triage/0.1.0";
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug)]
enum AppError {
    Auth(AuthError),
    TokenRefresh(AuthError),
    DeviceFlow(AuthError),
    Credential(CredentialError),
    Github(GithubError),
    Jev(JevError),
    Display(DisplayError),
    Json(serde_json::Error),
    Output(io::Error),
    Interaction(String),
}

impl From<AuthError> for AppError {
    fn from(error: AuthError) -> Self {
        Self::Auth(error)
    }
}
impl From<GithubError> for AppError {
    fn from(error: GithubError) -> Self {
        Self::Github(error)
    }
}
impl From<CredentialError> for AppError {
    fn from(error: CredentialError) -> Self {
        Self::Credential(error)
    }
}
impl From<JevError> for AppError {
    fn from(error: JevError) -> Self {
        Self::Jev(error)
    }
}
impl From<DisplayError> for AppError {
    fn from(error: DisplayError) -> Self {
        Self::Display(error)
    }
}

impl Display for AppError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auth(error) => Display::fmt(error, formatter),
            Self::TokenRefresh(error) => write!(formatter, "GitHub token refresh failed: {error}"),
            Self::DeviceFlow(error) => {
                write!(formatter, "GitHub device authorization failed: {error}")
            }
            Self::Credential(error) => Display::fmt(error, formatter),
            Self::Github(error) => Display::fmt(error, formatter),
            Self::Jev(error) => Display::fmt(error, formatter),
            Self::Display(error) => Display::fmt(error, formatter),
            Self::Json(error) => write!(formatter, "cannot serialize JSON: {error}"),
            Self::Output(error) => write!(formatter, "cannot write output: {error}"),
            Self::Interaction(error) => formatter.write_str(error),
        }
    }
}

fn http_client() -> Result<Client, AuthError> {
    Client::builder()
        .timeout(HTTP_TIMEOUT)
        .user_agent(USER_AGENT)
        .build()
        .map_err(|_| AuthError::HttpRequest { timeout: false })
}

fn device_authorize(
    client: &Client,
    notice: &mut dyn Write,
) -> Result<credentials::Credentials, AppError> {
    credentials::ensure_available()?;
    let client_id = auth::client_id().map_err(AppError::DeviceFlow)?;
    let device = auth::request_device_code(client, &client_id).map_err(AppError::DeviceFlow)?;
    writeln!(
        notice,
        "Open {} and enter code {}",
        device.verification_uri, device.user_code
    )
    .map_err(AppError::Output)?;
    notice.flush().map_err(AppError::Output)?;
    let tokens =
        auth::poll_access_token(client, &client_id, &device).map_err(AppError::DeviceFlow)?;
    let credentials = credentials::Credentials {
        access_token: tokens.access_token,
        refresh_token: tokens.refresh_token,
    };
    Ok(credentials)
}

struct CredentialRenewal<Refresh, Authorize> {
    refresh: Refresh,
    authorize: Authorize,
}

fn fetch_authenticated_issues<T>(
    stored: Option<&credentials::Credentials>,
    notice: &mut dyn Write,
    mut fetch: impl FnMut(&str) -> Result<T, GithubError>,
    renewal: CredentialRenewal<
        impl FnOnce(&str) -> Result<auth::TokenSet, AuthError>,
        impl FnOnce(&mut dyn Write) -> Result<credentials::Credentials, AppError>,
    >,
    save: impl FnOnce(&credentials::Credentials) -> Result<(), CredentialError>,
) -> Result<T, AppError> {
    let CredentialRenewal { refresh, authorize } = renewal;
    let refresh_token = if let Some(stored) = stored {
        match fetch(&stored.access_token) {
            Ok(issues) => return Ok(issues),
            Err(GithubError::HttpStatus { status: 401 }) => stored.refresh_token.as_deref(),
            Err(error) => return Err(error.into()),
        }
    } else {
        None
    };
    let renewed = if let Some(refresh_token) = refresh_token {
        match refresh(refresh_token) {
            Ok(tokens) => credentials::Credentials {
                access_token: tokens.access_token,
                refresh_token: tokens.refresh_token,
            },
            Err(AuthError::Failure(auth::AuthFailure::BadRefreshToken)) => authorize(notice)?,
            Err(AuthError::Failure(auth::AuthFailure::IncorrectClientCredentials)) => {
                writeln!(
                    notice,
                    "GitHub rejected client credentials during token refresh; device authorization is required."
                )
                .map_err(AppError::Output)?;
                notice.flush().map_err(AppError::Output)?;
                authorize(notice)?
            }
            Err(error) => return Err(AppError::TokenRefresh(error)),
        }
    } else {
        authorize(notice)?
    };
    save(&renewed)?;
    Ok(fetch(&renewed.access_token)?)
}

fn load_authenticated_issues<T>(
    client: &Client,
    notice: &mut impl Write,
    fetch: impl FnMut(&str) -> Result<T, GithubError>,
) -> Result<T, AppError> {
    let stored = match credentials::load_credentials() {
        Ok(credentials) => Some(credentials),
        Err(CredentialError::NotLoggedIn) => None,
        Err(error) => return Err(AppError::Credential(error)),
    };
    fetch_authenticated_issues(
        stored.as_ref(),
        notice,
        fetch,
        CredentialRenewal {
            refresh: |refresh_token: &str| {
                let client_id = auth::client_id()?;
                auth::refresh_access_token(client, &client_id, refresh_token)
            },
            authorize: |notice: &mut dyn Write| device_authorize(client, notice),
        },
        credentials::save_credentials,
    )
}

fn load_ranked_issues(
    repository: &RepositoryRef,
    notice: &mut impl Write,
    include_details: bool,
    status: Option<IssueStatus>,
) -> Result<Vec<RankedIssue>, AppError> {
    let client = http_client()?;
    let issues = load_authenticated_issues(&client, notice, |token| {
        fetch_issues(&client, token, repository, include_details, status)
    })?;
    rank_issues(&client, issues)
}

fn rank_issues(client: &Client, issues: Vec<Issue>) -> Result<Vec<RankedIssue>, AppError> {
    if issues.is_empty() {
        Ok(triage_issues(client, "", issues)?)
    } else {
        Ok(triage_issues(client, &typesafe_api_key()?, issues)?)
    }
}

fn run_all_issues() -> Result<(), AppError> {
    let client = http_client()?;
    let (issues, access_token) = load_authenticated_issues(&client, &mut io::stderr(), |token| {
        Ok((fetch_all_issues(&client, token)?, token.to_owned()))
    })?;
    let interactive = io::stdin().is_terminal() && io::stdout().is_terminal();
    if !interactive || issues.is_empty() {
        let width = interactive.then(terminal_width).transpose()?;
        let table = render_all_issues(&issues, width)?;
        return write_table(&table.text, SUMMARY_HEADER_LINE);
    }

    let mut terminal = TerminalMode::enter().map_err(AppError::Interaction)?;
    let mut session = TerminalSession::start().map_err(AppError::Interaction)?;
    let mut scroll = 0;
    while let Some(repository) = browse_repositories(&mut session, &issues, &mut scroll)? {
        let repository = parse_repository(repository).map_err(AppError::Interaction)?;
        write_line(
            &mut session.stdout,
            "\x1b[2J\x1b[HLoading repository issues...",
        )?;
        let issues = fetch_issues(&client, &access_token, &repository, true, None)?;
        let ranked = rank_issues(&client, issues)?;
        let exit = browse_issues(
            &mut session,
            &repository,
            &ranked,
            terminal_dimensions()?,
            true,
        )
        .map_err(AppError::Interaction)?;
        if exit == ListExit::Quit {
            break;
        }
    }
    terminal.restore().map_err(AppError::Interaction)
}

fn run_repository(repository: &RepositoryRef, status: Option<IssueStatus>) -> Result<(), AppError> {
    let ranked = load_ranked_issues(repository, &mut io::stdout(), true, status)?;
    if ranked.is_empty() {
        let table = render_issue_table(
            &ranked,
            terminal_width()?,
            &Ok(BTreeSet::new()),
            IssueSort::default(),
        )?;
        return write_table(&table.text, table.header_line);
    }
    let dimensions = terminal_dimensions()?;
    let mut terminal = TerminalMode::enter().map_err(AppError::Interaction)?;
    let mut session = TerminalSession::start().map_err(AppError::Interaction)?;
    browse_issues(&mut session, repository, &ranked, dimensions, false)
        .map_err(AppError::Interaction)?;
    terminal.restore().map_err(AppError::Interaction)
}

fn write_next_json(
    repository: &RepositoryRef,
    ranked: &[RankedIssue],
    output: &mut impl Write,
) -> Result<(), AppError> {
    let json = render_next_json(repository, next_ready_issue(ranked)).map_err(AppError::Json)?;
    write_line(output, &json)
}

fn write_line(output: &mut impl Write, text: &str) -> Result<(), AppError> {
    writeln!(output, "{text}").map_err(AppError::Output)?;
    output.flush().map_err(AppError::Output)
}

fn write_table(text: &str, header_line: usize) -> Result<(), AppError> {
    let mut output = io::stdout().lock();
    if !output.is_terminal() {
        return write_line(&mut output, text);
    }
    for (index, line) in text.lines().enumerate() {
        let line = style_table_line(line, index == header_line);
        writeln!(output, "{line}").map_err(AppError::Output)?;
    }
    output.flush().map_err(AppError::Output)
}

fn run_next(repository: &RepositoryRef, status: Option<IssueStatus>) -> Result<(), AppError> {
    let ranked = load_ranked_issues(repository, &mut io::stderr(), false, status)?;
    write_next_json(repository, &ranked, &mut io::stdout().lock())
}

struct TerminalMode {
    original: libc::termios,
    restored: bool,
}

fn raw_terminal(mut settings: libc::termios) -> libc::termios {
    settings.c_lflag &= !(libc::ICANON | libc::ECHO | libc::ISIG);
    settings.c_cc[libc::VMIN] = 0;
    settings.c_cc[libc::VTIME] = 1;
    settings
}

fn empty_terminal_settings() -> libc::termios {
    // SAFETY: termios contains only integer fields and arrays of integers.
    unsafe { std::mem::zeroed() }
}

fn set_terminal_settings(settings: &libc::termios) -> bool {
    let settings = std::ptr::from_ref(settings);
    // SAFETY: settings points to an initialized termios for the duration of the call.
    let result = unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, settings) };
    result == 0
}

impl TerminalMode {
    fn enter() -> Result<Self, String> {
        let mut original = empty_terminal_settings();
        // SAFETY: the pointer refers to a writable termios for the duration of the call.
        if unsafe { libc::tcgetattr(libc::STDIN_FILENO, &raw mut original) } != 0 {
            return Err("interactive terminal is unavailable".to_owned());
        }
        if !set_terminal_settings(&raw_terminal(original)) {
            return Err("cannot enter interactive terminal mode".to_owned());
        }
        Ok(Self {
            original,
            restored: false,
        })
    }

    fn restore(&mut self) -> Result<(), String> {
        let mut stdout = io::stdout();
        let display_result = stdout
            .write_all(TERMINAL_RESTORE.as_bytes())
            .and_then(|()| stdout.flush())
            .map_err(|error| format!("cannot restore terminal display: {error}"));
        let input_restored = set_terminal_settings(&self.original);
        display_result?;
        if !input_restored {
            return Err("cannot restore terminal input mode".to_owned());
        }
        self.restored = true;
        Ok(())
    }
}

impl Drop for TerminalMode {
    fn drop(&mut self) {
        if !self.restored {
            let _ = self.restore();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActionInput {
    Key(u8),
    PasteByte(u8),
    Mouse { x: usize, y: usize },
    Hover { x: usize, y: usize },
    Wheel { x: usize, y: usize, down: bool },
    Continue,
    Quit,
}

#[derive(Default)]
struct SearchState {
    draft: String,
    query: String,
    pending_utf8: Vec<u8>,
}

#[derive(Default)]
struct ListState {
    sort: IssueSort,
    selected: Option<usize>,
    scroll: usize,
}

impl ListState {
    fn sort_by(&mut self, column: SortColumn, visible: &mut [RankedIssue]) {
        self.sort.toggle(column);
        self.sort.apply(visible);
        self.selected = None;
    }

    fn filter_issues(&mut self, issues: &[RankedIssue], query: &str) -> Vec<RankedIssue> {
        let mut visible = search_issues(issues, query);
        self.sort.apply(&mut visible);
        self.selected = None;
        self.scroll = 0;
        visible
    }

    fn update_pointer(
        &mut self,
        input: ActionInput,
        table: &RenderedTable,
        viewport_rows: usize,
        width: usize,
    ) -> bool {
        let (scroll, selected) = match input {
            ActionInput::Wheel { y, .. } if (1..=viewport_rows).contains(&y) => (
                wheel_scroll(
                    input,
                    self.scroll,
                    table.text.lines().count().saturating_sub(viewport_rows),
                ),
                None,
            ),
            ActionInput::Hover { x, y } => (
                self.scroll,
                self.issue_at(table, (x, y), viewport_rows, width),
            ),
            _ => return false,
        };
        let changed = (scroll, selected) != (self.scroll, self.selected);
        self.scroll = scroll;
        self.selected = selected;
        changed
    }

    fn issue_at(
        &self,
        table: &RenderedTable,
        (x, y): (usize, usize),
        viewport_rows: usize,
        width: usize,
    ) -> Option<usize> {
        if !(1..=width).contains(&x) || !(1..=viewport_rows).contains(&y) {
            return None;
        }
        let line = self.scroll.checked_add(y - 1)?;
        table
            .issues
            .iter()
            .position(|issue| issue.lines.contains(&line))
    }
}

impl SearchState {
    fn submit(&mut self) -> io::Result<()> {
        if !self.pending_utf8.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "incomplete UTF-8 input",
            ));
        }
        self.query.clone_from(&self.draft);
        Ok(())
    }

    fn push_byte(&mut self, byte: u8) -> io::Result<()> {
        self.pending_utf8.push(byte);
        match std::str::from_utf8(&self.pending_utf8) {
            Ok(text) => {
                if text.chars().any(char::is_control) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "control character in search input",
                    ));
                }
                self.draft.push_str(text);
                self.pending_utf8.clear();
            }
            Err(error) if error.error_len().is_none() => {}
            Err(error) => return Err(io::Error::new(io::ErrorKind::InvalidData, error)),
        }
        Ok(())
    }

    fn route(&mut self, input: ActionInput) -> io::Result<()> {
        match input {
            ActionInput::PasteByte(b'\t' | b'\r' | b'\n') => self.push_byte(b' ')?,
            ActionInput::Key(8 | 127) => {
                if self.pending_utf8.is_empty() {
                    self.draft.pop();
                } else {
                    self.pending_utf8.clear();
                }
            }
            ActionInput::Key(byte @ (32..=126 | 128..=255))
            | ActionInput::PasteByte(byte @ (32..=126 | 128..=255)) => self.push_byte(byte)?,
            _ => {}
        }
        Ok(())
    }
}

const TERMINAL_RESTORE: &str = "\x1b[22m\x1b[?2004l\x1b[?1003l\x1b[?1000l\x1b[?1006l\x1b[?1049l";
const TERMINAL_ENTER: &str = "\x1b[?1049h\x1b[?1000h\x1b[?1003h\x1b[?1006h\x1b[?2004h";

fn parse_mouse_event(sequence: &str) -> Option<ActionInput> {
    let body = sequence.strip_prefix('<')?.strip_suffix('M')?;
    let mut fields = body.split(';');
    let button = fields.next()?.parse::<u8>().ok()?;
    let x = fields.next()?.parse().ok()?;
    let y = fields.next()?.parse().ok()?;
    if x == 0 || y == 0 || fields.next().is_some() {
        return None;
    }
    match button {
        0 => Some(ActionInput::Mouse { x, y }),
        32..=35 => Some(ActionInput::Hover { x, y }),
        64 | 65 => Some(ActionInput::Wheel {
            x,
            y,
            down: button == 65,
        }),
        _ => None,
    }
}

fn sort_column_for(
    input: ActionInput,
    table: &RenderedTable,
    scroll: usize,
    viewport_rows: usize,
) -> Option<SortColumn> {
    let ActionInput::Mouse { x, y } = input else {
        return None;
    };
    table.sort_headers.iter().find_map(|header| {
        header
            .line
            .checked_sub(scroll)
            .filter(|row| *row < viewport_rows && y == row + 1)
            .filter(|_| (header.x_start..=header.x_end).contains(&x))
            .map(|_| header.column)
    })
}

fn read_byte(reader: &mut impl Read) -> io::Result<Option<u8>> {
    let mut byte = [0];
    Ok((reader.read(&mut byte)? != 0).then_some(byte[0]))
}

#[derive(Default)]
struct InputState {
    escape: Vec<u8>,
    pasting: bool,
}

impl InputState {
    fn read_input(&mut self, reader: &mut impl Read) -> io::Result<ActionInput> {
        loop {
            let Some(byte) = read_byte(reader)? else {
                if self.escape == [0x1b] && !self.pasting {
                    self.escape.clear();
                    return Ok(ActionInput::Key(0x1b));
                }
                return Ok(ActionInput::Continue);
            };
            if byte == 3 && !self.pasting {
                self.escape.clear();
                return Ok(ActionInput::Quit);
            }
            if self.escape.is_empty() && byte != 0x1b {
                return Ok(if self.pasting {
                    ActionInput::PasteByte(byte)
                } else {
                    ActionInput::Key(byte)
                });
            }
            self.escape.push(byte);
            if self.escape.len() == 2 && byte != b'[' {
                self.escape.clear();
                return Ok(ActionInput::Continue);
            }
            if self.escape.len() > 2 && (self.escape.len() >= 32 || (0x40..=0x7e).contains(&byte)) {
                return Ok(self.sequence_action());
            }
        }
    }

    fn sequence_action(&mut self) -> ActionInput {
        let sequence = std::mem::take(&mut self.escape);
        match sequence.as_slice() {
            b"\x1b[200~" => {
                self.pasting = true;
                ActionInput::Continue
            }
            b"\x1b[201~" => {
                self.pasting = false;
                ActionInput::Continue
            }
            _ if self.pasting => ActionInput::Continue,
            _ => sequence
                .strip_prefix(b"\x1b[")
                .and_then(|body| std::str::from_utf8(body).ok())
                .and_then(parse_mouse_event)
                .unwrap_or(ActionInput::Continue),
        }
    }
}

fn wheel_scroll(input: ActionInput, scroll: usize, max_scroll: usize) -> usize {
    match input {
        ActionInput::Wheel { down: true, .. } => scroll.saturating_add(1).min(max_scroll),
        ActionInput::Wheel { down: false, .. } => scroll.saturating_sub(1),
        _ => scroll,
    }
}

const SUMMARY_BUTTON_COUNT: usize = 2;

fn list_action(input: ActionInput, height: usize, button_count: usize) -> Option<u8> {
    let buttons = LIST_BUTTONS.iter().zip(*b"hqs").take(button_count);
    match input {
        ActionInput::Quit => Some(b'q'),
        ActionInput::Key(key) => buttons
            .map(|(_, shortcut)| shortcut)
            .find(|&shortcut| shortcut == key),
        ActionInput::Mouse { x, y } if y == height => {
            let mut start = 1;
            for (button, key) in buttons {
                if (start..start + button.len()).contains(&x) {
                    return Some(key);
                }
                start += button.len() + 1;
            }
            None
        }
        _ => None,
    }
}

fn list_buttons(button_count: usize, dimmed: bool) -> String {
    LIST_BUTTONS
        .iter()
        .take(button_count)
        .map(|button| {
            if dimmed {
                (*button).to_owned()
            } else {
                format!("\x1b[7m{button}\x1b[27m")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

const BACK_BUTTON: &str = "   BACK   ";

#[derive(Clone, Copy)]
struct ListViewport {
    height: usize,
    back: bool,
}

impl ListViewport {
    fn back_clicked(self, input: ActionInput) -> bool {
        self.back
            && matches!(input, ActionInput::Mouse { x, y: 1 } if (1..=BACK_BUTTON.len()).contains(&x))
    }

    fn table_input(self, input: ActionInput) -> ActionInput {
        if !self.back {
            return input;
        }
        match input {
            ActionInput::Mouse { x, y } => ActionInput::Mouse {
                x,
                y: y.saturating_sub(1),
            },
            ActionInput::Hover { x, y } => ActionInput::Hover {
                x,
                y: y.saturating_sub(1),
            },
            ActionInput::Wheel { x, y, down } => ActionInput::Wheel {
                x,
                y: y.saturating_sub(1),
                down,
            },
            _ => input,
        }
    }
}

#[derive(PartialEq, Eq)]
enum ListExit {
    Back,
    Quit,
}

#[derive(Debug, PartialEq, Eq)]
enum DialogResult {
    Closed,
    Primary,
    Quit,
}

fn draw_dialog(stdout: &mut impl Write, dialog: &Dialog, scroll: usize) -> Result<(), String> {
    for (row, line) in dialog.lines(scroll).iter().enumerate() {
        write!(stdout, "\x1b[{};{}H{line}", dialog.top + row, dialog.left)
            .map_err(|error| error.to_string())?;
    }
    stdout.flush().map_err(|error| error.to_string())
}

fn show_dialog(
    dialog: &Dialog,
    stdin: &mut impl Read,
    stdout: &mut impl Write,
    input_state: &mut InputState,
) -> Result<DialogResult, String> {
    let mut scroll = 0;
    draw_dialog(stdout, dialog, scroll)?;
    loop {
        let input = input_state
            .read_input(stdin)
            .map_err(|error| error.to_string())?;
        match input {
            ActionInput::Quit => return Ok(DialogResult::Quit),
            ActionInput::Mouse { x, y } => match dialog.button_at(x, y) {
                Some(0) => return Ok(DialogResult::Closed),
                Some(_) => return Ok(DialogResult::Primary),
                None => {}
            },
            ActionInput::Wheel { x, y, .. } if dialog.content_contains(x, y) => {
                let next_scroll = wheel_scroll(input, scroll, dialog.max_scroll());
                if next_scroll != scroll {
                    scroll = next_scroll;
                    draw_dialog(stdout, dialog, scroll)?;
                }
            }
            _ => {}
        }
    }
}

fn show_search(
    search: &mut SearchState,
    (width, height): (usize, usize),
    stdin: &mut impl Read,
    stdout: &mut impl Write,
    input_state: &mut InputState,
) -> Result<DialogResult, String> {
    let dialog = Dialog::search(width, height).map_err(|error| error.to_string())?;
    search.draft.clone_from(&search.query);
    search.pending_utf8.clear();
    draw_dialog(stdout, &dialog, 0)?;
    let mut redraw_input = true;
    loop {
        if redraw_input {
            let (line, cursor) = render_search_input(&search.draft, dialog.width - 4);
            write!(
                stdout,
                "\x1b[{};{}H{}\x1b[{};{}H",
                dialog.top + 3,
                dialog.left + 2,
                line,
                dialog.top + 3,
                dialog.left + 1 + cursor
            )
            .and_then(|()| stdout.flush())
            .map_err(|error| error.to_string())?;
        }
        let input = input_state
            .read_input(stdin)
            .map_err(|error| error.to_string())?;
        match input {
            ActionInput::Quit => return Ok(DialogResult::Quit),
            ActionInput::Mouse { x, y } if dialog.button_at(x, y) == Some(0) => {
                search.draft.clone_from(&search.query);
                search.pending_utf8.clear();
                return Ok(DialogResult::Closed);
            }
            ActionInput::Mouse { x, y }
                if y == dialog.top + 3
                    && (dialog.left + 1 + search_button_start(dialog.width - 4)
                        ..dialog.left + dialog.width - 2)
                        .contains(&x) =>
            {
                search.submit().map_err(|error| error.to_string())?;
                return Ok(DialogResult::Primary);
            }
            _ => {
                let previous_len = search.draft.len();
                search.route(input).map_err(|error| error.to_string())?;
                redraw_input = previous_len != search.draft.len();
            }
        }
    }
}

fn draw_list_view(
    stdout: &mut impl Write,
    table: &RenderedTable,
    list: &mut ListState,
    viewport: ListViewport,
    dimmed: bool,
) -> Result<usize, String> {
    let mut footer = table.branch_errors.clone();
    footer.push(list_buttons(LIST_BUTTONS.len(), dimmed));
    let header = viewport.back.then(|| {
        if dimmed {
            BACK_BUTTON.to_owned()
        } else {
            format!("\x1b[7m{BACK_BUTTON}\x1b[27m")
        }
    });
    let viewport_rows = viewport
        .height
        .saturating_sub(footer.len() + usize::from(viewport.back));
    if viewport_rows == 0 {
        return Err("terminal is too short to show issue actions".to_owned());
    }
    let max_scroll = table.text.lines().count().saturating_sub(viewport_rows);
    list.scroll = list.scroll.min(max_scroll);
    let highlighted = if dimmed { None } else { list.selected };
    let mut lines = table.lines(highlighted);
    if let Some(header) = lines.get_mut(table.header_line) {
        let styled = style_table_line(header, true);
        *header = styled.into_owned();
    }
    let content = lines
        .iter()
        .skip(list.scroll)
        .map(String::as_str)
        .chain(std::iter::repeat(""))
        .take(viewport_rows)
        .chain(footer.iter().map(String::as_str));
    let frame = header.as_deref().into_iter().chain(content);
    write!(stdout, "\x1b[2J\x1b[H").map_err(|error| error.to_string())?;
    if dimmed {
        write!(stdout, "\x1b[2m").map_err(|error| error.to_string())?;
    }
    for (index, line) in frame.enumerate() {
        write!(stdout, "\x1b[{};1H\x1b[2K{line}", index + 1).map_err(|error| error.to_string())?;
    }
    if dimmed {
        write!(stdout, "\x1b[22m").map_err(|error| error.to_string())?;
    }
    stdout.flush().map_err(|error| error.to_string())?;
    Ok(viewport_rows)
}

fn show_issue(
    create: impl FnOnce(&RankedIssue) -> Result<String, String>,
    issue: &RankedIssue,
    (width, height): (usize, usize),
    mut show: impl FnMut(&Dialog) -> Result<DialogResult, String>,
) -> Result<DialogResult, String> {
    let title = format!("#{} {}", issue.issue.number, issue.issue.title);
    let body = format!("{}\n\nBranch: {}", issue.issue.body, branch_name(issue));
    let dialog = Dialog::new(width, height, &title, &body, &[CLOSE_BUTTON, CREATE_BUTTON])
        .map_err(|error| error.to_string())?;
    let action = show(&dialog)?;
    if action != DialogResult::Primary {
        return Ok(action);
    }
    let result = create(issue);
    let succeeded = result.is_ok();
    let message = result.map_or_else(
        |error| format!("Branch creation failed: {error}"),
        |name| format!("Created branch {name}"),
    );
    let dialog = Dialog::new(width, height, "Branch creation", &message, &[CLOSE_BUTTON])
        .map_err(|error| error.to_string())?;
    if show(&dialog)? == DialogResult::Quit {
        Ok(DialogResult::Quit)
    } else if succeeded {
        Ok(DialogResult::Primary)
    } else {
        Ok(DialogResult::Closed)
    }
}

struct TerminalSession {
    stdin: io::Stdin,
    stdout: io::Stdout,
    input: InputState,
}

impl TerminalSession {
    fn start() -> Result<Self, String> {
        let mut session = Self {
            stdin: io::stdin(),
            stdout: io::stdout(),
            input: InputState::default(),
        };
        write!(session.stdout, "{TERMINAL_ENTER}").map_err(|error| error.to_string())?;
        Ok(session)
    }

    fn read_input(&mut self) -> Result<ActionInput, String> {
        self.input
            .read_input(&mut self.stdin)
            .map_err(|error| error.to_string())
    }

    fn show_dialog(&mut self, dialog: &Dialog) -> Result<DialogResult, String> {
        show_dialog(dialog, &mut self.stdin, &mut self.stdout, &mut self.input)
    }

    fn show_help(&mut self, (width, height): (usize, usize)) -> Result<DialogResult, String> {
        let dialog = Dialog::help(width, height).map_err(|error| error.to_string())?;
        self.show_dialog(&dialog)
    }

    fn show_search(
        &mut self,
        search: &mut SearchState,
        dimensions: (usize, usize),
    ) -> Result<DialogResult, String> {
        show_search(
            search,
            dimensions,
            &mut self.stdin,
            &mut self.stdout,
            &mut self.input,
        )
    }
}

fn draw_summary_view(
    stdout: &mut impl Write,
    table: &Result<SummaryTable<'_>, DisplayError>,
    height: usize,
    (scroll, highlighted): (usize, Option<usize>),
    dimmed: bool,
) -> Result<(), AppError> {
    write!(stdout, "\x1b[2J\x1b[H").map_err(AppError::Output)?;
    if dimmed {
        write!(stdout, "\x1b[2m").map_err(AppError::Output)?;
    }
    match table {
        Ok(table) => {
            let rows = table
                .text
                .lines()
                .skip(scroll)
                .take(height.saturating_sub(1));
            for (index, line) in rows.enumerate() {
                let visible = highlighted
                    .and_then(|issue| table.highlighted_line(issue, scroll + index))
                    .unwrap_or(line);
                let visible = style_table_line(visible, scroll + index == SUMMARY_HEADER_LINE);
                write!(stdout, "\x1b[{};1H{visible}", index + 1).map_err(AppError::Output)?;
            }
        }
        Err(error) => write!(stdout, "{error}. Resize or press q.").map_err(AppError::Output)?,
    }
    write!(
        stdout,
        "\x1b[{height};1H\x1b[2K{}",
        list_buttons(SUMMARY_BUTTON_COUNT, dimmed)
    )
    .map_err(AppError::Output)?;
    if dimmed {
        write!(stdout, "\x1b[22m").map_err(AppError::Output)?;
    }
    stdout.flush().map_err(AppError::Output)
}

fn show_summary_help(
    session: &mut TerminalSession,
    table: &Result<SummaryTable<'_>, DisplayError>,
    (width, height): (usize, usize),
    scroll: usize,
) -> Result<Option<DialogResult>, AppError> {
    let dialog = match Dialog::help(width, height) {
        Ok(dialog) => dialog,
        Err(error) => {
            let column = list_buttons(SUMMARY_BUTTON_COUNT, true).len() + 2;
            let notice: String = format!("Resize for Help ({error}).")
                .chars()
                .take(width.saturating_sub(column - 1))
                .collect();
            if !notice.is_empty() {
                write!(session.stdout, "\x1b[{height};{column}H{notice}")
                    .map_err(AppError::Output)?;
                session.stdout.flush().map_err(AppError::Output)?;
            }
            return Ok(None);
        }
    };
    draw_summary_view(&mut session.stdout, table, height, (scroll, None), true)?;
    session
        .show_dialog(&dialog)
        .map(Some)
        .map_err(AppError::Interaction)
}

fn browse_repositories<'a>(
    session: &mut TerminalSession,
    issues: &'a [IssueSummary],
    scroll: &mut usize,
) -> Result<Option<&'a str>, AppError> {
    let mut dimensions = terminal_dimensions()?;
    let mut table = render_all_issues(issues, Some(dimensions.0));
    let mut highlighted = None;
    let mut drawn = None;
    loop {
        let (_, height) = dimensions;
        let viewport_rows = height.saturating_sub(1);
        let max_scroll = table
            .as_ref()
            .map_or(0, |table| table.line_count().saturating_sub(viewport_rows));
        *scroll = (*scroll).min(max_scroll);
        if drawn != Some((*scroll, highlighted)) {
            draw_summary_view(
                &mut session.stdout,
                &table,
                height,
                (*scroll, highlighted),
                false,
            )?;
            drawn = Some((*scroll, highlighted));
        }
        let input = session.read_input().map_err(AppError::Interaction)?;
        if matches!(input, ActionInput::Key(b'q') | ActionInput::Quit) {
            return Ok(None);
        }
        let current = terminal_dimensions()?;
        if current != dimensions {
            if current.0 != dimensions.0 {
                table = render_all_issues(issues, Some(current.0));
            }
            dimensions = current;
            highlighted = None;
            drawn = None;
            continue;
        }
        match list_action(input, height, SUMMARY_BUTTON_COUNT) {
            Some(b'q') => return Ok(None),
            Some(b'h') => {
                match show_summary_help(session, &table, dimensions, *scroll)? {
                    Some(DialogResult::Quit) => return Ok(None),
                    Some(_) => {
                        highlighted = None;
                        drawn = None;
                    }
                    None => {}
                }
                continue;
            }
            _ => {}
        }
        match (input, &table) {
            (ActionInput::Mouse { x, y }, Ok(table)) => {
                if let Some(repository) = table
                    .issue_at((x, y), *scroll, viewport_rows)
                    .and_then(|issue| table.repository(issue))
                {
                    return Ok(Some(repository));
                }
            }
            (ActionInput::Hover { x, y }, Ok(table)) => {
                highlighted = table.issue_at((x, y), *scroll, viewport_rows);
            }
            (ActionInput::Wheel { y, .. }, _) if (1..=viewport_rows).contains(&y) => {
                *scroll = wheel_scroll(input, *scroll, max_scroll);
                highlighted = None;
            }
            _ => {}
        }
    }
}

fn repository_branches(
    repository: &RepositoryRef,
    issues: &[RankedIssue],
) -> Result<BTreeSet<u64>, String> {
    if issues.is_empty() {
        Ok(BTreeSet::new())
    } else {
        branch::local_issue_branches(repository)
    }
}

fn show_list_tool(
    session: &mut TerminalSession,
    search: &mut SearchState,
    key: u8,
    dimensions: (usize, usize),
) -> Result<DialogResult, String> {
    if key == b'h' {
        session.show_help(dimensions)
    } else {
        session.show_search(search, dimensions)
    }
}

fn browse_issues(
    session: &mut TerminalSession,
    repository: &RepositoryRef,
    issues: &[RankedIssue],
    (width, height): (usize, usize),
    back: bool,
) -> Result<ListExit, String> {
    let mut branches = repository_branches(repository, issues);
    let mut table = render_issue_table(issues, width, &branches, IssueSort::default())
        .map_err(|error| error.to_string())?;
    let mut list = ListState::default();
    let mut search = SearchState::default();
    let mut visible = issues.to_vec();
    let mut drawn_rows = None;
    let viewport = ListViewport { height, back };
    loop {
        let viewport_rows = if let Some(rows) = drawn_rows {
            rows
        } else {
            let rows = draw_list_view(&mut session.stdout, &table, &mut list, viewport, false)?;
            drawn_rows = Some(rows);
            rows
        };
        let input = session.read_input()?;
        if viewport.back_clicked(input) {
            return Ok(ListExit::Back);
        }
        match list_action(input, height, LIST_BUTTONS.len()) {
            Some(b'q') => break,
            Some(key @ (b'h' | b's')) => {
                draw_list_view(&mut session.stdout, &table, &mut list, viewport, true)?;
                let action = show_list_tool(session, &mut search, key, (width, height))?;
                match action {
                    DialogResult::Quit => break,
                    DialogResult::Primary if key == b's' => {
                        visible = list.filter_issues(issues, &search.query);
                        table = render_search_results(&visible, width, &branches, list.sort)
                            .map_err(|error| error.to_string())?;
                    }
                    _ => {}
                }
                drawn_rows = None;
                continue;
            }
            _ => {}
        }
        let input = viewport.table_input(input);
        if let Some(column) = sort_column_for(input, &table, list.scroll, viewport_rows) {
            list.sort_by(column, &mut visible);
            table = render_search_results(&visible, width, &branches, list.sort)
                .map_err(|error| error.to_string())?;
            drawn_rows = None;
            continue;
        }
        match input {
            ActionInput::Mouse { x, y } => {
                let Some(issue) = list
                    .issue_at(&table, (x, y), viewport_rows, width)
                    .and_then(|index| visible.get(index))
                else {
                    continue;
                };
                draw_list_view(&mut session.stdout, &table, &mut list, viewport, true)?;
                match show_issue(
                    |issue| branch::create_branch(repository, issue),
                    issue,
                    (width, height),
                    |dialog| session.show_dialog(dialog),
                )? {
                    DialogResult::Quit => break,
                    DialogResult::Closed => {}
                    DialogResult::Primary => {
                        branches = repository_branches(repository, issues);
                        table = render_search_results(&visible, width, &branches, list.sort)
                            .map_err(|error| error.to_string())?;
                    }
                }
                drawn_rows = None;
            }
            _ if list.update_pointer(input, &table, viewport_rows, width) => drawn_rows = None,
            _ => {}
        }
    }
    Ok(ListExit::Quit)
}

fn main() {
    let args = env::args_os()
        .skip(1)
        .map(|arg| {
            arg.into_string()
                .map_err(|_| "arguments must be valid UTF-8".to_owned())
        })
        .collect::<Result<Vec<_>, _>>();
    let command = match args.and_then(|args| parse_args(&args)) {
        Ok(command) => command,
        Err(reason) => {
            eprintln!("error: {reason}\n{USAGE}");
            process::exit(2);
        }
    };
    let result = match command {
        Command::Help => write_line(&mut io::stdout().lock(), USAGE),
        Command::AllIssues => run_all_issues(),
        Command::Repository(repository, status) => run_repository(&repository, status),
        Command::Next(repository, status) => run_next(&repository, status),
        Command::SetRoot(root) => branch::set_root(&root).map_err(AppError::Interaction),
    };
    if let Err(reason) = result {
        eprintln!("error: {reason}");
        process::exit(1);
    }
}

#[cfg(test)]
mod auth_tests {
    use super::*;
    use std::cell::RefCell;

    struct Scenario {
        stored: Option<credentials::Credentials>,
        fetches: Vec<Result<Vec<model::Issue>, GithubError>>,
        refresh: Result<auth::TokenSet, AuthError>,
        authorize: Result<credentials::Credentials, AppError>,
        save: Result<(), CredentialError>,
    }

    impl Default for Scenario {
        fn default() -> Self {
            Self {
                stored: Some(credentials::Credentials {
                    access_token: "saved-access".into(),
                    refresh_token: Some("saved-refresh".into()),
                }),
                fetches: vec![Err(GithubError::HttpStatus { status: 401 }), Ok(vec![])],
                refresh: Ok(auth::TokenSet {
                    access_token: "refreshed-access".into(),
                    refresh_token: Some("refreshed-refresh".into()),
                }),
                authorize: Ok(credentials::Credentials {
                    access_token: "authorized-access".into(),
                    refresh_token: Some("authorized-refresh".into()),
                }),
                save: Ok(()),
            }
        }
    }

    struct Outcome {
        result: Result<Vec<model::Issue>, AppError>,
        events: Vec<String>,
        notice: Vec<u8>,
    }

    impl Scenario {
        fn run(self) -> Outcome {
            let events = RefCell::new(Vec::new());
            let mut fetches = self.fetches.into_iter();
            let mut notice = Vec::new();
            let result = fetch_authenticated_issues(
                self.stored.as_ref(),
                &mut notice,
                |token| {
                    events.borrow_mut().push(format!("fetch:{token}"));
                    fetches.next().unwrap_or(Err(GithubError::InvalidResponse))
                },
                CredentialRenewal {
                    refresh: |token: &str| {
                        events.borrow_mut().push(format!("refresh:{token}"));
                        self.refresh
                    },
                    authorize: |_: &mut dyn Write| {
                        events.borrow_mut().push("authorize".into());
                        self.authorize
                    },
                },
                |credentials| {
                    events.borrow_mut().push(format!(
                        "save:{}:{}",
                        credentials.access_token,
                        credentials.refresh_token.as_deref().unwrap_or("none")
                    ));
                    self.save
                },
            );
            Outcome {
                result,
                events: events.into_inner(),
                notice,
            }
        }
    }

    #[test]
    fn first_authorization_saves_and_fetches_once_even_when_unauthorized() {
        let outcome = Scenario {
            stored: None,
            ..Scenario::default()
        }
        .run();
        assert!(matches!(
            outcome.result,
            Err(AppError::Github(GithubError::HttpStatus { status: 401 }))
        ));
        assert_eq!(
            outcome.events,
            [
                "authorize",
                "save:authorized-access:authorized-refresh",
                "fetch:authorized-access"
            ]
        );
    }

    #[test]
    fn valid_saved_token_skips_refresh_authorization_and_save() {
        let outcome = Scenario {
            fetches: vec![Ok(vec![model::Issue {
                details: Some(crate::model::test_issue_details()),
                number: 31,
                title: "saved token works".into(),
                body: String::new(),
            }])],
            ..Scenario::default()
        }
        .run();
        assert!(outcome.result.is_ok_and(|issues| {
            issues.len() == 1 && issues.first().is_some_and(|issue| issue.number == 31)
        }));
        assert_eq!(outcome.events, ["fetch:saved-access"]);
        assert_eq!(outcome.notice, [] as [u8; 0]);
    }

    #[test]
    fn successful_refresh_saves_both_rotated_tokens_before_retry() {
        let outcome = Scenario::default().run();
        assert!(outcome.result.is_ok());
        assert_eq!(
            outcome.events,
            [
                "fetch:saved-access",
                "refresh:saved-refresh",
                "save:refreshed-access:refreshed-refresh",
                "fetch:refreshed-access",
            ]
        );
        assert_eq!(outcome.notice, [] as [u8; 0]);
    }

    #[test]
    fn rejected_refresh_reauthorizes_once_then_saves_and_retries() {
        for failure in [
            auth::AuthFailure::BadRefreshToken,
            auth::AuthFailure::IncorrectClientCredentials,
        ] {
            let needs_notice = failure == auth::AuthFailure::IncorrectClientCredentials;
            let outcome = Scenario {
                refresh: Err(AuthError::Failure(failure)),
                ..Scenario::default()
            }
            .run();
            assert!(outcome.result.is_ok());
            assert_eq!(
                outcome.events,
                [
                    "fetch:saved-access",
                    "refresh:saved-refresh",
                    "authorize",
                    "save:authorized-access:authorized-refresh",
                    "fetch:authorized-access",
                ]
            );
            if needs_notice {
                assert_eq!(
                    String::from_utf8(outcome.notice).ok().as_deref(),
                    Some(
                        "GitHub rejected client credentials during token refresh; device authorization is required.\n"
                    )
                );
            } else {
                assert_eq!(outcome.notice, [] as [u8; 0]);
            }
        }
    }

    #[test]
    fn absent_refresh_token_uses_device_flow_without_refresh() {
        let outcome = Scenario {
            stored: Some(credentials::Credentials {
                access_token: "saved-access".into(),
                refresh_token: None,
            }),
            ..Scenario::default()
        }
        .run();
        assert!(outcome.result.is_ok());
        assert_eq!(
            outcome.events,
            [
                "fetch:saved-access",
                "authorize",
                "save:authorized-access:authorized-refresh",
                "fetch:authorized-access",
            ]
        );
    }

    #[test]
    fn issue_request_failures_do_not_refresh_or_reauthorize() {
        for error in [
            GithubError::HttpStatus { status: 403 },
            GithubError::HttpRequest { timeout: true },
        ] {
            let outcome = Scenario {
                fetches: vec![Err(error)],
                ..Scenario::default()
            }
            .run();
            assert!(matches!(outcome.result, Err(AppError::Github(_))));
            assert_eq!(outcome.events, ["fetch:saved-access"]);
        }
    }

    #[test]
    fn other_refresh_failures_stop_with_refresh_context() {
        for error in [
            AuthError::HttpRequest { timeout: true },
            AuthError::HttpStatus { status: 403 },
            AuthError::InvalidResponse,
            AuthError::MissingClientId,
        ] {
            let outcome = Scenario {
                refresh: Err(error),
                ..Scenario::default()
            }
            .run();
            assert!(matches!(outcome.result, Err(AppError::TokenRefresh(_))));
            assert_eq!(
                outcome.events,
                ["fetch:saved-access", "refresh:saved-refresh"]
            );
            assert_eq!(outcome.notice, [] as [u8; 0]);
        }
    }

    #[test]
    fn rejected_device_authorization_stops_without_save_or_retry() {
        let outcome = Scenario {
            refresh: Err(AuthError::Failure(
                auth::AuthFailure::IncorrectClientCredentials,
            )),
            authorize: Err(AppError::DeviceFlow(AuthError::Failure(
                auth::AuthFailure::IncorrectClientCredentials,
            ))),
            ..Scenario::default()
        }
        .run();
        let error = outcome.result.err();
        assert!(matches!(error, Some(AppError::DeviceFlow(_))));
        assert_eq!(
            error.map(|error| error.to_string()).as_deref(),
            Some("GitHub device authorization failed: client credentials were rejected")
        );
        assert_eq!(
            outcome.events,
            ["fetch:saved-access", "refresh:saved-refresh", "authorize"]
        );
    }

    #[test]
    fn save_failure_stops_before_retry() {
        let outcome = Scenario {
            refresh: Err(AuthError::Failure(
                auth::AuthFailure::IncorrectClientCredentials,
            )),
            save: Err(CredentialError::CredentialWriteFailed),
            ..Scenario::default()
        }
        .run();
        assert!(matches!(
            outcome.result,
            Err(AppError::Credential(CredentialError::CredentialWriteFailed))
        ));
        assert_eq!(
            outcome.events,
            [
                "fetch:saved-access",
                "refresh:saved-refresh",
                "authorize",
                "save:authorized-access:authorized-refresh",
            ]
        );
    }

    #[test]
    fn failed_reauthorization_notice_stops_before_device_flow() {
        let authorized = std::cell::Cell::new(false);
        let result = fetch_authenticated_issues(
            Scenario::default().stored.as_ref(),
            &mut io::Cursor::new([]),
            |_| Err::<Vec<model::Issue>, _>(GithubError::HttpStatus { status: 401 }),
            CredentialRenewal {
                refresh: |_: &str| {
                    Err(AuthError::Failure(
                        auth::AuthFailure::IncorrectClientCredentials,
                    ))
                },
                authorize: |_: &mut dyn Write| {
                    authorized.set(true);
                    Err(AppError::DeviceFlow(AuthError::Expired))
                },
            },
            |_| Ok(()),
        );
        assert!(matches!(result, Err(AppError::Output(_))));
        assert!(!authorized.get());
    }

    #[test]
    fn unauthorized_retry_stops_without_another_authorization() {
        let outcome = Scenario {
            fetches: vec![
                Err(GithubError::HttpStatus { status: 401 }),
                Err(GithubError::HttpStatus { status: 401 }),
            ],
            refresh: Err(AuthError::Failure(
                auth::AuthFailure::IncorrectClientCredentials,
            )),
            ..Scenario::default()
        }
        .run();
        assert!(matches!(
            outcome.result,
            Err(AppError::Github(GithubError::HttpStatus { status: 401 }))
        ));
        assert_eq!(
            outcome.events,
            [
                "fetch:saved-access",
                "refresh:saved-refresh",
                "authorize",
                "save:authorized-access:authorized-refresh",
                "fetch:authorized-access",
            ]
        );
    }
}

#[cfg(test)]
mod interaction_tests {
    use super::*;
    use std::io::Cursor;

    fn issues() -> Vec<RankedIssue> {
        [42, 7, 3]
            .map(|number| RankedIssue {
                issue: model::Issue {
                    number,
                    title: format!("issue {number}"),
                    body: format!("本文 {number}"),
                    details: Some(model::test_issue_details()),
                },
                score: 3.0,
                prefix: "feat".into(),
                readiness: model::Readiness::Yes,
            })
            .to_vec()
    }

    #[test]
    fn dimmed_list_leaves_dialog_and_restored_list_at_normal_intensity() {
        let table = render_issue_table(
            &issues(),
            100,
            &Err("missing branch information".into()),
            IssueSort::default(),
        )
        .expect("the issue table fits the terminal");
        let mut list = ListState {
            selected: Some(0),
            ..ListState::default()
        };
        let mut output = Vec::new();
        let viewport = ListViewport {
            height: 24,
            back: false,
        };
        assert!(draw_list_view(&mut output, &table, &mut list, viewport, true).is_ok());
        let dialog = Dialog::search(100, 24).expect("the search dialog fits the terminal");
        assert!(draw_dialog(&mut output, &dialog, 0).is_ok());
        assert!(draw_list_view(&mut output, &table, &mut list, viewport, false).is_ok());

        let output = String::from_utf8_lossy(&output);
        let [_, dimmed, restored]: [&str; 3] = output
            .split("\x1b[2J\x1b[H")
            .collect::<Vec<_>>()
            .try_into()
            .expect("the output contains two list frames");
        let (background, overlay) = dimmed
            .split_once("\x1b[22m")
            .expect("dimming ends before the dialog is drawn");
        assert!(background.starts_with("\x1b[2m"));
        assert!(background.contains("issue 42"));
        assert!(background.contains("missing branch information"));
        assert!(background.ends_with(&LIST_BUTTONS.join(" ")));
        assert!(!background.contains("\x1b[7m"));
        assert!(!background.contains("\x1b[30;104m"));
        assert!(overlay.contains(&format!("\x1b[7m{CLOSE_BUTTON}\x1b[27m")));
        assert!(restored.contains("\x1b[30;104m"));
        assert!(restored.contains("\x1b[7m   HELP   \x1b[27m"));
        assert!(!restored.contains("\x1b[2m"));
        assert_eq!(list.selected, Some(0));
    }

    #[test]
    fn back_button_reserves_the_top_row_only_on_the_nested_list() {
        let viewport = ListViewport {
            height: 24,
            back: true,
        };
        let table = render_issue_table(&issues(), 100, &Ok(BTreeSet::new()), IssueSort::default())
            .expect("issue table fits");
        let mut output = Vec::new();
        let mut list = ListState::default();
        assert_eq!(
            draw_list_view(&mut output, &table, &mut list, viewport, false).ok(),
            Some(22)
        );
        let output = String::from_utf8(output).expect("issue table is UTF-8");
        assert!(output.contains("\x1b[1;1H\x1b[2K\x1b[7m   BACK   \x1b[27m"));
        assert!(output.contains("\x1b[4;1H\x1b[2K│\x1b[38;2;8;124;181m 重要度↓ \x1b[39m│"));
        assert_eq!(output.matches("\x1b[38;2;8;124;181m").count(), 8);
        let button = ActionInput::Mouse { x: 2, y: 1 };
        assert!(viewport.back_clicked(button));
        let direct = ListViewport {
            back: false,
            ..viewport
        };
        assert!(!direct.back_clicked(button));
        assert!(!viewport.back_clicked(ActionInput::Mouse { x: 2, y: 2 }));
        assert_eq!(
            viewport.table_input(ActionInput::Hover { x: 2, y: 4 }),
            ActionInput::Hover { x: 2, y: 3 }
        );
    }

    #[test]
    fn writes_next_json_to_a_non_terminal_and_propagates_write_errors() {
        let repository = RepositoryRef {
            owner: "owner".into(),
            repo: "repo".into(),
        };
        let ranked = model::rank_issues(
            vec![model::Issue {
                details: Some(crate::model::test_issue_details()),
                number: 42,
                title: "title".into(),
                body: String::new(),
            }],
            vec![(3.6, "fix".into(), model::Readiness::Yes)],
        );
        let mut output = Vec::new();
        assert!(write_next_json(&repository, &ranked, &mut output).is_ok());
        assert!(
            output
                .strip_suffix(b"\n")
                .is_some_and(|json| !json.contains(&b'\n'))
        );
        assert!(
            matches!(serde_json::from_slice::<serde_json::Value>(&output),
            Ok(value) if value.get("number") == Some(&serde_json::json!(42))
                && value.get("repository") == Some(&serde_json::json!("owner/repo")))
        );
        let mut empty = Vec::new();
        assert!(write_next_json(&repository, &[], &mut empty).is_ok());
        assert_eq!(empty, b"null\n");
        let mut full = &mut [][..];
        assert!(matches!(
            write_next_json(&repository, &ranked, &mut full),
            Err(AppError::Output(error)) if error.kind() == io::ErrorKind::WriteZero
        ));
    }

    #[test]
    fn parses_mouse_motion_and_rejects_invalid_events() {
        for button in 32..=35 {
            assert_eq!(
                parse_mouse_event(&format!("<{button};20;5M")),
                Some(ActionInput::Hover { x: 20, y: 5 })
            );
        }
        for (button, down) in [(64, false), (65, true)] {
            assert_eq!(
                parse_mouse_event(&format!("<{button};20;5M")),
                Some(ActionInput::Wheel { x: 20, y: 5, down })
            );
        }
        for invalid in ["<0;20;5m", "<66;20;5M", "<0;0;5M", "<0;20;0M", "<0;20;5;1M"] {
            assert_eq!(parse_mouse_event(invalid), None);
        }
    }

    #[test]
    fn footer_buttons_have_one_space_gaps_and_old_keys_do_nothing() {
        let count = LIST_BUTTONS.len();
        let mut start = 1;
        for (button, key) in LIST_BUTTONS.iter().zip(*b"hqs") {
            for x in start..start + button.len() {
                assert_eq!(
                    list_action(ActionInput::Mouse { x, y: 24 }, 24, count),
                    Some(key)
                );
                assert_eq!(
                    list_action(ActionInput::Mouse { x, y: 23 }, 24, count),
                    None
                );
            }
            assert_eq!(
                list_action(
                    ActionInput::Mouse {
                        x: start + button.len(),
                        y: 24
                    },
                    24,
                    count
                ),
                None
            );
            assert_eq!(list_action(ActionInput::Key(key), 24, count), Some(key));
            start += button.len() + 1;
        }
        for key in b"jk0123456789\t\r\x1b" {
            assert_eq!(list_action(ActionInput::Key(*key), 24, count), None);
            assert_eq!(wheel_scroll(ActionInput::Key(*key), 4, 10), 4);
        }
        for sequence in [b"\x1b[A".as_slice(), b"\x1b[B", b"\x1b[5~", b"\x1b[6~"] {
            assert_eq!(
                InputState::default()
                    .read_input(&mut Cursor::new(sequence))
                    .ok(),
                Some(ActionInput::Continue)
            );
        }
        assert_eq!(
            InputState::default().read_input(&mut Cursor::new([3])).ok(),
            Some(ActionInput::Quit)
        );
    }

    #[test]
    fn summary_footer_displays_and_accepts_only_help_and_quit() {
        let table = render_all_issues(&[], Some(80));
        let mut output = Vec::new();
        draw_summary_view(&mut output, &table, 3, (0, None), false).expect("summary draws");
        let output = String::from_utf8(output).expect("summary is UTF-8");
        assert!(output.contains("\x1b[2;1H│\x1b[38;2;8;124;181m Repository \x1b[39m│"));
        assert_eq!(output.matches("\x1b[38;2;8;124;181m").count(), 5);
        assert!(
            output.ends_with("\x1b[3;1H\x1b[2K\x1b[7m   HELP   \x1b[27m \x1b[7m   QUIT   \x1b[27m")
        );
        for (x, y, expected) in [
            (2, 3, Some(b'h')),
            (13, 3, Some(b'q')),
            (11, 3, None),
            (24, 3, None),
            (2, 2, None),
        ] {
            assert_eq!(
                list_action(ActionInput::Mouse { x, y }, 3, SUMMARY_BUTTON_COUNT),
                expected
            );
        }
        assert_eq!(
            list_action(ActionInput::Key(b's'), 3, SUMMARY_BUTTON_COUNT),
            None
        );
    }

    #[test]
    fn search_accepts_utf8_and_paste_but_never_executes_shortcuts() {
        let mut search = SearchState::default();
        for byte in "日本語 hqs".bytes() {
            assert!(search.route(ActionInput::Key(byte)).is_ok());
        }
        for key in [b'\t', b'\r', 0x1b] {
            assert!(search.route(ActionInput::Key(key)).is_ok());
        }
        assert_eq!(search.draft, "日本語 hqs");
        assert_eq!(search.query, "");
        assert!(search.route(ActionInput::Key(127)).is_ok());
        assert_eq!(search.draft, "日本語 hq");
        for byte in b"\tq\nh" {
            assert!(search.route(ActionInput::PasteByte(*byte)).is_ok());
        }
        assert_eq!(search.draft, "日本語 hq q h");
        assert!(search.submit().is_ok());
        assert_eq!(search.query, search.draft);
    }

    #[test]
    fn search_rejects_incomplete_utf8_invalid_utf8_and_control_bytes() {
        let mut search = SearchState::default();
        assert!(search.push_byte(0xe6).is_ok());
        assert!(search.submit().is_err());
        search.pending_utf8.clear();
        assert!(search.push_byte(0xff).is_err());
        search.pending_utf8.clear();
        assert!(search.push_byte(0x1b).is_err());
    }

    #[test]
    fn modal_ignores_keys_and_background_clicks_until_close_or_primary() {
        let dialog = Dialog::new(
            100,
            24,
            "本文",
            &"長文\n".repeat(100),
            &[CLOSE_BUTTON, CREATE_BUTTON],
        )
        .map_err(|e| e.to_string());
        assert!(dialog.is_ok());
        let Ok(dialog) = dialog else {
            return;
        };
        let mut input = Cursor::new(format!(
            "hqsjk\r\x1b[<0;1;24M\x1b[<0;{};{}Mtail",
            dialog.left + 2 + CLOSE_BUTTON.len() + 1,
            dialog.button_y
        ));
        let mut output = Vec::new();
        let mut state = InputState::default();
        assert_eq!(
            show_dialog(&dialog, &mut input, &mut output, &mut state).ok(),
            Some(DialogResult::Primary)
        );
        assert_eq!(String::from_utf8_lossy(&output).matches("本文").count(), 1);
        assert_eq!(
            state.read_input(&mut input).ok(),
            Some(ActionInput::Key(b't'))
        );
        let mut input = Cursor::new(format!("\x1b[<0;{};{}M", dialog.left + 2, dialog.button_y));
        assert_eq!(
            show_dialog(&dialog, &mut input, &mut output, &mut state).ok(),
            Some(DialogResult::Closed)
        );
        assert_eq!(
            show_dialog(&dialog, &mut Cursor::new([3]), &mut output, &mut state).ok(),
            Some(DialogResult::Quit)
        );
        let mut full = &mut [][..];
        assert!(show_dialog(&dialog, &mut Cursor::new([3]), &mut full, &mut state).is_err());
    }

    #[test]
    fn search_dialog_applies_only_on_click_and_close_discards_draft() {
        let dialog = Dialog::search(100, 24).map_err(|e| e.to_string());
        assert!(dialog.is_ok());
        let Ok(dialog) = dialog else {
            return;
        };
        let mut search = SearchState {
            query: "本文".into(),
            ..SearchState::default()
        };
        let submit_x = dialog.left + 1 + search_button_start(dialog.width - 4);
        let mut input = Cursor::new(format!(" 7\r\x1b[<0;{submit_x};{}M", dialog.top + 3));
        let mut output = Vec::new();
        assert_eq!(
            show_search(
                &mut search,
                (100, 24),
                &mut input,
                &mut output,
                &mut InputState::default()
            )
            .ok(),
            Some(DialogResult::Primary)
        );
        assert_eq!(search.query, "本文 7");
        assert_eq!(
            String::from_utf8_lossy(&output)
                .matches("Keywords>")
                .count(),
            3
        );
        assert_eq!(
            search_issues(&issues(), &search.query)
                .iter()
                .map(|i| i.issue.number)
                .collect::<Vec<_>>(),
            [7]
        );
        let mut input = Cursor::new(format!(
            "abc\x1b[<0;{};{}M",
            dialog.left + 2,
            dialog.button_y
        ));
        assert_eq!(
            show_search(
                &mut search,
                (100, 24),
                &mut input,
                &mut output,
                &mut InputState::default()
            )
            .ok(),
            Some(DialogResult::Closed)
        );
        assert_eq!(search.draft, "本文 7");
        assert_eq!(search.query, "本文 7");
        search.draft.clear();
        assert!(search.submit().is_ok());
        assert_eq!(search_issues(&issues(), &search.query).len(), 3);
    }

    #[test]
    fn issue_dialog_creates_only_the_displayed_issue_and_reports_success_or_failure() {
        let issue = issues().pop();
        assert!(issue.is_some());
        let Some(issue) = issue else {
            return;
        };
        let dialog = Dialog::new(100, 24, "", "", &[CLOSE_BUTTON, CREATE_BUTTON]);
        assert!(dialog.is_ok());
        let Ok(dialog) = dialog else {
            return;
        };
        let close = format!("\x1b[<0;{};{}M", dialog.left + 2, dialog.button_y);
        let create = format!(
            "\x1b[<0;{};{}M",
            dialog.left + 3 + CLOSE_BUTTON.len(),
            dialog.button_y
        );
        for succeeded in [false, true] {
            let mut target = None;
            let mut output = Vec::new();
            let mut input = Cursor::new(format!("{create}{close}"));
            let mut input_state = InputState::default();
            let result = show_issue(
                |displayed| {
                    target = Some(displayed.issue.number);
                    if succeeded {
                        Ok(branch_name(displayed))
                    } else {
                        Err("test Git failure".into())
                    }
                },
                &issue,
                (100, 24),
                |dialog| show_dialog(dialog, &mut input, &mut output, &mut input_state),
            );
            assert_eq!(target, Some(issue.issue.number));
            assert_eq!(
                result.ok(),
                Some(if succeeded {
                    DialogResult::Primary
                } else {
                    DialogResult::Closed
                })
            );
            let output = String::from_utf8_lossy(&output);
            assert!(output.contains(&issue.issue.title));
            assert!(output.contains(&issue.issue.body));
            assert!(output.contains(if succeeded {
                "Created branch feat/issue-3"
            } else {
                "Branch creation failed: test Git failure"
            }));
        }
        let mut invoked = false;
        let mut input = Cursor::new(close);
        let mut input_state = InputState::default();
        let result = show_issue(
            |_| {
                invoked = true;
                Ok(String::new())
            },
            &issue,
            (100, 24),
            |dialog| show_dialog(dialog, &mut input, &mut io::sink(), &mut input_state),
        );
        assert_eq!(result.ok(), Some(DialogResult::Closed));
        assert!(!invoked);
    }

    #[test]
    fn dialog_wheel_is_local_and_clamped() {
        let dialog = Dialog::new(100, 24, "Help", "first\nsecond\nthird", &[CLOSE_BUTTON])
            .expect("the short dialog fits the terminal");
        let text = (0..30)
            .map(|i| format!("row {i:02}"))
            .collect::<Vec<_>>()
            .join("\n");
        let long = Dialog::new(100, 24, "Help", &text, &[CLOSE_BUTTON])
            .expect("the scrollable dialog fits the terminal");
        let mut events = format!("\x1b[<65;1;1M\x1b[<0;{};{}M", long.left + 2, long.button_y);
        let mut output = Vec::new();
        let mut state = InputState::default();
        assert_eq!(
            show_dialog(&long, &mut Cursor::new(&events), &mut output, &mut state).ok(),
            Some(DialogResult::Closed)
        );
        let output = String::from_utf8_lossy(&output);
        assert!(!output.contains("row 14"));
        events = format!(
            "{}{}\x1b[<0;{};{}M",
            format!("\x1b[<65;{};{}M", long.left + 2, long.top + 3).repeat(60),
            format!("\x1b[<64;{};{}M", long.left + 2, long.top + 3).repeat(60),
            long.left + 2,
            long.button_y
        );
        let mut output = Vec::new();
        assert_eq!(
            show_dialog(&long, &mut Cursor::new(events), &mut output, &mut state).ok(),
            Some(DialogResult::Closed)
        );
        let output = String::from_utf8_lossy(&output);
        assert!(output.contains("row 29"));
        assert!(output.rfind("row 00") > output.rfind("row 29"));
        assert_eq!(dialog.max_scroll(), 0);
    }

    #[test]
    fn bracketed_paste_survives_timeouts_and_ignores_mouse_events() {
        let mut state = InputState::default();
        assert_eq!(
            state.read_input(&mut Cursor::new(b"\x1b[20")).ok(),
            Some(ActionInput::Continue)
        );
        assert_eq!(
            state.read_input(&mut Cursor::new(b"0~")).ok(),
            Some(ActionInput::Continue)
        );
        assert_eq!(
            state.read_input(&mut Cursor::new(b"q")).ok(),
            Some(ActionInput::PasteByte(b'q'))
        );
        assert_eq!(
            state.read_input(&mut Cursor::new(b"\x1b[<0;1;24M")).ok(),
            Some(ActionInput::Continue)
        );
        assert_eq!(
            state.read_input(&mut Cursor::new(b"\x1b[201~")).ok(),
            Some(ActionInput::Continue)
        );
        assert!(!state.pasting);
    }

    #[test]
    fn terminal_settings_disable_line_buffering_echo_and_signals() {
        let mut original = empty_terminal_settings();
        original.c_lflag = libc::ICANON | libc::ECHO | libc::ISIG;
        original.c_cc[libc::VMIN] = 1;
        let raw = raw_terminal(original);
        assert_eq!(raw.c_lflag & (libc::ICANON | libc::ECHO | libc::ISIG), 0);
        assert_eq!(raw.c_cc[libc::VMIN], 0);
        assert_eq!(raw.c_cc[libc::VTIME], 1);
    }

    #[test]
    fn sorted_filtered_rows_keep_hover_click_and_branch_targets_together() {
        let mut list = ListState {
            selected: Some(1),
            scroll: 4,
            ..ListState::default()
        };
        let mut visible = list.filter_issues(&issues(), "本文");
        assert_eq!(list.selected, None);
        assert_eq!(list.scroll, 0);
        list.selected = Some(1);
        list.scroll = 4;
        list.sort_by(SortColumn::Number, &mut visible);
        assert_eq!(list.selected, None);
        assert_eq!(list.scroll, 4);
        let table = render_issue_table(&visible, 110, &Ok(BTreeSet::new()), list.sort)
            .expect("the sorted issue table fits the terminal");
        for (index, row) in table.issues.iter().enumerate() {
            list.scroll = row.lines.start;
            let target = list.issue_at(&table, (10, 1), 5, 110);
            assert_eq!(target, Some(index));
            let issue = target
                .and_then(|index| visible.get(index))
                .expect("the displayed row maps to a visible issue");
            assert_eq!(
                branch_name(issue),
                format!("feat/issue-{}", issue.issue.number)
            );
            list.scroll = row.lines.end;
            assert_eq!(list.issue_at(&table, (10, 1), 5, 110), None);
        }
        list.scroll = 4;
        for header in &table.sort_headers {
            assert_eq!(
                sort_column_for(
                    ActionInput::Mouse {
                        x: header.x_start,
                        y: header.line + 1
                    },
                    &table,
                    0,
                    24
                ),
                Some(header.column)
            );
            assert_eq!(
                sort_column_for(
                    ActionInput::Mouse {
                        x: header.x_end + 1,
                        y: header.line + 1
                    },
                    &table,
                    0,
                    24
                ),
                None
            );
        }
        let mut output = Vec::new();
        assert_eq!(
            draw_list_view(
                &mut output,
                &table,
                &mut list,
                ListViewport {
                    height: 24,
                    back: false
                },
                false,
            )
            .ok(),
            Some(23)
        );
        let output = String::from_utf8(output).expect("the rendered list is UTF-8");
        assert!(output.contains("\x1b[24;1H"));
        assert!(!output.contains("Keywords"));
    }

    #[test]
    fn wheel_scroll_stops_at_both_viewport_limits() {
        assert_eq!(
            wheel_scroll(
                ActionInput::Wheel {
                    x: 1,
                    y: 1,
                    down: true
                },
                10,
                10
            ),
            10
        );
        assert_eq!(
            wheel_scroll(
                ActionInput::Wheel {
                    x: 1,
                    y: 1,
                    down: false
                },
                0,
                10
            ),
            0
        );
    }
}
