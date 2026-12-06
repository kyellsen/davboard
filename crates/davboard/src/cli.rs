//! The command line: the whole board without the page, for agents and
//! scripts.
//!
//! Every command talks CalDAV itself, with the password from the keyring, and
//! goes through the same `Board` as the page — so the stage rules, the owned
//! properties and the ETag check hold here too. Nothing else has to run: no
//! board in a browser, no mail client.
//!
//! Answers are JSON on standard output. A failure is JSON on standard error,
//! `{"error": <kind>, "message": <what to do>}`, and an exit code per kind
//! (`Failure::code`).

use std::{
    io::Read,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use clap::{Args, Parser, Subcommand, ValueEnum};
use serde_json::{Value, json};

use crate::{
    account::Account,
    board::{self, Board, BoardError, Card, NewCard, View},
    dav::List,
    event::NewEvent,
    login, net,
    session::{OpenError, Session, blocking},
    setup,
    stage::Rule,
    task::{Changes, ContactRef},
};

#[derive(Parser)]
#[command(
    name = "davboard",
    version,
    about = "A kanban board on one CalDAV task list",
    long_about = "A kanban board on one CalDAV task list.\n\n\
        Without a command it opens the board in the browser. The other commands \
        work on the same list from the shell and answer in JSON; a card's id is \
        its `uid`.",
    after_help = "Exit codes: 0 done · 1 server or network · 2 usage · 3 not signed in or no \
        list chosen · 4 keyring unreachable · 5 changed elsewhere · 6 no such card or column · \
        7 refused by a rule"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand)]
pub enum Command {
    /// Open the board in the browser (what `davboard` alone does)
    Serve,
    /// Say who is signed in, on which list, and whether the keyring holds the password
    Status,
    /// Sign in: to a Nextcloud in the browser, or with --user to any CalDAV server
    Login(Login),
    /// Sign out here and revoke the board's app password on a Nextcloud
    Logout,
    /// List the account's task lists, or give one a colour
    Lists {
        #[command(subcommand)]
        change: Option<ListChange>,
    },
    /// Choose the task list the board shows, or where its columns file is kept
    Use(Use),
    /// List the cards
    Cards(Cards),
    /// Show the columns, or change them
    Columns {
        #[command(subcommand)]
        change: Option<ColumnChange>,
    },
    /// Show where this list reads a card's column from — the title or the tags — or set it
    #[command(
        long_about = "Show where this list reads a card's column from, or set it.\n\n\
        title (the default): a title that starts with a column's word in capitals \
        (ANGEBOT Müller) stands in that column, whatever its tags say, and a move writes \
        that word in front of the title as well as the column's tag. Works in every app, \
        also on a phone that shows no tags.\n\n\
        tags: the column is read from the tags alone, and a move changes only the tags; \
        a title is never read for a column and never rewritten. The column shows only in \
        apps that show tags.\n\n\
        Switching rewrites no card."
    )]
    StageRule {
        #[command(subcommand)]
        change: Option<StageRuleChange>,
    },
    /// Create a card
    Add(Add),
    /// Change a card's title, note, due date or tags
    Edit(Edit),
    /// Move a card into a column, or to a place within it
    Move(Move),
    /// Mark a card as done
    Complete(Target),
    /// Mark a completed card as open again
    Reopen(Target),
    /// Delete a card on the server, for every device
    Delete(Target),
    /// Search the account's address books for a contact to link a card to
    Contacts(Contacts),
    /// Show the calendars an appointment can be made in, or choose one for this list
    Calendars {
        #[command(subcommand)]
        change: Option<CalendarChange>,
    },
    /// Make an appointment for a card in the list's calendar
    Schedule(Schedule),
    /// Delete an appointment made for a card, in the calendar, for every device
    Unschedule(Target),
}

#[derive(Subcommand)]
pub enum ListChange {
    /// Give a list a colour every app that shows list colours sees: its path or its name, and #rrggbb
    Color { list: String, color: String },
}

#[derive(Args)]
pub struct Contacts {
    /// Part of a name, an organisation, a mail address or a number
    pub text: String,
}

#[derive(Subcommand)]
pub enum CalendarChange {
    /// Make this list's appointments in this calendar: its path or its name
    Use { calendar: String },
    /// Choose no calendar; appointments already made stay in theirs
    Clear,
}

