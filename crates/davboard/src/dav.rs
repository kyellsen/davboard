//! The server side: one task list, read and written through `libdav` — and,
//! on the same account, the address books a task's contact is looked up in
//! and the calendar an appointment is made in.

use std::{fmt::Display, future::Future, time::Duration};

use http::{Method, Request, StatusCode, Uri, response::Parts};
use libdav::{
    CalDavClient, Depth, PropertyName,
    caldav::{FindCalendarHomeSet, GetCalendarResources},
    carddav::{FindAddressBookHomeSet, FindAddressBooks},
    dav::{
        Delete, FindCollections, FoundCollection, Propfind, PutResource, SetProperty, WebDavClient,
        WebDavError, make_relative_url,
    },
    names,
    requests::{DavRequest, ParseResponseError, xml_content_type_header},
    xmlutils::XmlNode,
};
use roxmltree::Node;
use tower_http::auth::AddAuthorization;

use crate::net;

type Http = AddAuthorization<net::Client>;

const CALENDAR: &str = "text/calendar; charset=utf-8";

const PRIVILEGE_SET: PropertyName = PropertyName::new(names::DAV, "current-user-privilege-set");
const PRIVILEGE: PropertyName = PropertyName::new(names::DAV, "privilege");

/// What a calendar is asked to be listed: its name, colour and place among
/// the lists, what it can hold, and what the account may do with it.
const LISTED: [&PropertyName; 5] = [
    &names::DISPLAY_NAME,
    &names::CALENDAR_COLOUR,
    &names::CALENDAR_ORDER,
    &names::SUPPORTED_CALENDAR_COMPONENT_SET,
    &PRIVILEGE_SET,
];

/// Whether `node` describes a calendar.
fn is_calendar(node: Node) -> bool {
    node.descendants()
        .find(|node| node.tag_name() == names::RESOURCETYPE)
        .is_some_and(|kind| kind.descendants().any(|n| n.tag_name() == names::CALENDAR))
}

/// The component a task list holds, and the one an appointment calendar
/// holds.
const TASKS: &str = "VTODO";
const EVENTS: &str = "VEVENT";

/// Whether the calendar `node` describes can hold `component`.
fn holds(node: Node, component: &str) -> bool {
    node.descendants()
        .filter(|node| node.tag_name() == names::COMP)
        .filter_map(|held| held.attribute("name"))
        .any(|name| name.eq_ignore_ascii_case(component))
}

/// Whether the account may only read the calendar `node` describes: the
/// server reports what the account may do (RFC 3744, 5.4), and neither
/// `write`, nor `write-content`, nor `all` is among it.
///
/// A server that reports nothing leaves the calendar writable, and so does
/// an empty set — that is how a server answers for a property it does not
/// have (a `propstat` of its own with 404). A calendar wrongly taken for
/// writable costs a refused write; one wrongly taken for read-only would
/// lock its owner out.
fn read_only(node: Node) -> bool {
    let granted: Vec<&str> = node
        .descendants()
        .filter(|node| node.tag_name() == PRIVILEGE_SET)
        .flat_map(|set| set.children())
        .filter(|node| node.tag_name() == PRIVILEGE)
        .flat_map(|privilege| privilege.children())
        .filter(|node| node.is_element() && node.tag_name().namespace() == Some(names::DAV))
        .map(|node| node.tag_name().name())
        .collect();
    !granted.is_empty()
        && !granted
            .iter()
            .any(|name| matches!(*name, "write" | "write-content" | "all"))
}

/// The calendars of a calendar home that can hold one kind of component —
/// tasks, or appointments — in one request, each with whether the account
/// may only read it.
///
/// libdav's listing reads a property's text, and what a calendar can hold is
/// a set of elements: asking each calendar for it (`GetSupportedComponents`)
/// costs a request per calendar, fourteen and more on a real account. So the
/// listing asks for the set too, libdav reads from the answer what it reads,
/// and the set is read from the same answer here. So is what the account may
/// do with each calendar.
struct FindCalendars<'a> {
    listing: FindCollections<'a>,
    component: &'static str,
}

