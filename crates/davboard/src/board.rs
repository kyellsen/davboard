//! The board: the task list as columns of cards, and every change to it.
//!
//! Nothing here is stored. `items` is the list as the server last showed it —
//! the calendar objects, raw, with their ETags — so that an edit can start
//! from the bytes the server holds and be refused when they have moved on.
//! The columns come from the settings file, read again for every view.
//!
//! Beside the tasks the board reads two things from the same account, and a
//! failure of either never keeps the tasks from showing: the contacts the
//! tasks link to (`vcard.rs`, read only) and the appointments made from
//! them (`event.rs`).

use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
};

use http::StatusCode;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    dav::{Book, Dav, DavError, List, Resource},
    event::{self, Event, NewEvent},
    ical::Item,
    order::{self, Placement},
    settings,
    stage::{self, Rule},
    task::{self, Changes, Task},
    vcard::Person,
};

/// How many contacts a search answers with at most.
const FOUND_AT_MOST: usize = 20;

/// A task on the board.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Card {
    pub href: String,
    pub etag: String,
    #[serde(flatten)]
    pub task: Task,
    /// The column the stage rules put it in; `None` is the catch-all.
    pub column: Option<String>,
    /// The stage keyword its title starts with, if any, as the list's stage
    /// rule reads it: a first word in capitals that names a column. The page
    /// shows the title without it; under `tags` there is none, and the title
    /// shows whole.
    pub keyword: Option<String>,
}

/// What the frontend draws.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct View {
    /// The path of the task list.
    pub list: String,
    pub columns: Vec<String>,
    /// Where this list reads a task's stage from.
    pub stage_rule: Rule,
    /// What could be a column and is none yet, the most used first: tags of
    /// open tasks, and under the `title` rule the first words in capitals of
    /// their titles from three letters on (`stage::suggested_capitals`).
    pub suggestions: Vec<String>,
    /// Every task, in manual order.
    pub cards: Vec<Card>,
    /// The contacts the cards link to, by the address their links name. A
    /// link whose contact is gone, or lies on another server, has none.
    pub people: BTreeMap<String, Person>,
    /// The appointments made from the cards, by the task's UID, the
    /// earliest first.
    pub events: BTreeMap<String, Vec<Event>>,
    /// The calendar this list's appointments are made in; `None` until one
    /// is picked.
    pub calendar: Option<String>,
    /// The account may read this list and not write it: no task on it is
    /// changed, here or by a load.
    pub read_only: bool,
    /// What could not be read beside the tasks, and what a load could not
    /// write, in sentences for the user.
    pub problems: Vec<String>,
}

/// A card to create.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NewCard {
    pub title: String,
    pub note: String,
    pub due: String,
    pub tags: Vec<String>,
    /// The column it was created in; a keyword in the title overrules it.
    pub column: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum BoardError {
    /// The task changed elsewhere; the caller reloads.
    #[error("this changed elsewhere since the board was loaded")]
    Conflict,
    /// The change breaks a rule; the message says which.
    #[error("{0}")]
    Invalid(String),
    /// A repeating task was to be completed. The board would write the end
    /// of the whole series; the task's own app completes one date.
    #[error("A repeating task is completed in the tasks app, which moves it to its next date.")]
    Repeating,
    /// A repeating task whose single dates were changed was to be changed.
    /// The board edits one VTODO, and this task is several.
    #[error("This repeating task has changed single dates. Change it in the tasks app.")]
    ChangedDates,
    /// A task was to be written on a list the server says the account may
    /// only read. Refused here, before any request.
    #[error("This account may only read this list.")]
    ReadOnly,
    /// The server answered a write with 403: the account may not make it.
    #[error("The server did not allow the change.")]
    Denied,
    /// The server or the settings file could not be reached.
    #[error("{0}")]
    Server(String),
}

impl From<DavError> for BoardError {
    fn from(error: DavError) -> Self {
        match error {
            DavError::Conflict => BoardError::Conflict,
            DavError::Refused(StatusCode::FORBIDDEN, _) => BoardError::Denied,
            DavError::Refused(_, message) | DavError::Server(message) => {
                BoardError::Server(message)
            }
        }
    }
}

