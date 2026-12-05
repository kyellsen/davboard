//! The CalDAV side: one task list, read and written through `libdav`.

use http::{StatusCode, Uri};
use hyper_util::{client::legacy::Client, rt::TokioExecutor};
use libdav::{
    CalDavClient,
    caldav::{
        CalendarComponent, FindCalendarHomeSet, FindCalendars, GetCalendarResources,
        GetSupportedComponents,
    },
    dav::{Delete, PutResource, WebDavClient, WebDavError},
    names,
};
use tower_http::auth::AddAuthorization;

use crate::net;

type Http = AddAuthorization<net::Client>;

const CALENDAR: &str = "text/calendar; charset=utf-8";

/// A calendar object as the server holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resource {
    pub href: String,
    pub etag: String,
    pub data: String,
}

/// A task list the account offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct List {
    pub href: String,
    pub name: String,
    /// The list's colour as the server keeps it (`#rrggbb`), if it has one.
    pub color: Option<String>,
}

/// What went wrong talking to the server.
#[derive(Debug, thiserror::Error)]
pub enum DavError {
    /// The item changed or went away on the server since it was read.
    #[error("the task changed on the server since it was loaded")]
    Conflict,
    /// Anything else: the network, the credentials, the server's answer.
    #[error("{0}")]
    Server(String),
}

fn failed<E: std::fmt::Display>(what: &str) -> impl FnOnce(WebDavError<E>) -> DavError + '_ {
    move |error| match error {
        WebDavError::PreconditionFailed(_)
        | WebDavError::BadStatusCode(StatusCode::PRECONDITION_FAILED | StatusCode::NOT_FOUND) => {
            DavError::Conflict
        }
        WebDavError::BadStatusCode(StatusCode::UNAUTHORIZED) => DavError::Server(format!(
            "{what}: the server refused the sign-in (401). The app password may have been revoked — sign in again"
        )),
        other => DavError::Server(format!("{what}: {other}")),
    }
}

/// A client bound to one server and, for the board, one task list.
pub struct Dav {
    client: CalDavClient<Http>,
    list: String,
}

impl Dav {
    /// `list` is the path of the task list's collection; it may be empty for
    /// a client that only looks for lists.
    pub fn new(url: &Uri, user: &str, password: &str, list: &str) -> Result<Dav, DavError> {
        let connector = net::connector().map_err(DavError::Server)?;
        let http = Client::builder(TokioExecutor::new()).build(connector);
        let http = AddAuthorization::basic(http, user, password);
        let mut list = list.to_owned();
        if !list.is_empty() && !list.ends_with('/') {
            list.push('/');
        }
        Ok(Dav {
            client: CalDavClient::new(WebDavClient::new(url.clone(), http)),
            list,
        })
    }

    /// The path of the task list.
    #[must_use]
    pub fn list_href(&self) -> &str {
        &self.list
    }

    /// Every calendar object of the list.
    pub async fn list(&self) -> Result<Vec<Resource>, DavError> {
        let found = self
            .client
            .request(GetCalendarResources::new(&self.list))
            .await
            .map_err(failed("reading the task list"))?;
        Ok(found.resources.into_iter().filter_map(resource).collect())
    }

    /// One calendar object, as the server holds it now.
    pub async fn fetch(&self, href: &str) -> Result<Resource, DavError> {
        let found = self
            .client
            .request(GetCalendarResources::new(&self.list).with_hrefs([href]))
            .await
            .map_err(failed("reading the task"))?;
        found
            .resources
            .into_iter()
            .find_map(resource)
            .ok_or(DavError::Conflict)
    }

    /// Stores a new calendar object under `<uid>.ics`; fails if it exists.
    pub async fn create(&self, uid: &str, data: &str) -> Result<Resource, DavError> {
        let href = format!("{}{uid}.ics", self.list);
        self.client
            .request(PutResource::new(&href).create(data, CALENDAR))
            .await
            .map_err(failed("creating the task"))?;
        self.fetch(&href).await
    }

    /// Replaces a calendar object if it still carries `etag`.
    ///
    /// The object is read back afterwards: a server may store other bytes
    /// than it was sent, and the next edit has to start from what it holds.
    pub async fn update(&self, href: &str, etag: &str, data: &str) -> Result<Resource, DavError> {
        self.client
            .request(PutResource::new(href).update(data, CALENDAR, etag))
            .await
            .map_err(failed("writing the task"))?;
        self.fetch(href).await
    }

    /// Deletes a calendar object if it still carries `etag`.
    pub async fn delete(&self, href: &str, etag: &str) -> Result<(), DavError> {
        self.client
            .request(Delete::new(href).with_etag(etag))
            .await
            .map_err(failed("deleting the task"))?;
        Ok(())
    }

    /// The account's collections that can hold tasks, found from the server
    /// URL by way of the principal and its calendar home.
    pub async fn task_lists(&self) -> Result<Vec<List>, DavError> {
        let principal = self
            .client
            .find_current_user_principal()
            .await
            .map_err(|e| DavError::Server(format!("finding the account: {e}")))?;
        let homes = match &principal {
            Some(principal) => {
                self.client
                    .request(FindCalendarHomeSet::new(principal.path()))
                    .await
                    .map_err(failed("finding the calendar home"))?
                    .home_sets
            }
            None => Vec::new(),
        };
        let homes = if homes.is_empty() {
            vec![self.client.base_url().clone()]
        } else {
            homes
        };
        let mut lists = Vec::new();
        for home in homes {
            let calendars = self
                .client
                .request(FindCalendars::new(home.path()))
                .await
                .map_err(failed("listing the calendars"))?
                .calendars;
            for calendar in calendars {
                let components = self
                    .client
                    .request(GetSupportedComponents::new(&calendar.href))
                    .await
                    .map_err(failed("reading a calendar's components"))?
                    .components;
                if !components.contains(&CalendarComponent::VTodo) {
                    continue;
                }
                // Name, colour and order come with the listing.
                let property = |wanted: &libdav::PropertyName| {
                    calendar
                        .properties
                        .iter()
                        .find(|(name, _)| *name == wanted)
                        .and_then(|(_, value)| value.clone())
                };
                let order = property(&names::CALENDAR_ORDER)
                    .and_then(|order| order.trim().parse::<i64>().ok())
                    .unwrap_or(i64::MAX);
                lists.push((
                    order,
                    List {
                        name: property(&names::DISPLAY_NAME).unwrap_or_default(),
                        color: property(&names::CALENDAR_COLOUR).and_then(|c| colour(&c)),
                        href: calendar.href,
                    },
                ));
            }
        }
        // The order the user gave the lists on the server, then by name.
        lists.sort_by(|(a, x), (b, y)| {
            a.cmp(b)
                .then_with(|| x.name.to_lowercase().cmp(&y.name.to_lowercase()))
        });
        Ok(lists.into_iter().map(|(_, list)| list).collect())
    }
}

/// A calendar colour as `#rrggbb`: servers also send `#rrggbbaa`, and
/// anything else is not passed on to the page.
fn colour(value: &str) -> Option<String> {
    let hex = value.trim().strip_prefix('#')?;
    let rgb = hex.get(..6)?;
    (matches!(hex.len(), 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| format!("#{}", rgb.to_lowercase()))
}

fn resource(fetched: libdav::FetchedResource) -> Option<Resource> {
    let content = fetched.content.ok()?;
    Some(Resource {
        href: fetched.href,
        etag: content.etag,
        data: content.data,
    })
}