#[derive(Args)]
pub struct Schedule {
    /// The card's uid
    pub id: String,
    /// YYYY-MM-DD for a whole day, or YYYY-MM-DDTHH:MM:SSZ
    #[arg(long)]
    pub start: String,
    /// The last day, or the instant it ends; without it one day, or one hour
    #[arg(long)]
    pub end: Option<String>,
    /// Where it takes place
    #[arg(long)]
    pub location: Option<String>,
}

#[derive(Args)]
pub struct Login {
    /// The server: a Nextcloud's address, or with --user the CalDAV address
    pub server: String,
    /// Sign in with user name and app password instead of the Nextcloud login
    #[arg(long)]
    pub user: Option<String>,
    /// Read the app password from standard input (with --user)
    #[arg(long, requires = "user")]
    pub password_stdin: bool,
}

#[derive(Args)]
pub struct Use {
    /// The task list: its path or its name, as `davboard lists` prints them
    pub list: Option<String>,
    /// Keep davboard.json, the columns, in this directory (a synced folder shares the board)
    #[arg(long)]
    pub settings_dir: Option<PathBuf>,
}

#[derive(Args)]
pub struct Cards {
    /// Only the cards of this column
    #[arg(long, conflicts_with = "no_column")]
    pub column: Option<String>,
    /// Only the cards in no column
    #[arg(long)]
    pub no_column: bool,
    /// Completed cards too
    #[arg(long)]
    pub all: bool,
}

#[derive(Subcommand)]
pub enum ColumnChange {
    /// Set all columns, in this order
    Set { names: Vec<String> },
    /// Add a column at the end
    Add { name: String },
    /// Rename a column, with its tag and its keyword on every card
    Rename { from: String, to: String },
    /// Remove a column; its cards keep tag and title
    Remove { name: String },
}

#[derive(Subcommand)]
pub enum StageRuleChange {
    /// Read the column from this, from now on; no card is rewritten
    Set { rule: RuleName },
}

/// A stage rule as the command line names it.
#[derive(Clone, Copy, ValueEnum)]
pub enum RuleName {
    /// The title's first word in capitals, then the tags; a move rewrites both
    Title,
    /// The tags alone; a move never touches the title
    Tags,
}

impl From<RuleName> for Rule {
    fn from(name: RuleName) -> Self {
        match name {
            RuleName::Title => Rule::Title,
            RuleName::Tags => Rule::Tags,
        }
    }
}

#[derive(Args)]
pub struct Add {
    /// The title, without the column's keyword: --column puts it in front (stage rule title)
    pub title: String,
    /// The column to put it in; without it the title's first word decides (stage rule title)
    #[arg(long)]
    pub column: Option<String>,
    /// A note under the title
    #[arg(long)]
    pub note: Option<String>,
    /// YYYY-MM-DD, or YYYY-MM-DDTHH:MM:SSZ
    #[arg(long)]
    pub due: Option<String>,
    /// A tag; repeat for more
    #[arg(long = "tag")]
    pub tags: Vec<String>,
}

#[derive(Args)]
pub struct Target {
    /// The card's uid
    pub id: String,
    /// Refuse unless the card still has this etag
    #[arg(long)]
    pub if_etag: Option<String>,
}

#[derive(Args)]
pub struct Edit {
    #[command(flatten)]
    pub target: Target,
    /// The whole new title, keyword included
    #[arg(long)]
    pub title: Option<String>,
    /// The note; an empty one removes it
    #[arg(long)]
    pub note: Option<String>,
    /// YYYY-MM-DD, YYYY-MM-DDTHH:MM:SSZ, or empty for none
    #[arg(long)]
    pub due: Option<String>,
    /// Add a tag; repeat for more
    #[arg(long = "add-tag")]
    pub add_tags: Vec<String>,
    /// Remove a tag; repeat for more
    #[arg(long = "remove-tag")]
    pub remove_tags: Vec<String>,
    /// Link a contact: its `href` from `davboard contacts`; repeat for more
    #[arg(long = "add-contact")]
    pub add_contacts: Vec<String>,
    /// Unlink a contact: its `href`, or its name; repeat for more
    #[arg(long = "remove-contact")]
    pub remove_contacts: Vec<String>,
}

