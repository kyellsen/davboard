//! davboard — a local kanban board that is a view and editor on one `CalDAV`
//! task list. The list on the server is the only data; see `README.md`.

pub mod account;
pub mod board;
pub mod cli;
pub mod config;
pub mod dav;
pub mod ical;
pub mod login;
pub mod net;
pub mod order;
pub mod secrets;
pub mod server;
pub mod session;
pub mod settings;
pub mod setup;
pub mod stage;
pub mod task;
