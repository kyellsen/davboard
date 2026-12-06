//! The CalDAV side: one task list, read and written through `libdav`.

use http::{Request, StatusCode, Uri, response::Parts};
use libdav::{
    CalDavClient, Depth, PropertyName,
    caldav::{FindCalendarHomeSet, GetCalendarResources},
    dav::{
        Delete, FindCollections, FoundCollection, Propfind, PutResource, WebDavClient, WebDavError,
    },
    names,
    requests::{DavRequest, ParseResponseError},
};
use roxmltree::Node;
use tower_http::auth::AddAuthorization;

use crate::net;

type Http = AddAuthorization<net::Client>;

const CALENDAR: &str = "text/calendar; charset=utf-8";

/// What a calendar is asked to be listed: its name, colour and place among
/// the lists, and what it can hold.
const LISTED: [&PropertyName; 4] = [
    &names::DISPLAY_NAME,
    &names::CALENDAR_COLOUR,
    &names::CALENDAR_ORDER,
    &names::SUPPORTED_CALENDAR_COMPONENT_SET,
];

/// Whether `node` describes a calendar.
fn is_calendar(node: Node) -> bool {
    node.descendants()
        .find(|node| node.tag_name() == names::RESOURCETYPE)
        .is_some_and(|kind| kind.descendants().any(|n| n.tag_name() == names::CALENDAR))
}

/// Whether the calendar `node` describes can hold tasks.
fn holds_tasks(node: Node) -> bool {
    node.descendants()
        .filter(|node| node.tag_name() == names::COMP)
        .filter_map(|component| component.attribute("name"))
        .any(|name| name.eq_ignore_ascii_case("VTODO"))
}

/// The calendars of a calendar home that can hold tasks, in one request.
///
/// libdav's listing reads a property's text, and what a calendar can hold is
/// a set of elements: asking each calendar for it (`GetSupportedComponents`)
/// costs a request per calendar, fourteen and more on a real account. So the
/// listing asks for the set too, libdav reads from the answer what it reads,
/// and the set is read from the same answer here.
struct FindTaskLists<'a>(FindCollections<'a>);

impl<'a> FindTaskLists<'a> {
    fn new(home: &'a str) -> Self {
        Self(
            FindCollections::new(home)
                .with_collection_type(&names::CALENDAR)
                .with_additional_properties(&LISTED),
        )
    }
}

impl DavRequest for FindTaskLists<'_> {
    type Response = Vec<FoundCollection>;
    type ParseError = ParseResponseError;
    type Error<E> = WebDavError<E>;

    fn prepare_request(&self, base_url: Uri) -> Result<Request<String>, http::Error> {
        self.0.prepare_request(base_url)
    }

    fn parse_response(
        &self,
        parts: &Parts,
        body: &[u8],
    ) -> Result<Self::Response, ParseResponseError> {
        let calendars = self.0.parse_response(parts, body)?.collections;
        let answer = roxmltree::Document::parse(std::str::from_utf8(body)?)?;
        // The responses libdav kept, by its own test, in the same order.
        let holds: Vec<bool> = answer
            .root_element()
            .descendants()
            .filter(|node| node.tag_name() == names::RESPONSE && is_calendar(*node))
            .map(holds_tasks)
            .collect();
        if holds.len() != calendars.len() {
            return Err(ParseResponseError::InvalidResponse(
                "the calendars of the listing could not be told apart".into(),
            ));
        }
        Ok(calendars
            .into_iter()
            .zip(holds)
            .filter_map(|(calendar, holds)| holds.then_some(calendar))
            .collect())
    }
}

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
    /// a client that only looks for lists. `http` carries the connections:
    /// clients made from clones of one share them.
    #[must_use]
    pub fn new(http: net::Client, url: &Uri, user: &str, password: &str, list: &str) -> Dav {
        let http = AddAuthorization::basic(http, user, password);
        Dav {
            client: CalDavClient::new(WebDavClient::new(url.clone(), http)),
            list: collection(list),
        }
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

    /// The task list at `href`: `None` when nothing is there, or what is
    /// there is no calendar that holds tasks. One request, where finding it
    /// among `task_lists` would cost that whole search.
    pub async fn task_list(&self, href: &str) -> Result<Option<List>, DavError> {
        let href = collection(href);
        let mut wanted = vec![&names::RESOURCETYPE];
        wanted.extend(LISTED);
        let asked = Propfind::new(&href)
            .with_properties(&wanted)
            .with_depth(Depth::Zero);
        let answer = match self.client.request(asked).await {
            Ok(answer) => answer,
            Err(WebDavError::BadStatusCode(StatusCode::NOT_FOUND)) => return Ok(None),
            Err(error) => return Err(failed("reading the task list")(error)),
        };
        let unreadable =
            |e: ParseResponseError| DavError::Server(format!("reading the task list: {e}"));
        let answer = answer.xml_tree().map_err(unreadable)?;
        let root = answer.root_element();
        if !is_calendar(root) || !holds_tasks(root) {
            return Ok(None);
        }
        let text = |wanted: &PropertyName| {
            root.descendants()
                .find(|node| node.tag_name() == *wanted)
                .and_then(|node| node.text())
        };
        Ok(Some(List {
            name: text(&names::DISPLAY_NAME).unwrap_or_default().to_owned(),
            color: text(&names::CALENDAR_COLOUR).and_then(colour),
            href,
        }))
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
                .request(FindTaskLists::new(home.path()))
                .await
                .map_err(failed("listing the calendars"))?;
            for calendar in calendars {
                // Name, colour and order come with the listing.
                let property = |wanted: &PropertyName| {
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

/// The path of a collection: with its closing slash, and empty when there
/// is none.
fn collection(href: &str) -> String {
    let mut href = href.to_owned();
    if !href.is_empty() && !href.ends_with('/') {
        href.push('/');
    }
    href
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