#[derive(Args)]
pub struct Move {
    #[command(flatten)]
    pub target: Target,
    /// The column to move into
    #[arg(
        long,
        conflicts_with = "no_column",
        required_unless_present = "no_column"
    )]
    pub column: Option<String>,
    /// Move out of every column
    #[arg(long)]
    pub no_column: bool,
    /// Place it in front of this card (its uid); without it, at the end
    #[arg(long)]
    pub before: Option<String>,
}

/// Why a command failed.
#[derive(Debug)]
pub enum Failure {
    Board(BoardError),
    Open(OpenError),
    NotFound(String),
    Usage(String),
}

impl From<BoardError> for Failure {
    fn from(error: BoardError) -> Self {
        Failure::Board(error)
    }
}

impl From<OpenError> for Failure {
    fn from(error: OpenError) -> Self {
        Failure::Open(error)
    }
}

impl Failure {
    /// The exit code: one per thing a caller can do about it.
    #[must_use]
    pub fn code(&self) -> u8 {
        match self {
            Failure::Board(BoardError::Server(_) | BoardError::Denied)
            | Failure::Open(OpenError::Other(_)) => 1,
            Failure::Usage(_) => 2,
            Failure::Open(OpenError::NotSignedIn | OpenError::NoList) => 3,
            Failure::Open(OpenError::Keyring(_)) => 4,
            Failure::Board(BoardError::Conflict) => 5,
            Failure::NotFound(_) => 6,
            Failure::Board(
                BoardError::Invalid(_)
                | BoardError::Repeating
                | BoardError::ChangedDates
                | BoardError::ReadOnly,
            ) => 7,
        }
    }

    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            // A refusal by a rule says which rule it was.
            Failure::Board(error) => error.kind(),
            Failure::Open(OpenError::Other(_)) => "server",
            Failure::Usage(_) => "usage",
            Failure::Open(OpenError::NotSignedIn | OpenError::NoList) => "setup",
            Failure::Open(OpenError::Keyring(_)) => "keyring",
            Failure::NotFound(_) => "not_found",
        }
    }

    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Failure::Board(error) => error.to_string(),
            Failure::Open(error) => error.to_string(),
            Failure::NotFound(message) | Failure::Usage(message) => message.clone(),
        }
    }
}

type Done = Result<Value, Failure>;

/// Runs one command other than `serve` and returns what to print.
pub async fn run(command: Command, session: &Arc<Session>) -> Done {
    match command {
        Command::Serve => Err(Failure::Usage(
            "serve is started by the binary itself".into(),
        )),
        Command::Status => {
            let session = session.clone();
            Ok(json!(blocking(move || session.status()).await))
        }
        Command::Login(arguments) => sign_in(arguments, session).await,
        Command::Logout => {
            let http = net::client().map_err(OpenError::Other)?;
            let left_behind = setup::sign_out(session, &http).await?;
            Ok(json!({"signed_out": true, "left_behind": left_behind}))
        }
        Command::Lists { change: None } => {
            let (account, lists) = setup::lists(session).await?;
            Ok(lists.iter().map(|list| listed(&account, list)).collect())
        }
        Command::Lists {
            change: Some(ListChange::Color { list, color }),
        } => colour(session, &list, &color).await,
        Command::Use(arguments) => choose(arguments, session).await,
        // A search asks the address books and has no use for the task list.
        Command::Contacts(search) => {
            let held = session.clone();
            let mut board = blocking(move || held.board()).await?;
            let found = board.search_contacts(&search.text).await?;
            Ok(json!({"contacts": found}))
        }
        board_command => {
            let held = session.clone();
            let mut board = blocking(move || held.board()).await?;
            let view = if board_command.only_reads() {
                board.read().await?
            } else {
                board.load().await?
            };
            on_board(board_command, &mut board, view).await
        }
    }
}

