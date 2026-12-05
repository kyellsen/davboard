//! davboard — a local kanban board that is a view and editor on one `CalDAV`
//! task list. The list on the server is the only data; see `README.md`.

pub mod board;
pub mod config;
pub mod dav;
pub mod ical;
pub mod order;
pub mod server;
pub mod settings;
pub mod stage;
pub mod task;