impl<'a> FindCalendars<'a> {
    fn new(home: &'a str, component: &'static str) -> Self {
        Self {
            listing: FindCollections::new(home)
                .with_collection_type(&names::CALENDAR)
                .with_additional_properties(&LISTED),
            component,
        }
    }
}

impl DavRequest for FindCalendars<'_> {
    type Response = Vec<(FoundCollection, bool)>;
    type ParseError = ParseResponseError;
    type Error<E> = WebDavError<E>;

    fn prepare_request(&self, base_url: Uri) -> Result<Request<String>, http::Error> {
        self.listing.prepare_request(base_url)
    }

    fn parse_response(
        &self,
        parts: &Parts,
        body: &[u8],
    ) -> Result<Self::Response, ParseResponseError> {
        let calendars = self.listing.parse_response(parts, body)?.collections;
        let answer = roxmltree::Document::parse(std::str::from_utf8(body)?)?;
        // The responses libdav kept, by its own test, in the same order.
        let read: Vec<(bool, bool)> = answer
            .root_element()
            .descendants()
            .filter(|node| node.tag_name() == names::RESPONSE && is_calendar(*node))
            .map(|node| (holds(node, self.component), read_only(node)))
            .collect();
        if read.len() != calendars.len() {
            return Err(ParseResponseError::InvalidResponse(
                "the calendars of the listing could not be told apart".into(),
            ));
        }
        Ok(calendars
            .into_iter()
            .zip(read)
            .filter_map(|(calendar, (holds, read_only))| holds.then_some((calendar, read_only)))
            .collect())
    }
}

/// A report on one collection that answers with resources: their address,
/// their ETag and their data. `libdav` has the two it needs for a whole
/// collection and for named resources; a search by text and a query by
/// property are built here and read the same way.
struct Report<'a> {
    collection: &'a str,
    body: String,
    /// The property the data comes in: calendar data or address data.
    data: &'static PropertyName<'static, 'static>,
}

impl DavRequest for Report<'_> {
    type Response = Vec<Resource>;
    type ParseError = ParseResponseError;
    type Error<E> = WebDavError<E>;

    fn prepare_request(&self, base_url: Uri) -> Result<Request<String>, http::Error> {
        let (name, value) = xml_content_type_header();
        Request::builder()
            .method(Method::from_bytes(b"REPORT")?)
            .uri(make_relative_url(base_url, self.collection)?)
            .header("Depth", "1")
            .header(name, value)
            .body(self.body.clone())
    }

    fn parse_response(
        &self,
        parts: &Parts,
        body: &[u8],
    ) -> Result<Self::Response, ParseResponseError> {
        if !parts.status.is_success() {
            return Err(ParseResponseError::BadStatusCode(parts.status));
        }
        let answer = roxmltree::Document::parse(std::str::from_utf8(body)?)?;
        let text = |response: Node, wanted: &PropertyName| {
            response
                .descendants()
                .find(|node| node.tag_name() == *wanted)
                .and_then(|node| node.text())
                .map(str::to_owned)
        };
        Ok(answer
            .root_element()
            .children()
            .filter(|node| node.tag_name() == names::RESPONSE)
            .filter_map(|response| {
                Some(Resource {
                    href: path(text(response, &names::HREF)?.trim()),
                    etag: text(response, &names::GETETAG).unwrap_or_default(),
                    // A resource the server could not hand out has no data.
                    data: text(response, self.data)?,
                })
            })
            .collect())
    }
}

/// The path of an address a server answered with: some send it whole.
fn path(href: &str) -> String {
    href.parse::<Uri>()
        .ok()
        .filter(|uri| uri.scheme().is_some())
        .map_or_else(|| href.to_owned(), |uri| uri.path().to_owned())
}