impl From<task::Invalid> for BoardError {
    fn from(error: task::Invalid) -> Self {
        BoardError::Invalid(error.0)
    }
}

impl From<stage::MoveError> for BoardError {
    fn from(error: stage::MoveError) -> Self {
        BoardError::Invalid(error.to_string())
    }
}

impl BoardError {
    /// The name of this kind of failure, as both shells answer with it.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            BoardError::Conflict => "conflict",
            BoardError::Invalid(_) => "invalid",
            BoardError::Repeating => "repeating",
            BoardError::ChangedDates => "changed_dates",
            BoardError::ReadOnly => "read_only",
            BoardError::Denied => "denied",
            BoardError::Server(_) => "server",
        }
    }
}

type Result<T> = std::result::Result<T, BoardError>;

/// The columns of this list and the rule that puts a task in one, read from
/// the settings file for every change.
struct Layout {
    columns: Vec<String>,
    rule: Rule,
}

impl Layout {
    fn resolve(&self, task: &Task) -> stage::Stage {
        stage::resolve(self.rule, &task.title, &task.tags, &self.columns)
    }
}

pub struct Board {
    dav: Dav,
    settings: PathBuf,
    items: HashMap<String, Resource>,
    /// The linked contacts as the server last showed them.
    people: BTreeMap<String, Person>,
    /// The appointments of this list's tasks as the server last showed them.
    events: Vec<Event>,
    calendar: Option<String>,
    /// Where the account's address books are: asked once per board, because
    /// a search is typed letter by letter and the answer is three requests.
    books: Option<Vec<Book>>,
    /// The server says the account may only read this list.
    read_only: bool,
    /// Why the contacts, and why the appointments, could not be read; and
    /// why a load could not bring tasks in line with their titles.
    unread: [Option<String>; 3],
}

impl Board {
    #[must_use]
    pub fn new(dav: Dav, settings_dir: &Path) -> Board {
        Board {
            dav,
            settings: settings_dir.join(settings::FILE),
            items: HashMap::new(),
            people: BTreeMap::new(),
            events: Vec::new(),
            calendar: None,
            books: None,
            read_only: false,
            unread: [None, None, None],
        }
    }