impl Command {
    /// Whether the command only reads: then it writes nothing, not even
    /// the tags a load brings in line with titles (ARCHITECTURE.md §5).
    /// Every command is named, so a new one is decided here.
    fn only_reads(&self) -> bool {
        match self {
            Command::Status
            | Command::Lists { change: None }
            | Command::Cards(_)
            | Command::Contacts(_)
            | Command::Columns { change: None }
            | Command::StageRule { change: None }
            | Command::Calendars { change: None } => true,
            Command::Serve
            | Command::Lists { change: Some(_) }
            | Command::Login(_)
            | Command::Logout
            | Command::Use(_)
            | Command::Columns { change: Some(_) }
            | Command::StageRule { change: Some(_) }
            | Command::Calendars { change: Some(_) }
            | Command::Add(_)
            | Command::Edit(_)
            | Command::Move(_)
            | Command::Complete(_)
            | Command::Reopen(_)
            | Command::Delete(_)
            | Command::Schedule(_)
            | Command::Unschedule(_) => false,
        }
    }
}

async fn sign_in(arguments: Login, session: &Arc<Session>) -> Done {
    // A password kept for this run only is gone when the command ends, so
    // without a keyring there is nothing a login here could leave behind.
    let held = session.clone();
    if session.config.fixed.is_none() && !blocking(move || held.keeps_passwords()).await {
        return Err(OpenError::Keyring(
            "The system keyring cannot be reached, so a sign-in could not be kept. Run this \
             in an unlocked desktop session of this user, or sign in on the board's page."
                .into(),
        )
        .into());
    }
    let kept = if let Some(user) = arguments.user {
        if !arguments.password_stdin {
            return Err(Failure::Usage(
                "with --user, pass --password-stdin and pipe the app password in".into(),
            ));
        }
        let mut password = String::new();
        std::io::stdin()
            .read_to_string(&mut password)
            .map_err(|e| Failure::Usage(format!("reading the password: {e}")))?;
        setup::password(
            session,
            &arguments.server,
            &user,
            password.trim_end_matches(['\r', '\n']),
        )
        .await?
    } else {
        let http = net::client().map_err(OpenError::Other)?;
        let server = login::server_address(&arguments.server).map_err(OpenError::Other)?;
        let device = login::device_name();
        let flow = login::start(&http, &server, &device)
            .await
            .map_err(OpenError::Other)?;
        eprintln!(
            "Sign in on this page — it opens in your browser:\n\n  {}\n",
            flow.login_url
        );
        let _ = open::that_detached(&flow.login_url);
        let started = Instant::now();
        let granted = loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if let Some(granted) = login::poll(&http, &flow, &device)
                .await
                .map_err(OpenError::Other)?
            {
                break granted;
            }
            if started.elapsed() > Duration::from_mins(20) {
                return Err(OpenError::Other(
                    "The login was not finished within 20 minutes. Start it again.".into(),
                )
                .into());
            }
        };
        setup::nextcloud(session, granted).await?
    };
    let session = session.clone();
    let mut status = json!(blocking(move || session.status()).await);
    status["password_kept"] = json!(kept);
    Ok(status)
}

async fn choose(arguments: Use, session: &Arc<Session>) -> Done {
    if arguments.list.is_none() && arguments.settings_dir.is_none() {
        return Err(Failure::Usage("name a task list, or --settings-dir".into()));
    }
    // An account from the environment is not stored, so a choice made by
    // one command would be gone for the next.
    let stored = || match session.config.fixed {
        Some(_) => Err(Failure::Usage(
            "the account comes from the environment; DAVBOARD_LIST names its list".into(),
        )),
        None => Ok(()),
    };
    if let Some(wanted) = &arguments.list {
        let (_, lists) = setup::lists(session).await?;
        let list = named(&lists, wanted)?;
        stored()?;
        setup::choose(session, &list.href).await?;
    }
    if let Some(dir) = arguments.settings_dir {
        stored()?;
        let session = session.clone();
        blocking(move || session.update(|account| account.settings_dir = Some(dir))).await?;
    }
    let session = session.clone();
    Ok(json!(blocking(move || session.status()).await))
}

/// A task list as `lists` prints it.
fn listed(account: &Account, list: &List) -> Value {
    json!({
        "chosen": same_path(&list.href, &account.list),
        "href": list.href,
        "name": list.name,
        "color": list.color,
        "read_only": list.read_only,
    })
}