const CARD_PROP: PropertyName = PropertyName::new(names::CARDDAV, "prop");
const CARD_TEXT_MATCH: PropertyName = PropertyName::new(names::CARDDAV, "text-match");
const CARD_LIMIT: PropertyName = PropertyName::new(names::CARDDAV, "limit");
const CARD_NRESULTS: PropertyName = PropertyName::new(names::CARDDAV, "nresults");
const CAL_PROP_FILTER: PropertyName = PropertyName::new(names::CALDAV, "prop-filter");

/// What a contact is asked for: what the board shows, and no photograph. A
/// server may send the whole card all the same (RFC 6352, 10.4.2).
const SHOWN: [&str; 9] = [
    "VERSION", "UID", "FN", "N", "ORG", "TEL", "EMAIL", "ADR", "URL",
];

/// What a search looks into.
const SEARCHED: [&str; 5] = ["FN", "ORG", "EMAIL", "TEL", "NICKNAME"];

/// `<D:prop>` asking for the ETag and the shown parts of a contact.
fn contact_prop() -> XmlNode<'static> {
    let shown = SHOWN
        .iter()
        .map(|name| XmlNode::new(&CARD_PROP).with_attributes(vec![("name", *name)]))
        .collect();
    XmlNode::new(&names::PROP).with_children(vec![
        XmlNode::new(&names::GETETAG),
        XmlNode::new(&names::ADDRESS_DATA).with_children(shown),
    ])
}

/// A calendar object, or a contact, as the server holds it.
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
    /// The server says the account may read this list and not write it.
    pub read_only: bool,
}

/// An address book the account offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    pub href: String,
    pub name: String,
}

/// What went wrong talking to the server.
#[derive(Debug, thiserror::Error)]
pub enum DavError {
    /// The item changed or went away on the server since it was read.
    #[error("the task changed on the server since it was loaded")]
    Conflict,
    /// The server answered a write with a refusal of its own: 403 where the
    /// account may not write, 507 where the space is used up. The server is
    /// there and the list can be read; this one change did not happen.
    #[error("{1}")]
    Refused(StatusCode, String),
    /// Anything else: the network, the credentials, the server's answer.
    #[error("{0}")]
    Server(String),
}

fn failed<E: Display>(what: &str) -> impl FnOnce(WebDavError<E>) -> DavError + '_ {
    move |error| match error {
        WebDavError::BadStatusCode(StatusCode::PRECONDITION_FAILED | StatusCode::NOT_FOUND) => {
            DavError::Conflict
        }
        WebDavError::BadStatusCode(StatusCode::UNAUTHORIZED) => DavError::Server(format!(
            "{what}: the server refused the sign-in (401). The app password may have been revoked — sign in again"
        )),
        other => DavError::Server(format!("{what}: {other}")),
    }
}

/// `failed` for a write: a status the server refuses it with is told apart
/// from a server that cannot be reached.
///
/// libdav reports a PUT the server refused for a CalDAV precondition —
/// `supported-calendar-component`, a calendar that does not take this kind
/// of entry — as `PreconditionFailed`. That is no lost race, whatever the
/// name says: nothing changed elsewhere, and reloading would not help. It
/// is a refusal, and is said as one.
fn refused<E: Display>(what: &str) -> impl FnOnce(WebDavError<E>) -> DavError + '_ {
    move |error| match error {
        WebDavError::PreconditionFailed(_) => DavError::Refused(
            StatusCode::FORBIDDEN,
            format!("{what}: the server does not take this kind of entry in this calendar"),
        ),
        WebDavError::BadStatusCode(status)
            if !matches!(
                status,
                StatusCode::UNAUTHORIZED | StatusCode::NOT_FOUND | StatusCode::PRECONDITION_FAILED
            ) =>
        {
            DavError::Refused(status, format!("{what}: {error}"))
        }
        other => failed(what)(other),
    }
}