    /// Tells the board whether the account may only read its list, as the
    /// server said when the list was chosen or listed (`setup.rs`).
    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
    }

    /// Reads the list from the server and brings the tags of open tasks in
    /// line with their titles (stage rule 1, under the `title` rule only);
    /// then the contacts the tasks link to and the appointments made from
    /// them. The page's load, and a command's that changes tasks.
    pub async fn load(&mut self) -> Result<View> {
        self.fetch(true).await
    }

    /// Reads the list like `load`, and writes nothing: the tags stay as the
    /// server holds them. The columns are the same either way, since under
    /// the `title` rule a title's keyword places its card whatever the tags
    /// say. A command that only reads uses this, so that asking what is on
    /// the board does not change the list (ARCHITECTURE.md §5).
    pub async fn read(&mut self) -> Result<View> {
        self.fetch(false).await
    }

    async fn fetch(&mut self, follow: bool) -> Result<View> {
        let resources = self.dav.list().await?;
        self.items = resources
            .into_iter()
            .filter(|resource| Item::parse(&resource.data).is_ok())
            .map(|resource| (resource.href.clone(), resource))
            .collect();
        let layout = self.layout()?;
        if follow {
            self.follow_titles(&layout).await?;
        } else {
            self.unread[2] = None;
        }
        self.calendar = self
            .settings()?
            .calendar_of(self.dav.list_href())
            .map(str::to_owned);
        self.read_people().await;
        self.read_events().await;
        Ok(self.view(layout))
    }

    /// Creates a card at the end of its column.
    pub async fn create(&mut self, new: NewCard) -> Result<View> {
        self.writable()?;
        let layout = self.layout()?;
        let (columns, rule) = (&layout.columns, layout.rule);
        let now = task::now();
        let uid = Uuid::new_v4().to_string();
        let mut item = Item::new(&uid, &now);
        let mut tags = new.tags;
        let mut title = new.title;
        // Created in a column, the card is put there like a dragged one —
        // unless its title names a column itself, which wins (rule 1). Under
        // the `tags` rule a title names nothing.
        if rule.keyword(&title, columns).is_none() {
            let placed = stage::move_to(rule, &title, &tags, columns, new.column.as_deref())?;
            tags = placed.tags;
            title = placed.title.unwrap_or(title);
        }
        let changes = Changes {
            title: Some(title),
            note: Some(new.note),
            due: Some(new.due),
            tags: Some(tags),
            ..Changes::default()
        };
        task::apply(&mut item, &changes, &now)?;
        follow_title(&mut item, &layout, &now)?;
        let column = layout.resolve(&Task::read(&item)).column;
        let last = self
            .column_cards(&layout, column.as_deref(), "")
            .last()
            .map(|c| c.task.sort);
        let sort = match last {
            Some(last) => last.saturating_add(order::STEP),
            None => task::default_sort(&now).unwrap_or(0),
        };
        let sorted = Changes {
            sort: Some(sort),
            ..Changes::default()
        };
        task::apply(&mut item, &sorted, &now)?;
        let stored = self.dav.create(&uid, &item.to_string()).await?;
        self.items.insert(stored.href.clone(), stored);
        Ok(self.view(layout))
    }

    /// Changes a card's own fields; a new keyword in the title moves it
    /// (under the `title` rule).
    pub async fn edit(&mut self, href: &str, etag: &str, changes: &Changes) -> Result<View> {
        let layout = self.layout()?;
        let mut item = self.changeable(href, etag)?;
        // Completed here, a repeating task would end as a whole: clients
        // that complete one date move the series on instead.
        if changes.completed == Some(true) && item.repeats() && !Task::read(&item).completed {
            return Err(BoardError::Repeating);
        }
        let now = task::now();
        // A contact named by its path on this server is linked by its
        // whole address, which is what the task carries.
        let mut changes = changes.clone();
        for contact in changes.contacts.iter_mut().flatten() {
            contact.href = self.absolute(contact.href.trim());
        }
        let changed = task::apply(&mut item, &changes, &now)?;
        let followed = follow_title(&mut item, &layout, &now)?;
        if changed || followed {
            self.write(href, &item).await?;
        }
        if changes.contacts.is_some() {
            self.read_people().await;
        }
        Ok(self.view(layout))
    }

    /// Moves a card into `column` (`None`: the catch-all), in front of the
    /// card `before` or to the end.
    pub async fn move_card(
        &mut self,
        href: &str,
        etag: &str,
        column: Option<&str>,
        before: Option<&str>,
    ) -> Result<View> {
        let layout = self.layout()?;
        let column = match column {
            Some(name) => Some(
                layout
                    .columns
                    .iter()
                    .find(|c| c.to_lowercase() == name.to_lowercase())
                    .ok_or(BoardError::Conflict)?
                    .as_str(),
            ),
            None => None,
        };
        let mut item = self.changeable(href, etag)?;
        let task = Task::read(&item);
        // A move within the column is a new place in its order and nothing
        // else: title and tags are written only when the column changes.
        let stays = layout.resolve(&task).column.as_deref() == column;
        let mut changes = Changes::default();
        if !stays {
            let moved = stage::move_to(
                layout.rule,
                &task.title,
                &task.tags,
                &layout.columns,
                column,
            )?;
            changes.title = moved.title;
            changes.tags = Some(moved.tags);
        }
        let others = self.column_cards(&layout, column, href);
        let index = match before {
            Some(before) => others
                .iter()
                .position(|card| card.href == before)
                .ok_or(BoardError::Conflict)?,
            None => others.len(),
        };
        let sorts: Vec<i64> = others.iter().map(|card| card.task.sort).collect();
        let now = task::now();
        match order::place(&sorts, index) {
            _ if others.is_empty() => {}
            Placement::Single(sort) => changes.sort = Some(sort),
            Placement::Renumber(mut values) => {
                changes.sort = Some(values.remove(index));
                for (card, sort) in others.iter().zip(values) {
                    // A card the board does not change keeps its number.
                    let mut other = match self.changeable(&card.href, &card.etag) {
                        Err(BoardError::ChangedDates) => continue,
                        other => other?,
                    };
                    let renumbered = Changes {
                        sort: Some(sort),
                        ..Changes::default()
                    };
                    if task::apply(&mut other, &renumbered, &now)? {
                        self.write(&card.href, &other).await?;
                    }
                }
            }
        }
        if task::apply(&mut item, &changes, &now)? {
            self.write(href, &item).await?;
        }
        Ok(self.view(layout))
    }

    pub async fn delete(&mut self, href: &str, etag: &str) -> Result<View> {
        self.writable()?;
        self.checked(href, etag)?;
        self.dav.delete(href, etag).await?;
        self.items.remove(href);
        Ok(self.view(self.layout()?))
    }

    /// Replaces the columns: a new one, a new order, one fewer.
    ///
    /// The list is read again first, and mirrored under the columns as they
    /// were: a task another client stored since the last load would
    /// otherwise meet rule 1 for the first time with the new columns, and
    /// lose a tag only because it is a column now.
    pub async fn set_columns(&mut self, columns: &[String]) -> Result<View> {
        let columns = settings::clean_columns(columns).map_err(BoardError::Invalid)?;
        self.load().await?;
        self.save(&columns)?;
        let layout = self.layout()?;
        self.follow_titles(&layout).await?;
        Ok(self.view(layout))
    }

    /// Sets where this list reads a task's stage from. No task is written,
    /// in either direction: under `tags` a title's keyword is just a word,
    /// and back under `title` the next load mirrors keywords into tags as
    /// it always does.
    pub fn set_stage_rule(&mut self, rule: Rule) -> Result<View> {
        let mut settings = self.settings()?;
        settings.set_stage_rule(self.dav.list_href(), rule);
        settings::save(&self.settings, &settings).map_err(|e| BoardError::Server(e.to_string()))?;
        Ok(self.view(self.layout()?))
    }

    /// Renames a column and, on every task, its tag and its title keyword.
    /// Starts from the list as the server holds it, as `set_columns` does.
    pub async fn rename_column(&mut self, from: &str, to: &str) -> Result<View> {
        self.writable()?;
        self.load().await?;
        let Layout { mut columns, rule } = self.layout()?;
        let at = columns
            .iter()
            .position(|c| c == from)
            .ok_or(BoardError::Conflict)?;
        to.clone_into(&mut columns[at]);
        let columns = settings::clean_columns(&columns).map_err(BoardError::Invalid)?;
        let to = columns[at].clone();
        let layout = Layout { columns, rule };
        let cards = self.cards(&layout);
        self.save(&layout.columns)?;
        let now = task::now();
        for card in cards {
            let Some(renamed) = stage::rename(rule, &card.task.title, &card.task.tags, from, &to)
            else {
                continue;
            };
            // A task the board does not change keeps the old name.
            let mut item = match self.changeable(&card.href, &card.etag) {
                Err(BoardError::ChangedDates) => continue,
                item => item?,
            };
            let changes = Changes {
                title: renamed.title,
                tags: Some(renamed.tags),
                ..Changes::default()
            };
            if task::apply(&mut item, &changes, &now)? {
                self.write(&card.href, &item).await?;
            }
        }
        self.follow_titles(&layout).await?;
        Ok(self.view(layout))
    }

    // ── The colour of a list: a property every client shares ───────────

    /// Writes the colour of a task list of the account (`set_colour`).
    pub async fn set_colour(&self, list: &List, colour: &str) -> Result<()> {
        set_colour(&self.dav, list, colour).await
    }

    // ── Contacts: read from the account's address books ────────────────

    /// The address of the contact at `href` as a task links it: with the
    /// server in front, where `href` is a path on this one.
    fn absolute(&self, href: &str) -> String {
        if href.starts_with('/') {
            format!("{}{href}", self.dav.origin())
        } else {
            href.to_owned()
        }
    }

    /// The path on this server a contact's address names; `None` for an
    /// address elsewhere.
    fn local(&self, href: &str) -> Option<String> {
        href.strip_prefix(&self.dav.origin())
            .filter(|path| path.starts_with('/'))
            .map(str::to_owned)
    }

    /// The contacts at these paths, each asked for in its address book.
    async fn fetch_people(&self, paths: &[String]) -> std::result::Result<Vec<Person>, DavError> {
        let mut by_book: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for path in paths {
            let book = path.rfind('/').map_or("/", |end| &path[..=end]);
            by_book.entry(book).or_default().push(path.clone());
        }
        let mut people = Vec::new();
        for (book, paths) in by_book {
            for resource in self.dav.contacts(book, &paths).await? {
                let href = self.absolute(&resource.href);
                people.extend(Person::read(&href, &resource.data));
            }
        }
        Ok(people)
    }

    /// Reads every contact a task links to. Without them the cards show the
    /// names their links carry, and the view says why.
    async fn read_people(&mut self) {
        let mut paths: Vec<String> = self
            .items
            .values()
            .filter_map(|resource| Item::parse(&resource.data).ok())
            .flat_map(|item| Task::read(&item).contacts)
            .filter_map(|contact| self.local(&contact.href))
            .collect();
        paths.sort();
        paths.dedup();
        match self.fetch_people(&paths).await {
            Ok(people) => {
                self.people = people
                    .into_iter()
                    .map(|person| (person.href.clone(), person))
                    .collect();
                self.unread[0] = None;
            }
            Err(error) => {
                self.unread[0] = Some(format!("The linked contacts could not be read: {error}"));
            }
        }
    }

    /// The contact at `href`, a path on this server or its whole address,
    /// as the address book holds it now.
    pub async fn person(&mut self, href: &str) -> Result<Person> {
        let missing = || BoardError::Invalid(format!("no contact at {href}"));
        let path = self
            .local(&self.absolute(href.trim()))
            .ok_or_else(missing)?;
        self.fetch_people(&[path])
            .await?
            .into_iter()
            .next()
            .ok_or_else(missing)
    }

    /// The contacts whose name, organisation, mail address or number
    /// contains `text`, from every address book of the account. Less than
    /// two letters find nobody.
    pub async fn search_contacts(&mut self, text: &str) -> Result<Vec<Person>> {
        let text = text.trim();
        if text.chars().count() < 2 {
            return Ok(Vec::new());
        }
        let books = if let Some(books) = &self.books {
            books.clone()
        } else {
            let books = self.dav.address_books().await?;
            self.books.insert(books).clone()
        };
        if books.is_empty() {
            return Err(BoardError::Invalid(
                "The server offers this account no address book to search.".into(),
            ));
        }
        let mut found: Vec<Person> = Vec::new();
        let mut failed = None;
        for book in &books {
            match self
                .dav
                .search_contacts(&book.href, text, FOUND_AT_MOST)
                .await
            {
                Ok(resources) => found.extend(resources.iter().filter_map(|resource| {
                    Person::read(&self.absolute(&resource.href), &resource.data)
                })),
                // One address book that cannot be searched does not hide
                // what the others hold.
                Err(error) => failed = Some(error),
            }
        }
        if let (true, Some(error)) = (found.is_empty(), failed) {
            return Err(error.into());
        }
        found.sort_by(|a, b| {
            (a.name.to_lowercase(), &a.href).cmp(&(b.name.to_lowercase(), &b.href))
        });
        found.truncate(FOUND_AT_MOST);
        Ok(found)
    }

    // ── Appointments: made in one calendar of the account ──────────────

    /// The account's calendars an appointment can be made in: those that
    /// hold appointments and that the account may write. A generated one,
    /// such as a Nextcloud's contact birthdays, is offered to read only.
    pub async fn calendars(&self) -> Result<Vec<List>> {
        let mut calendars = self.dav.event_calendars().await?;
        calendars.retain(|calendar| !calendar.read_only);
        Ok(calendars)
    }

    /// Picks the calendar this list's appointments are made in and read
    /// from, by its path; `None` takes it away, and the appointments stay
    /// where they are.
    pub async fn set_calendar(&mut self, calendar: Option<&str>) -> Result<View> {
        let same = |a: &str, b: &str| a.trim_end_matches('/') == b.trim_end_matches('/');
        let chosen = match calendar {
            Some(wanted) => {
                let found = self
                    .dav
                    .event_calendars()
                    .await?
                    .into_iter()
                    .find(|calendar| same(&calendar.href, wanted))
                    .ok_or_else(|| {
                        BoardError::Invalid(format!(
                            "{wanted} is no calendar of this account that holds appointments"
                        ))
                    })?;
                if found.read_only {
                    return Err(BoardError::ReadOnly);
                }
                Some(found.href)
            }
            None => None,
        };
        let mut settings = self.settings()?;
        settings.set_calendar(self.dav.list_href(), chosen.clone());
        settings::save(&self.settings, &settings).map_err(|e| BoardError::Server(e.to_string()))?;
        self.calendar = chosen;
        self.read_events().await;
        Ok(self.view(self.layout()?))
    }

    /// Reads the appointments of this list's tasks from the chosen calendar.
    async fn read_events(&mut self) {
        self.events.clear();
        self.unread[1] = None;
        let Some(calendar) = self.calendar.clone() else {
            return;
        };
        match self.dav.linked_events(&calendar).await {
            Ok(resources) => {
                self.events = resources.iter().filter_map(Event::read).collect();
            }
            Err(error) => {
                self.unread[1] = Some(format!("The appointments could not be read: {error}"));
            }
        }
    }

    /// Makes an appointment for the card at `href` in the chosen calendar.
    /// The task itself is not written: the appointment names it.
    ///
    /// The calendar is asked first what the account may do there: one chosen
    /// earlier may have become read-only since, and is then refused before
    /// anything is written.
    pub async fn schedule(&mut self, href: &str, new: &NewEvent) -> Result<View> {
        let layout = self.layout()?;
        let calendar = self.calendar.clone().ok_or_else(|| {
            BoardError::Invalid(
                "No calendar is chosen for this list's appointments. Pick one first.".into(),
            )
        })?;
        let resource = self.items.get(href).ok_or(BoardError::Conflict)?;
        let task = Task::read(&Item::parse(&resource.data).map_err(|_| BoardError::Conflict)?);
        match self.dav.event_calendar(&calendar).await? {
            Some(found) if found.read_only => return Err(BoardError::ReadOnly),
            Some(_) => {}
            None => {
                return Err(BoardError::Invalid(format!(
                    "{calendar} is no calendar of this account that holds appointments any more. Pick another."
                )));
            }
        }
        let uid = Uuid::new_v4().to_string();
        let item = event::build(&uid, &task.uid, &task.title, new, &task::now())?;
        let stored = self
            .dav
            .create_event(&calendar, &uid, &item.to_string())
            .await?;
        self.events.extend(Event::read(&stored));
        Ok(self.view(layout))
    }

    /// Deletes an appointment the board shows, if it still carries `etag`.
    pub async fn unschedule(&mut self, href: &str, etag: &str) -> Result<View> {
        let at = self
            .events
            .iter()
            .position(|event| event.href == href && event.etag == etag)
            .ok_or(BoardError::Conflict)?;
        self.dav.delete_event(href, etag).await?;
        self.events.remove(at);
        Ok(self.view(self.layout()?))
    }

    /// The settings file, with the columns of an older one handed to this
    /// list (`Settings::adopt`) and the file rewritten when that happened.
    fn settings(&self) -> Result<settings::Settings> {
        let failed = |e: std::io::Error| BoardError::Server(e.to_string());
        let mut settings = settings::load(&self.settings).map_err(failed)?;
        if settings.adopt(self.dav.list_href()) {
            settings::save(&self.settings, &settings).map_err(failed)?;
        }
        Ok(settings)
    }

    fn layout(&self) -> Result<Layout> {
        let settings = self.settings()?;
        let list = self.dav.list_href();
        Ok(Layout {
            columns: settings.columns_of(list).to_vec(),
            rule: settings.stage_rule_of(list),
        })
    }

    /// Keeps the columns of this list; other lists' columns stay as they are.
    fn save(&self, columns: &[String]) -> Result<()> {
        let mut settings = self.settings()?;
        settings.set_columns(self.dav.list_href(), columns.to_vec());
        settings::save(&self.settings, &settings).map_err(|e| BoardError::Server(e.to_string()))
    }

    /// The item at `href` as last loaded, if `etag` is still what the caller saw.
    fn checked(&self, href: &str, etag: &str) -> Result<Item> {
        let resource = self
            .items
            .get(href)
            .filter(|r| r.etag == etag)
            .ok_or(BoardError::Conflict)?;
        Item::parse(&resource.data).map_err(|_| BoardError::Conflict)
    }

    /// Refuses to write a task of a list the account may only read.
    fn writable(&self) -> Result<()> {
        if self.read_only {
            return Err(BoardError::ReadOnly);
        }
        Ok(())
    }

    /// The item at `href` to change it; none on a list the account may only
    /// read. A repeating task whose single dates were changed is refused: it
    /// is several VTODOs in one object, and the board edits one.
    fn changeable(&self, href: &str, etag: &str) -> Result<Item> {
        self.writable()?;
        let item = self.checked(href, etag)?;
        if item.has_changed_dates() {
            return Err(BoardError::ChangedDates);
        }
        Ok(item)
    }

    /// Writes an item over the version last loaded and keeps what the server
    /// then holds.
    async fn write(&mut self, href: &str, item: &Item) -> std::result::Result<(), DavError> {
        let etag = self
            .items
            .get(href)
            .map(|r| r.etag.clone())
            .ok_or(DavError::Conflict)?;
        let stored = self.dav.update(href, &etag, &item.to_string()).await?;
        self.items.insert(href.to_owned(), stored);
        Ok(())
    }

    /// Stage rule 1 over every open task. A task that changed elsewhere in
    /// the meantime is left for the next load. Under the `tags` rule there
    /// is no title to follow, and nothing is read for it; on a list the
    /// account may only read, nothing is written.
    ///
    /// A write the server refuses does not fail the load: the task is shown
    /// as the server holds it, and the view says once how many were left.
    /// A server that cannot be reached still fails it.
    async fn follow_titles(&mut self, layout: &Layout) -> Result<()> {
        self.unread[2] = None;
        if layout.rule == Rule::Tags || self.read_only {
            return Ok(());
        }
        let mut refused: Option<(usize, DavError)> = None;
        let now = task::now();
        let hrefs: Vec<String> = self.items.keys().cloned().collect();
        for href in hrefs {
            let Ok(mut item) = Item::parse(&self.items[&href].data) else {
                continue;
            };
            // Not a completed or cancelled task, and not one the board does
            // not change.
            if Task::read(&item).completed
                || item.has_changed_dates()
                || !follow_title(&mut item, layout, &now)?
            {
                continue;
            }
            match self.write(&href, &item).await {
                Ok(()) | Err(DavError::Conflict) => {}
                Err(error @ DavError::Refused(..)) => {
                    refused.get_or_insert((0, error)).0 += 1;
                }
                Err(error) => return Err(error.into()),
            }
        }
        self.unread[2] = refused.map(|(count, error)| {
            let (tasks, titles) = match count {
                1 => ("task", "its title"),
                _ => ("tasks", "their titles"),
            };
            let why = match error {
                DavError::Refused(StatusCode::FORBIDDEN, _) => {
                    "the server did not allow the change".to_owned()
                }
                other => other.to_string(),
            };
            format!("{count} {tasks} could not be brought in line with {titles}: {why}")
        });
        Ok(())
    }

    /// Every task as a card, in manual order.
    fn cards(&self, layout: &Layout) -> Vec<Card> {
        let mut cards: Vec<Card> = self
            .items
            .values()
            .filter_map(|resource| {
                let task = Task::read(&Item::parse(&resource.data).ok()?);
                Some(Card {
                    href: resource.href.clone(),
                    etag: resource.etag.clone(),
                    column: layout.resolve(&task).column,
                    keyword: layout
                        .rule
                        .keyword(&task.title, &layout.columns)
                        .map(str::to_owned),
                    task,
                })
            })
            .collect();
        // Open cards first, completed ones below them; within each, the
        // manual order.
        cards.sort_by(|a, b| {
            (a.task.completed, a.task.sort, &a.href).cmp(&(b.task.completed, b.task.sort, &b.href))
        });
        cards
    }

    /// The cards of one column in order, without the card at `except`.
    fn column_cards(&self, layout: &Layout, column: Option<&str>, except: &str) -> Vec<Card> {
        self.cards(layout)
            .into_iter()
            .filter(|card| card.column.as_deref() == column && card.href != except)
            .collect()
    }

    fn view(&self, layout: Layout) -> View {
        let cards = self.cards(&layout);
        let Layout { columns, rule } = layout;
        // A word in capitals that names no column is offered too, so that a
        // stage typed on the phone becomes a column without a write.
        let mut counts: Vec<(String, usize)> = Vec::new();
        for card in cards.iter().filter(|c| !c.task.completed) {
            let capitals = match rule {
                Rule::Title => stage::suggested_capitals(&card.task.title),
                Rule::Tags => None,
            };
            let mut named: Vec<&str> = Vec::new();
            for word in card.task.tags.iter().map(String::as_str).chain(capitals) {
                let known = |name: &str| name.to_lowercase() == word.to_lowercase();
                // Only what can be a column is offered as one, once per task.
                if columns.iter().any(|c| known(c))
                    || !stage::is_column_name(word)
                    || named.iter().any(|n| known(n))
                {
                    continue;
                }
                named.push(word);
                match counts.iter_mut().find(|(name, _)| known(name)) {
                    Some((_, count)) => *count += 1,
                    None => counts.push((word.to_owned(), 1)),
                }
            }
        }
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        // The appointments of the tasks on this list, each task's in order.
        let mut events: BTreeMap<String, Vec<Event>> = BTreeMap::new();
        for event in &self.events {
            if cards.iter().any(|card| card.task.uid == event.task) {
                events
                    .entry(event.task.clone())
                    .or_default()
                    .push(event.clone());
            }
        }
        for of_task in events.values_mut() {
            of_task.sort_by(|a, b| (&a.start, &a.href).cmp(&(&b.start, &b.href)));
        }
        View {
            list: self.dav.list_href().to_owned(),
            columns,
            stage_rule: rule,
            suggestions: counts.into_iter().map(|(name, _)| name).collect(),
            cards,
            people: self.people.clone(),
            events,
            calendar: self.calendar.clone(),
            read_only: self.read_only,
            problems: self.unread.iter().flatten().cloned().collect(),
        }
    }
}