fn same_path(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

/// The one task list `wanted` names, by its path or its name.
fn named<'a>(lists: &'a [List], wanted: &str) -> Result<&'a List, Failure> {
    let mut named = lists.iter().filter(|list| {
        same_path(&list.href, wanted) || list.name.to_lowercase() == wanted.to_lowercase()
    });
    let (Some(list), None) = (named.next(), named.next()) else {
        let all: Vec<String> = lists
            .iter()
            .map(|list| format!("{} ({})", list.href, list.name))
            .collect();
        return Err(Failure::NotFound(format!(
            "“{wanted}” names not exactly one task list; there are: {}",
            all.join(", ")
        )));
    };
    Ok(list)
}

/// Gives a list a colour and answers with the list as the server holds it
/// afterwards, read back through the overview.
async fn colour(session: &Arc<Session>, wanted: &str, colour: &str) -> Done {
    let (_, lists) = setup::lists(session).await?;
    let list = named(&lists, wanted)?;
    // The list is named: no list needs to be chosen.
    let held = session.clone();
    let (_, dav) = blocking(move || held.dav()).await?;
    board::set_colour(&dav, list, colour).await?;
    let (account, lists) = setup::lists(session).await?;
    lists
        .iter()
        .find(|after| same_path(&after.href, &list.href))
        .map(|after| listed(&account, after))
        .ok_or_else(|| Failure::NotFound(format!("the list {} is gone", list.href)))
}

fn find<'a>(view: &'a View, target: &Target) -> Result<&'a Card, Failure> {
    let card = view
        .cards
        .iter()
        .find(|card| card.task.uid == target.id)
        .ok_or_else(|| Failure::NotFound(format!("no card with the uid {}", target.id)))?;
    match &target.if_etag {
        Some(etag) if *etag != card.etag => Err(BoardError::Conflict.into()),
        _ => Ok(card),
    }
}

fn column<'a>(view: &'a View, name: &str) -> Result<&'a str, Failure> {
    view.columns
        .iter()
        .find(|column| column.to_lowercase() == name.to_lowercase())
        .map(String::as_str)
        .ok_or_else(|| {
            Failure::NotFound(format!(
                "no column “{name}”; the columns are: {}",
                view.columns.join(", ")
            ))
        })
}

fn card(view: &View, uid: &str) -> Done {
    view.cards
        .iter()
        .find(|card| card.task.uid == uid)
        .map(|card| json!(card))
        .ok_or_else(|| Failure::NotFound(format!("the card {uid} is gone")))
}

fn columns(view: &View) -> Value {
    json!({
        "columns": view.columns,
        "suggestions": view.suggestions,
        "stage_rule": view.stage_rule,
    })
}

fn stage_rule(view: &View) -> Value {
    json!({"list": view.list, "stage_rule": view.stage_rule})
}

/// The cards a filter asks for, with the contacts and appointments of those.
fn list_cards(view: &View, filter: &Cards) -> Done {
    let wanted = match &filter.column {
        Some(name) => Some(Some(column(view, name)?.to_owned())),
        None if filter.no_column => Some(None),
        None => None,
    };
    let cards: Vec<&Card> = view
        .cards
        .iter()
        .filter(|card| filter.all || !card.task.completed)
        .filter(|card| wanted.as_ref().is_none_or(|column| *column == card.column))
        .collect();
    // Of the contacts and appointments, those of the cards listed.
    let linked = |href: &String| {
        cards
            .iter()
            .flat_map(|card| &card.task.contacts)
            .any(|contact| contact.href == *href)
    };
    let people: Vec<_> = view.people.values().filter(|p| linked(&p.href)).collect();
    let events: serde_json::Map<String, Value> = view
        .events
        .iter()
        .filter(|(uid, _)| cards.iter().any(|card| card.task.uid == **uid))
        .map(|(uid, events)| (uid.clone(), json!(events)))
        .collect();
    Ok(json!({
        "list": view.list,
        "columns": view.columns,
        "stage_rule": view.stage_rule,
        "cards": cards,
        "people": people,
        "events": events,
        "calendar": view.calendar,
        "problems": view.problems,
    }))
}

