//! The board: the task list as columns of cards, and every change to it.
//!
//! Nothing here is stored. `items` is the list as the server last showed it —
//! the calendar objects, raw, with their ETags — so that an edit can start
//! from the bytes the server holds and be refused when they have moved on.
//! The columns come from the settings file, read again for every view.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    dav::{Dav, DavError, Resource},
    ical::Item,
    order::{self, Placement},
    settings, stage,
    task::{self, Changes, Task},
};

/// A task on the board.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Card {
    pub href: String,
    pub etag: String,
    #[serde(flatten)]
    pub task: Task,
    /// The column the stage rules put it in; `None` is the catch-all.
    pub column: Option<String>,
    /// The stage keyword its title starts with, if any.
    pub keyword: Option<String>,
}

/// What the frontend draws.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct View {
    /// The path of the task list.
    pub list: String,
    pub columns: Vec<String>,
    /// Tags of open tasks that could be a column and are none yet, the most
    /// used first.
    pub suggestions: Vec<String>,
    /// Every task, in manual order.
    pub cards: Vec<Card>,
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
    /// The server or the settings file could not be reached.
    #[error("{0}")]
    Server(String),
}

impl From<DavError> for BoardError {
    fn from(error: DavError) -> Self {
        match error {
            DavError::Conflict => BoardError::Conflict,
            DavError::Server(message) => BoardError::Server(message),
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

type Result<T> = std::result::Result<T, BoardError>;

pub struct Board {
    dav: Dav,
    settings: PathBuf,
    items: HashMap<String, Resource>,
}

impl Board {
    #[must_use]
    pub fn new(dav: Dav, settings_dir: &Path) -> Board {
        Board {
            dav,
            settings: settings_dir.join(settings::FILE),
            items: HashMap::new(),
        }
    }

    /// Reads the list from the server and brings the tags of open tasks in
    /// line with their titles (stage rule 1).
    pub async fn load(&mut self) -> Result<View> {
        let resources = self.dav.list().await?;
        self.items = resources
            .into_iter()
            .filter(|resource| Item::parse(&resource.data).is_ok())
            .map(|resource| (resource.href.clone(), resource))
            .collect();
        let columns = self.columns()?;
        self.follow_titles(&columns).await?;
        Ok(self.view(columns))
    }

    /// Creates a card at the end of its column.
    pub async fn create(&mut self, new: NewCard) -> Result<View> {
        let columns = self.columns()?;
        let now = task::now();
        let uid = Uuid::new_v4().to_string();
        let mut item = Item::new(&uid, &now);
        let mut tags = new.tags;
        let mut title = new.title;
        // Created in a column, the card is put there like a dragged one —
        // unless its title names a column itself, which wins (rule 1).
        let names_column = stage::resolve(&title, &tags, &columns).column.is_some()
            && stage::keyword(&title).is_some();
        if !names_column {
            let placed = stage::move_to(&title, &tags, &columns, new.column.as_deref())?;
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
        follow_title(&mut item, &columns, &now)?;
        let task = Task::read(&item);
        let column = stage::resolve(&task.title, &task.tags, &columns).column;
        let last = self
            .column_cards(&columns, column.as_deref(), "")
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
        Ok(self.view(columns))
    }

    /// Changes a card's own fields; a new keyword in the title moves it.
    pub async fn edit(&mut self, href: &str, etag: &str, changes: &Changes) -> Result<View> {
        let columns = self.columns()?;
        let mut item = self.checked(href, etag)?;
        let now = task::now();
        let changed = task::apply(&mut item, changes, &now)?;
        let followed = follow_title(&mut item, &columns, &now)?;
        if changed || followed {
            self.write(href, &item).await?;
        }
        Ok(self.view(columns))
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
        let columns = self.columns()?;
        let column = match column {
            Some(name) => Some(
                columns
                    .iter()
                    .find(|c| c.to_lowercase() == name.to_lowercase())
                    .ok_or(BoardError::Conflict)?
                    .as_str(),
            ),
            None => None,
        };
        let mut item = self.checked(href, etag)?;
        let task = Task::read(&item);
        // A move within the column is a new place in its order and nothing
        // else: title and tags are written only when the column changes.
        let stays = stage::resolve(&task.title, &task.tags, &columns)
            .column
            .as_deref()
            == column;
        let mut changes = Changes::default();
        if !stays {
            let moved = stage::move_to(&task.title, &task.tags, &columns, column)?;
            changes.title = moved.title;
            changes.tags = Some(moved.tags);
        }
        let others = self.column_cards(&columns, column, href);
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
                    let mut other = self.checked(&card.href, &card.etag)?;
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
        Ok(self.view(columns))
    }

    pub async fn delete(&mut self, href: &str, etag: &str) -> Result<View> {
        self.checked(href, etag)?;
        self.dav.delete(href, etag).await?;
        self.items.remove(href);
        Ok(self.view(self.columns()?))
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
        self.follow_titles(&columns).await?;
        Ok(self.view(columns))
    }

    /// Renames a column and, on every task, its tag and its title keyword.
    /// Starts from the list as the server holds it, as `set_columns` does.
    pub async fn rename_column(&mut self, from: &str, to: &str) -> Result<View> {
        self.load().await?;
        let mut columns = self.columns()?;
        let at = columns
            .iter()
            .position(|c| c == from)
            .ok_or(BoardError::Conflict)?;
        to.clone_into(&mut columns[at]);
        let columns = settings::clean_columns(&columns).map_err(BoardError::Invalid)?;
        let to = columns[at].clone();
        let cards = self.cards(&columns);
        self.save(&columns)?;
        let now = task::now();
        for card in cards {
            let Some(renamed) = stage::rename(&card.task.title, &card.task.tags, from, &to) else {
                continue;
            };
            let mut item = self.checked(&card.href, &card.etag)?;
            let changes = Changes {
                title: renamed.title,
                tags: Some(renamed.tags),
                ..Changes::default()
            };
            if task::apply(&mut item, &changes, &now)? {
                self.write(&card.href, &item).await?;
            }
        }
        self.follow_titles(&columns).await?;
        Ok(self.view(columns))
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

    fn columns(&self) -> Result<Vec<String>> {
        Ok(self.settings()?.columns_of(self.dav.list_href()).to_vec())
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

    /// Writes an item over the version last loaded and keeps what the server
    /// then holds.
    async fn write(&mut self, href: &str, item: &Item) -> Result<()> {
        let etag = self
            .items
            .get(href)
            .map(|r| r.etag.clone())
            .ok_or(BoardError::Conflict)?;
        let stored = self.dav.update(href, &etag, &item.to_string()).await?;
        self.items.insert(href.to_owned(), stored);
        Ok(())
    }

    /// Stage rule 1 over every open task. A task that changed elsewhere in
    /// the meantime is left for the next load.
    async fn follow_titles(&mut self, columns: &[String]) -> Result<()> {
        let now = task::now();
        let hrefs: Vec<String> = self.items.keys().cloned().collect();
        for href in hrefs {
            let Ok(mut item) = Item::parse(&self.items[&href].data) else {
                continue;
            };
            if Task::read(&item).completed || !follow_title(&mut item, columns, &now)? {
                continue;
            }
            match self.write(&href, &item).await {
                Ok(()) | Err(BoardError::Conflict) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// Every task as a card, in manual order.
    fn cards(&self, columns: &[String]) -> Vec<Card> {
        let mut cards: Vec<Card> = self
            .items
            .values()
            .filter_map(|resource| {
                let task = Task::read(&Item::parse(&resource.data).ok()?);
                Some(Card {
                    href: resource.href.clone(),
                    etag: resource.etag.clone(),
                    column: stage::resolve(&task.title, &task.tags, columns).column,
                    keyword: stage::keyword(&task.title).map(str::to_owned),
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
    fn column_cards(&self, columns: &[String], column: Option<&str>, except: &str) -> Vec<Card> {
        self.cards(columns)
            .into_iter()
            .filter(|card| card.column.as_deref() == column && card.href != except)
            .collect()
    }

    fn view(&self, columns: Vec<String>) -> View {
        let cards = self.cards(&columns);
        let mut counts: Vec<(String, usize)> = Vec::new();
        for tag in cards
            .iter()
            .filter(|c| !c.task.completed)
            .flat_map(|c| &c.task.tags)
        {
            let known = |name: &String| name.to_lowercase() == tag.to_lowercase();
            // Only what can be a column is offered as one.
            if columns.iter().any(known) || !stage::is_column_name(tag) {
                continue;
            }
            match counts.iter_mut().find(|(name, _)| known(name)) {
                Some((_, count)) => *count += 1,
                None => counts.push((tag.clone(), 1)),
            }
        }
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        View {
            list: self.dav.list_href().to_owned(),
            columns,
            suggestions: counts.into_iter().map(|(name, _)| name).collect(),
            cards,
        }
    }
}

/// Stage rule 1 on one item: the tags follow the title's keyword. True when
/// the item changed.
fn follow_title(item: &mut Item, columns: &[String], now: &str) -> Result<bool> {
    let task = Task::read(item);
    let Some(tags) = stage::resolve(&task.title, &task.tags, columns).tags else {
        return Ok(false);
    };
    let changes = Changes {
        tags: Some(tags),
        ..Changes::default()
    };
    Ok(task::apply(item, &changes, now)?)
}