/// Stage rule 1 on one item: the tags follow the title's keyword. True when
/// the item changed; never under the `tags` rule.
fn follow_title(item: &mut Item, layout: &Layout, now: &str) -> Result<bool> {
    let Some(tags) = layout.resolve(&Task::read(item)).tags else {
        return Ok(false);
    };
    let changes = Changes {
        tags: Some(tags),
        ..Changes::default()
    };
    Ok(task::apply(item, &changes, now)?)
}

/// Writes the colour of a task list of the account, `#rrggbb`, as the
/// overview of the lists found it (`setup::lists`): a property of the list on
/// the server, not of a task, and nothing the board keeps. A list the overview
/// says the account may only read is refused before any request. The caller
/// reads the overview again to show the colour the server holds now. It needs
/// no chosen list, only the account's client: the list is named.
pub async fn set_colour(dav: &Dav, list: &List, colour: &str) -> Result<()> {
    let colour = colour.trim();
    let hex = colour.strip_prefix('#').unwrap_or_default();
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(BoardError::Invalid(format!(
            "a colour is written #rrggbb, not “{colour}”"
        )));
    }
    if list.read_only {
        return Err(BoardError::ReadOnly);
    }
    let colour = format!("#{}", hex.to_ascii_lowercase());
    Ok(dav.set_colour(&list.href, &colour).await?)
}