async fn on_board(command: Command, board: &mut Board, view: View) -> Done {
    match command {
        Command::Cards(filter) => list_cards(&view, &filter),
        Command::Columns { change: None } => Ok(columns(&view)),
        Command::Columns {
            change: Some(change),
        } => change_columns(board, &view, change).await,
        Command::StageRule { change: None } => Ok(stage_rule(&view)),
        Command::StageRule {
            change: Some(StageRuleChange::Set { rule }),
        } => Ok(stage_rule(&board.set_stage_rule(rule.into())?)),
        Command::Add(new) => {
            let column = match &new.column {
                Some(name) => Some(column(&view, name)?.to_owned()),
                None => None,
            };
            let before: Vec<&str> = view.cards.iter().map(|c| c.task.uid.as_str()).collect();
            let after = board
                .create(NewCard {
                    title: new.title,
                    note: new.note.unwrap_or_default(),
                    due: new.due.unwrap_or_default(),
                    tags: new.tags,
                    column,
                })
                .await?;
            after
                .cards
                .iter()
                .find(|card| !before.contains(&card.task.uid.as_str()))
                .map(|card| json!(card))
                .ok_or_else(|| Failure::NotFound("the new card is not on the list".into()))
        }
        Command::Edit(edit) => change_card(board, &view, edit).await,
        Command::Move(to) => {
            let found = find(&view, &to.target)?;
            let target = match &to.column {
                Some(name) => Some(column(&view, name)?),
                None => None,
            };
            let before = match &to.before {
                Some(uid) => Some(
                    view.cards
                        .iter()
                        .find(|card| card.task.uid == *uid)
                        .map(|card| card.href.as_str())
                        .ok_or_else(|| Failure::NotFound(format!("no card with the uid {uid}")))?,
                ),
                None => None,
            };
            let after = board
                .move_card(&found.href, &found.etag, target, before)
                .await?;
            card(&after, &to.target.id)
        }
        Command::Complete(target) => complete(board, &view, &target, true).await,
        Command::Reopen(target) => complete(board, &view, &target, false).await,
        Command::Delete(target) => {
            let found = find(&view, &target)?;
            board.delete(&found.href, &found.etag).await?;
            Ok(json!({"deleted": target.id, "title": found.task.title}))
        }
        Command::Calendars { change } => change_calendar(board, &view, change).await,
        Command::Schedule(wanted) => make_appointment(board, &view, wanted).await,
        Command::Unschedule(target) => delete_appointment(board, &view, &target).await,
        _ => Err(Failure::Usage("not a command on the board".into())),
    }
}

/// Makes an appointment for a card and answers with it.
async fn make_appointment(board: &mut Board, view: &View, wanted: Schedule) -> Done {
    let found = find(
        view,
        &Target {
            id: wanted.id.clone(),
            if_etag: None,
        },
    )?;
    let new = NewEvent {
        start: wanted.start,
        end: wanted.end.unwrap_or_default(),
        location: wanted.location.unwrap_or_default(),
    };
    let known = |view: &View| -> Vec<String> {
        let of_card = view.events.get(&wanted.id);
        of_card
            .into_iter()
            .flatten()
            .map(|event| event.uid.clone())
            .collect()
    };
    let before = known(view);
    let after = board.schedule(&found.href, &new).await?;
    after
        .events
        .get(&wanted.id)
        .into_iter()
        .flatten()
        .find(|event| !before.contains(&event.uid))
        .map(|event| json!(event))
        .ok_or_else(|| Failure::NotFound("the new appointment is not in the calendar".into()))
}

/// Deletes an appointment by its uid.
async fn delete_appointment(board: &mut Board, view: &View, target: &Target) -> Done {
    let event = view
        .events
        .values()
        .flatten()
        .find(|event| event.uid == target.id)
        .ok_or_else(|| Failure::NotFound(format!("no appointment with the uid {}", target.id)))?;
    if target
        .if_etag
        .as_ref()
        .is_some_and(|etag| *etag != event.etag)
    {
        return Err(BoardError::Conflict.into());
    }
    board.unschedule(&event.href, &event.etag).await?;
    Ok(json!({"deleted": target.id, "title": event.title, "start": event.start}))
}