/// A client bound to one server and, for the board, one task list.
pub struct Dav {
    client: CalDavClient<Http>,
    list: String,
    /// How long one request waits for the server's answer.
    timeout: Duration,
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
            timeout: net::TIMEOUT,
        }
    }

    /// The same client with another wait for an answer than `net::TIMEOUT`:
    /// a test of a server that never answers cannot wait that long.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Dav {
        self.timeout = timeout;
        self
    }

    /// The answer to one request, if it comes in time. A server that takes
    /// the connection and then says nothing would otherwise hold the board
    /// for as long as it likes; nothing is tried a second time.
    async fn in_time<T>(&self, what: &str, answer: impl Future<Output = T>) -> Result<T, DavError> {
        tokio::time::timeout(self.timeout, answer)
            .await
            .map_err(|_| {
                DavError::Server(format!(
                    "{what}: the server did not answer within {} seconds",
                    self.timeout.as_secs_f32()
                ))
            })
    }

    /// The answer to a request that reads.
    async fn read<T, E: Display>(
        &self,
        what: &str,
        answer: impl Future<Output = Result<T, WebDavError<E>>>,
    ) -> Result<T, DavError> {
        self.in_time(what, answer).await?.map_err(failed(what))
    }

    /// The answer to a request that writes.
    async fn write<T, E: Display>(
        &self,
        what: &str,
        answer: impl Future<Output = Result<T, WebDavError<E>>>,
    ) -> Result<T, DavError> {
        self.in_time(what, answer).await?.map_err(refused(what))
    }

    /// The path of the task list.
    #[must_use]
    pub fn list_href(&self) -> &str {
        &self.list
    }

    /// Every calendar object of the list.
    pub async fn list(&self) -> Result<Vec<Resource>, DavError> {
        let asked = self.client.request(GetCalendarResources::new(&self.list));
        let found = self.read("reading the task list", asked).await?;
        Ok(found.resources.into_iter().filter_map(resource).collect())
    }

    /// One calendar object, as the server holds it now.
    pub async fn fetch(&self, href: &str) -> Result<Resource, DavError> {
        self.fetch_in(&self.list, href, "reading the task").await
    }

    /// One calendar object of the calendar at `collection`.
    async fn fetch_in(
        &self,
        collection: &str,
        href: &str,
        what: &'static str,
    ) -> Result<Resource, DavError> {
        let asked = GetCalendarResources::new(collection).with_hrefs([href]);
        let found = self.read(what, self.client.request(asked)).await?;
        found
            .resources
            .into_iter()
            .find_map(resource)
            .ok_or(DavError::Conflict)
    }

    /// Stores a new calendar object under `<uid>.ics`; fails if it exists.
    pub async fn create(&self, uid: &str, data: &str) -> Result<Resource, DavError> {
        let href = format!("{}{uid}.ics", self.list);
        let put = PutResource::new(&href).create(data, CALENDAR);
        self.write("creating the task", self.client.request(put))
            .await?;
        self.fetch(&href).await
    }

    /// Replaces a calendar object if it still carries `etag`.
    ///
    /// The object is read back afterwards: a server may store other bytes
    /// than it was sent, and the next edit has to start from what it holds.
    pub async fn update(&self, href: &str, etag: &str, data: &str) -> Result<Resource, DavError> {
        let put = PutResource::new(href).update(data, CALENDAR, etag);
        self.write("writing the task", self.client.request(put))
            .await?;
        self.fetch(href).await
    }

    /// Deletes a calendar object if it still carries `etag`.
    pub async fn delete(&self, href: &str, etag: &str) -> Result<(), DavError> {
        let delete = Delete::new(href).with_etag(etag);
        self.write("deleting the task", self.client.request(delete))
            .await?;
        Ok(())
    }

    /// Writes the colour of the calendar at `href`, `#rrggbb`, into the
    /// property every client that shows list colours reads (Apple's
    /// `calendar-color`, as the listing asks for it). One `PROPPATCH`.
    pub async fn set_colour(&self, href: &str, colour: &str) -> Result<(), DavError> {
        let href = collection(href);
        let set = SetProperty::new(&href, &names::CALENDAR_COLOUR, Some(colour));
        self.write("setting the list's colour", self.client.request(set))
            .await?;
        Ok(())
    }

    /// The task list at `href`: `None` when nothing is there, or what is
    /// there is no calendar that holds tasks. One request, where finding it
    /// among `task_lists` would cost that whole search.
    pub async fn task_list(&self, href: &str) -> Result<Option<List>, DavError> {
        self.calendar(href, TASKS, "reading the task list").await
    }

    /// The calendar for appointments at `href`, with what the account may do
    /// in it: `None` when nothing is there, or what is there holds no
    /// appointments. One request.
    pub async fn event_calendar(&self, href: &str) -> Result<Option<List>, DavError> {
        self.calendar(href, EVENTS, "reading the calendar").await
    }

    /// The calendar at `href` that can hold `component`, asked alone.
    async fn calendar(
        &self,
        href: &str,
        component: &str,
        what: &str,
    ) -> Result<Option<List>, DavError> {
        let href = collection(href);
        let mut wanted = vec![&names::RESOURCETYPE];
        wanted.extend(LISTED);
        let asked = Propfind::new(&href)
            .with_properties(&wanted)
            .with_depth(Depth::Zero);
        let answer = match self.in_time(what, self.client.request(asked)).await? {
            Ok(answer) => answer,
            Err(WebDavError::BadStatusCode(StatusCode::NOT_FOUND)) => return Ok(None),
            Err(error) => return Err(failed(what)(error)),
        };
        let unreadable = |e: ParseResponseError| DavError::Server(format!("{what}: {e}"));
        let answer = answer.xml_tree().map_err(unreadable)?;
        let root = answer.root_element();
        if !is_calendar(root) || !holds(root, component) {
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
            read_only: read_only(root),
            href,
        }))
    }

    /// The account's collections that can hold tasks, found from the server
    /// URL by way of the principal and its calendar home.
    pub async fn task_lists(&self) -> Result<Vec<List>, DavError> {
        self.calendars(TASKS).await
    }

    /// The account's calendars that can hold appointments.
    pub async fn event_calendars(&self) -> Result<Vec<List>, DavError> {
        self.calendars(EVENTS).await
    }

    /// The server's address as a contact's link starts: scheme and host.
    #[must_use]
    pub fn origin(&self) -> String {
        let url = self.client.base_url();
        format!(
            "{}://{}",
            url.scheme_str().unwrap_or("https"),
            url.authority().map_or("", |authority| authority.as_str())
        )
    }

    /// The account, as the server names it.
    async fn principal(&self) -> Result<Option<Uri>, DavError> {
        let what = "finding the account";
        self.in_time(what, self.client.find_current_user_principal())
            .await?
            .map_err(|e| DavError::Server(format!("{what}: {e}")))
    }

    /// The account's address books, found by way of the principal and its
    /// address book home. A server without any answers with none.
    pub async fn address_books(&self) -> Result<Vec<Book>, DavError> {
        let homes = match self.principal().await? {
            Some(principal) => {
                let asked = FindAddressBookHomeSet::new(principal.path());
                self.read("finding the address books", self.client.request(asked))
                    .await?
                    .home_sets
            }
            None => Vec::new(),
        };
        let mut books = Vec::new();
        for home in homes {
            let asked = FindAddressBooks::new(home.path());
            let found = self
                .read("listing the address books", self.client.request(asked))
                .await?;
            for book in found.addressbooks {
                let name = book
                    .properties
                    .iter()
                    .find(|(name, _)| *name == &names::DISPLAY_NAME)
                    .and_then(|(_, value)| value.clone())
                    .unwrap_or_default();
                books.push(Book {
                    href: book.href,
                    name,
                });
            }
        }
        Ok(books)
    }

    /// The contacts at `hrefs`, all in the address book at `book`. One that
    /// is gone is left out.
    pub async fn contacts(&self, book: &str, hrefs: &[String]) -> Result<Vec<Resource>, DavError> {
        let mut multiget = XmlNode::new(&names::ADDRESSBOOK_MULTIGET);
        multiget.children = vec![contact_prop()];
        multiget.children.extend(
            hrefs
                .iter()
                .map(|href| XmlNode::new(&names::HREF).with_text(href)),
        );
        let asked = Report {
            collection: book,
            body: multiget.render_node(),
            data: &names::ADDRESS_DATA,
        };
        self.read("reading the contacts", self.client.request(asked))
            .await
    }

    /// The contacts of the address book at `book` whose name, organisation,
    /// mail address or number contains `text` — at most `limit`, where the
    /// server keeps to it.
    pub async fn search_contacts(
        &self,
        book: &str,
        text: &str,
        limit: usize,
    ) -> Result<Vec<Resource>, DavError> {
        let matches = SEARCHED
            .iter()
            .map(|name| {
                XmlNode::new(&names::PROP_FILTER)
                    .with_attributes(vec![("name", *name)])
                    .with_children(vec![
                        XmlNode::new(&CARD_TEXT_MATCH)
                            .with_attributes(vec![
                                ("collation", "i;unicode-casemap"),
                                ("match-type", "contains"),
                            ])
                            .with_text(text),
                    ])
            })
            .collect();
        let limit = limit.to_string();
        let query = XmlNode::new(&names::ADDRESSBOOK_QUERY).with_children(vec![
            contact_prop(),
            XmlNode::new(&names::ADDRESSBOOK_FILTER)
                .with_attributes(vec![("test", "anyof")])
                .with_children(matches),
            XmlNode::new(&CARD_LIMIT)
                .with_children(vec![XmlNode::new(&CARD_NRESULTS).with_text(&limit)]),
        ]);
        let asked = Report {
            collection: book,
            body: query.render_node(),
            data: &names::ADDRESS_DATA,
        };
        self.read("searching the address book", self.client.request(asked))
            .await
    }

    /// The appointments of the calendar at `calendar` that say which task
    /// they belong to (`RELATED-TO`).
    pub async fn linked_events(&self, calendar: &str) -> Result<Vec<Resource>, DavError> {
        let component = |name: &'static str, inside: XmlNode<'static>| {
            XmlNode::new(&names::COMP_FILTER)
                .with_attributes(vec![("name", name)])
                .with_children(vec![inside])
        };
        let linked = XmlNode::new(&CAL_PROP_FILTER).with_attributes(vec![("name", "RELATED-TO")]);
        let query = XmlNode::new(&names::CALENDAR_QUERY).with_children(vec![
            XmlNode::new(&names::PROP).with_children(vec![
                XmlNode::new(&names::GETETAG),
                XmlNode::new(&names::CALENDAR_DATA),
            ]),
            XmlNode::new(&names::FILTER)
                .with_children(vec![component("VCALENDAR", component(EVENTS, linked))]),
        ]);
        let asked = Report {
            collection: calendar,
            body: query.render_node(),
            data: &names::CALENDAR_DATA,
        };
        self.read("reading the appointments", self.client.request(asked))
            .await
    }

    /// Stores a new appointment under `<uid>.ics` in the calendar at
    /// `calendar`; fails if it exists.
    pub async fn create_event(
        &self,
        calendar: &str,
        uid: &str,
        data: &str,
    ) -> Result<Resource, DavError> {
        let calendar = collection(calendar);
        let href = format!("{calendar}{uid}.ics");
        let put = PutResource::new(&href).create(data, CALENDAR);
        self.write("creating the appointment", self.client.request(put))
            .await?;
        self.fetch_in(&calendar, &href, "reading the appointment")
            .await
    }

    /// Deletes an appointment if it still carries `etag`.
    pub async fn delete_event(&self, href: &str, etag: &str) -> Result<(), DavError> {
        let delete = Delete::new(href).with_etag(etag);
        self.write("deleting the appointment", self.client.request(delete))
            .await?;
        Ok(())
    }

    /// The account's calendars that can hold `component`, in the order the
    /// user gave them on the server.
    async fn calendars(&self, component: &'static str) -> Result<Vec<List>, DavError> {
        let principal = self.principal().await?;
        let homes = match &principal {
            Some(principal) => {
                let asked = FindCalendarHomeSet::new(principal.path());
                self.read("finding the calendar home", self.client.request(asked))
                    .await?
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
            let asked = FindCalendars::new(home.path(), component);
            let calendars = self
                .read("listing the calendars", self.client.request(asked))
                .await?;
            for (calendar, read_only) in calendars {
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
                        read_only,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// One response of a listing with this privilege set in it.
    fn listed(privileges: &str) -> String {
        format!(
            r#"<multistatus xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
  <response><href>/demo/list/</href>
    <propstat><prop><displayname>List</displayname>{privileges}</prop>
      <status>HTTP/1.1 200 OK</status></propstat>
  </response></multistatus>"#
        )
    }

    fn only_read(privileges: &str) -> bool {
        let answer = listed(privileges);
        let answer = roxmltree::Document::parse(&answer).unwrap();
        read_only(answer.root_element())
    }

    #[test]
    fn a_list_is_read_only_when_the_reported_privileges_hold_no_write() {
        // What Radicale reports for a collection the account may only read.
        assert!(only_read(
            "<current-user-privilege-set><privilege><read/></privilege>\
             <privilege><C:read-free-busy/></privilege></current-user-privilege-set>"
        ));
        // Writing properties is not writing tasks.
        assert!(only_read(
            "<current-user-privilege-set><privilege><read/></privilege>\
             <privilege><write-properties/></privilege></current-user-privilege-set>"
        ));
        // A privilege of that name from another namespace grants nothing.
        assert!(only_read(
            "<current-user-privilege-set><privilege><read/></privilege>\
             <privilege><C:write/></privilege></current-user-privilege-set>"
        ));
    }

    #[test]
    fn write_write_content_and_all_each_make_a_list_writable() {
        for granted in ["write", "write-content", "all"] {
            assert!(
                !only_read(&format!(
                    "<current-user-privilege-set><privilege><read/></privilege>\
                     <privilege><{granted}/></privilege></current-user-privilege-set>"
                )),
                "{granted}"
            );
        }
    }

    #[test]
    fn a_put_refused_for_a_calendar_precondition_is_a_refusal_and_no_conflict() {
        let error = WebDavError::<std::io::Error>::PreconditionFailed(
            names::SUPPORTED_CALENDAR_COMPONENT.into(),
        );
        let said = refused("creating the appointment")(error);
        assert!(
            matches!(&said, DavError::Refused(StatusCode::FORBIDDEN, message)
                if message == "creating the appointment: the server does not take this kind of entry in this calendar"),
            "{said:?}"
        );
        // What the page and the command say: the server did not allow it.
        assert!(matches!(
            crate::board::BoardError::from(said),
            crate::board::BoardError::Denied
        ));
        // A lost race is still one.
        let race = WebDavError::<std::io::Error>::BadStatusCode(StatusCode::PRECONDITION_FAILED);
        assert!(matches!(
            refused("writing the task")(race),
            DavError::Conflict
        ));
    }

    #[test]
    fn a_server_that_reports_no_privileges_leaves_the_list_writable() {
        assert!(!only_read(""));
        // A property the server does not have comes back empty, under 404.
        assert!(!only_read("<current-user-privilege-set/>"));
    }
}