async fn change_columns(board: &mut Board, view: &View, change: ColumnChange) -> Done {
    let view = match change {
        ColumnChange::Set { names } => board.set_columns(&names).await?,
        ColumnChange::Add { name } => {
            let mut names = view.columns.clone();
            names.push(name);
            board.set_columns(&names).await?
        }
        ColumnChange::Rename { from, to } => {
            let from = column(view, &from)?.to_owned();
            board.rename_column(&from, &to).await?
        }
        ColumnChange::Remove { name } => {
            let name = column(view, &name)?;
            let names: Vec<String> = view
                .columns
                .iter()
                .filter(|column| *column != name)
                .cloned()
                .collect();
            board.set_columns(&names).await?
        }
    };
    Ok(columns(&view))
}

/// Lists the calendars appointments can be made in, or picks this list's.
async fn change_calendar(board: &mut Board, view: &View, change: Option<CalendarChange>) -> Done {
    let calendars = board.calendars().await?;
    let path = |href: &str| href.trim_end_matches('/').to_owned();
    let chosen = match change {
        None => view.calendar.clone(),
        Some(CalendarChange::Clear) => board.set_calendar(None).await?.calendar,
        Some(CalendarChange::Use { calendar: wanted }) => {
            let mut named = calendars.iter().filter(|calendar| {
                path(&calendar.href) == path(&wanted)
                    || calendar.name.to_lowercase() == wanted.to_lowercase()
            });
            let (Some(calendar), None) = (named.next(), named.next()) else {
                let all: Vec<String> = calendars
                    .iter()
                    .map(|calendar| format!("{} ({})", calendar.href, calendar.name))
                    .collect();
                return Err(Failure::NotFound(format!(
                    "“{wanted}” names not exactly one calendar; there are: {}",
                    all.join(", ")
                )));
            };
            board.set_calendar(Some(&calendar.href)).await?.calendar
        }
    };
    Ok(calendars
        .into_iter()
        .map(|calendar| {
            json!({
                "chosen": chosen.as_deref().is_some_and(|c| path(c) == path(&calendar.href)),
                "href": calendar.href,
                "name": calendar.name,
                "color": calendar.color,
            })
        })
        .collect())
}

async fn change_card(board: &mut Board, view: &View, edit: Edit) -> Done {
    let found = find(view, &edit.target)?;
    let contacts = if edit.add_contacts.is_empty() && edit.remove_contacts.is_empty() {
        None
    } else {
        // Unlinked by the address `davboard contacts` printed, by its path
        // alone, or by the name the link carries.
        let gone = |contact: &ContactRef| {
            edit.remove_contacts.iter().any(|wanted| {
                contact.href == *wanted
                    || (wanted.starts_with('/') && contact.href.ends_with(wanted.as_str()))
                    || contact.name.to_lowercase() == wanted.to_lowercase()
            })
        };
        let mut contacts: Vec<ContactRef> = found
            .task
            .contacts
            .iter()
            .filter(|contact| !gone(contact))
            .cloned()
            .collect();
        for href in &edit.add_contacts {
            let person = board.person(href).await?;
            if !contacts.iter().any(|has| has.href == person.href) {
                contacts.push(ContactRef {
                    name: person.name,
                    href: person.href,
                });
            }
        }
        Some(contacts)
    };
    let tags = (!edit.add_tags.is_empty() || !edit.remove_tags.is_empty()).then(|| {
        let same = |a: &String, b: &String| a.to_lowercase() == b.to_lowercase();
        let mut tags: Vec<String> = found
            .task
            .tags
            .iter()
            .filter(|tag| !edit.remove_tags.iter().any(|gone| same(tag, gone)))
            .cloned()
            .collect();
        for tag in &edit.add_tags {
            if !tags.iter().any(|has| same(has, tag)) {
                tags.push(tag.clone());
            }
        }
        tags
    });
    let changes = Changes {
        title: edit.title,
        note: edit.note,
        due: edit.due,
        tags,
        contacts,
        ..Changes::default()
    };
    let after = board.edit(&found.href, &found.etag, &changes).await?;
    card(&after, &edit.target.id)
}

async fn complete(board: &mut Board, view: &View, target: &Target, done: bool) -> Done {
    let found = find(view, target)?;
    let changes = Changes {
        completed: Some(done),
        ..Changes::default()
    };
    let after = board.edit(&found.href, &found.etag, &changes).await?;
    card(&after, &target.id)
}
