//! The board against a real CalDAV server: Radicale, started for each test
//! (`support::Radicale`).
//!
//! What these prove that the unit tests cannot: that a write reaches the
//! server with `If-Match`, that a change made elsewhere is refused, and that
//! an item which went through the server and back differs from what the
//! server held only in the properties the board owns.
//!
//! Some tests put a proxy between the board and Radicale (`Proxy`). It counts
//! the board's writes, because an ETag cannot tell a write that changed
//! nothing: Radicale's ETag is a hash of the content, and the board's stamps
//! have a resolution of one second. It can also let another client change a
//! task just before the board's write of it arrives.

mod support;

use std::{
    collections::HashSet,
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{ConnectInfo, Request, State},
    response::Response,
};
use http_body_util::BodyExt;
use libdav::{
    caldav::{CalendarComponent, CreateCalendar},
    carddav::CreateAddressBook,
    dav::{Delete, PutResource, WebDavClient},
};
use support::Radicale;

use clap::Parser;
use davboard::{
    board::{Board, BoardError, Card, NewCard, View},
    cli,
    config::{Config, Fixed},
    dav::{Dav, DavError},
    event::NewEvent,
    ical::Item,
    net,
    session::{OpenError, Session},
    settings, setup,
    stage::Rule,
    task::{Changes, ContactRef},
};

/// A Radicale with one empty task list, and a settings directory for the
/// board; both go when this is dropped.
struct Server {
    _radicale: Radicale,
    url: String,
    list: String,
    settings: PathBuf,
}

impl Server {
    fn start() -> Server {
        let radicale = Radicale::start();
        let settings = std::env::temp_dir().join(format!("davboard-test-{}", uuid::Uuid::new_v4()));
        Server {
            url: radicale.url.clone(),
            list: radicale.list.clone(),
            _radicale: radicale,
            settings,
        }
    }

    fn dav(&self) -> Dav {
        let http = net::client().unwrap();
        Dav::new(http, &self.url.parse().unwrap(), "demo", "demo", &self.list)
    }

    /// A board over this server with the given columns.
    fn board(&self, columns: &[&str]) -> Board {
        let columns = settings::Settings {
            columns: columns.iter().map(|c| (*c).to_owned()).collect(),
            ..settings::Settings::default()
        };
        settings::save(&self.settings.join(settings::FILE), &columns).unwrap();
        Board::new(self.dav(), &self.settings)
    }

    /// Stores a calendar object as another client would.
    async fn put(&self, uid: &str, body: &str) -> String {
        self.dav()
            .create(uid, &calendar(uid, body))
            .await
            .unwrap()
            .href
    }

    /// Makes a calendar beside the task list, for these kinds of entries.
    async fn calendar(&self, name: &str, components: &[CalendarComponent]) -> String {
        let href = format!("/demo/{}/", name.to_lowercase());
        let made = CreateCalendar::new(&href)
            .with_display_name(name)
            .with_components(components);
        self.other_client().request(made).await.unwrap();
        href
    }

    /// Another client of the account: it writes where the board only reads.
    fn other_client(&self) -> WebDavClient<tower_http::auth::AddAuthorization<net::Client>> {
        self.client_of("demo")
    }

    /// A client of `user`: the test server takes any name and any password.
    fn client_of(
        &self,
        user: &str,
    ) -> WebDavClient<tower_http::auth::AddAuthorization<net::Client>> {
        let http = tower_http::auth::AddAuthorization::basic(net::client().unwrap(), user, user);
        WebDavClient::new(self.url.parse().unwrap(), http)
    }

    /// Makes an address book beside the task list.
    async fn book(&self, name: &str) -> String {
        let href = format!("/demo/{}/", name.to_lowercase());
        let made = CreateAddressBook::new(&href).with_display_name(name);
        self.other_client().request(made).await.unwrap();
        href
    }

    /// Stores a new object at `href` as another client would: a vCard in an
    /// address book, an event in a calendar.
    async fn store(&self, href: &str, data: &str, content_type: &str) {
        let put = PutResource::new(href).create(data, content_type);
        self.other_client().request(put).await.unwrap();
    }

    /// What the server holds at each of `hrefs`, byte for byte.
    async fn held(&self, hrefs: &[&str]) -> Vec<String> {
        let dav = self.dav();
        let mut held = Vec::new();
        for href in hrefs {
            held.push(dav.fetch(href).await.unwrap().data);
        }
        held
    }
}

/// A calendar object with one task, as another client writes it.
fn calendar(uid: &str, body: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//other client//EN\r\nBEGIN:VTODO\r\n\
         UID:{uid}\r\nDTSTAMP:20261201T080000Z\r\n{}\r\nEND:VTODO\r\nEND:VCALENDAR\r\n",
        body.trim().replace('\n', "\r\n")
    )
}

/// What the proxy saw and what it is to do.
#[derive(Default)]
struct Seen {
    /// The path of every PUT that passed, in order.
    puts: Vec<String>,
    /// Every request that passed, as `METHOD path`, in order.
    requests: Vec<String>,
    /// Where the requests came from: one address per connection.
    peers: HashSet<SocketAddr>,
    /// Before the first PUT to this path passes, another client stores this
    /// calendar object there.
    meddle: Option<(String, String)>,
    /// A PUT to this path is answered with 403 and does not pass.
    forbidden: Option<String>,
}

/// A proxy in front of a `Server`, on a loopback port of its own.
#[derive(Clone)]
struct Proxy {
    url: String,
    target: String,
    http: net::Client,
    seen: Arc<Mutex<Seen>>,
}

impl Proxy {
    async fn start(server: &Server) -> Proxy {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy = Proxy {
            url: format!(
                "http://127.0.0.1:{}/",
                listener.local_addr().unwrap().port()
            ),
            target: server.url.trim_end_matches('/').to_owned(),
            http: net::client().unwrap(),
            seen: Arc::default(),
        };
        let router = Router::new()
            .fallback(forward)
            .with_state(proxy.clone())
            .into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        proxy
    }

    /// A board that reaches `server` through this proxy, with the columns
    /// `server.board` was last given.
    fn board(&self, server: &Server) -> Board {
        let url = self.url.parse().unwrap();
        let dav = Dav::new(net::client().unwrap(), &url, "demo", "demo", &server.list);
        Board::new(dav, &server.settings)
    }

    /// The paths written since the last call.
    fn puts(&self) -> Vec<String> {
        let mut puts = std::mem::take(&mut self.seen.lock().unwrap().puts);
        puts.sort();
        puts
    }

    /// The requests since the last call, as `METHOD path`.
    fn requests(&self) -> Vec<String> {
        std::mem::take(&mut self.seen.lock().unwrap().requests)
    }

    /// How many connections the requests came over, so far.
    fn connections(&self) -> usize {
        self.seen.lock().unwrap().peers.len()
    }

    /// A session of the account `demo` on `server`'s list, reaching it
    /// through this proxy.
    fn session(&self, server: &Server) -> Arc<Session> {
        self.session_on(server, &server.list)
    }

    /// A session of the account `demo` on the list at `list`.
    fn session_on(&self, server: &Server, list: &str) -> Arc<Session> {
        Arc::new(Session::new(Config {
            config_dir: server.settings.clone(),
            settings_dir: Some(server.settings.clone()),
            port: 0,
            open_browser: false,
            keyring: false,
            fixed: Some(Fixed {
                url: self.url.clone(),
                user: "demo".into(),
                password: "demo".into(),
                list: list.to_owned(),
            }),
        }))
    }

    fn meddle(&self, href: &str, data: String) {
        self.seen.lock().unwrap().meddle = Some((href.to_owned(), data));
    }

    fn forbid(&self, href: &str) {
        self.seen.lock().unwrap().forbidden = Some(href.to_owned());
    }

    async fn send(&self, request: http::Request<String>) -> Response {
        let answer = self.http.request(request).await.unwrap();
        let (parts, body) = answer.into_parts();
        let body = body.collect().await.unwrap().to_bytes();
        let mut response = Response::new(Body::from(body));
        *response.status_mut() = parts.status;
        for (name, value) in &parts.headers {
            if name != http::header::TRANSFER_ENCODING && name != http::header::CONTENT_LENGTH {
                response.headers_mut().append(name, value.clone());
            }
        }
        response
    }
}

async fn forward(
    State(proxy): State<Proxy>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let path = parts.uri.path().to_owned();
    {
        let mut seen = proxy.seen.lock().unwrap();
        seen.requests.push(format!("{} {path}", parts.method));
        seen.peers.insert(peer);
    }
    let target = format!(
        "{}{}",
        proxy.target,
        parts.uri.path_and_query().map_or("/", |p| p.as_str())
    );
    if parts.method == http::Method::PUT {
        let meddle = {
            let mut seen = proxy.seen.lock().unwrap();
            seen.puts.push(path.clone());
            if seen.forbidden.as_deref() == Some(path.as_str()) {
                let mut forbidden = Response::new(Body::from("Forbidden"));
                *forbidden.status_mut() = http::StatusCode::FORBIDDEN;
                return forbidden;
            }
            seen.meddle
                .take_if(|(href, _)| *href == path)
                .map(|(_, data)| data)
        };
        if let Some(data) = meddle {
            let mut elsewhere = http::Request::put(&target)
                .header(http::header::CONTENT_TYPE, "text/calendar")
                .body(data)
                .unwrap();
            elsewhere.headers_mut().insert(
                http::header::AUTHORIZATION,
                parts.headers[http::header::AUTHORIZATION].clone(),
            );
            let stored = proxy.send(elsewhere).await;
            assert!(
                stored.status().is_success(),
                "the other client's write failed"
            );
        }
    }
    let body = to_bytes(body, usize::MAX).await.unwrap();
    let mut onward = http::Request::builder()
        .method(parts.method)
        .uri(&target)
        .body(String::from_utf8(body.to_vec()).unwrap())
        .unwrap();
    for (name, value) in &parts.headers {
        if name != http::header::HOST && name != http::header::CONTENT_LENGTH {
            onward.headers_mut().append(name, value.clone());
        }
    }
    proxy.send(onward).await
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.settings);
    }
}

fn card<'a>(view: &'a View, title: &str) -> &'a Card {
    view.cards
        .iter()
        .find(|card| card.task.title == title)
        .unwrap_or_else(|| panic!("no card titled {title:?}"))
}

fn titles(view: &View, column: Option<&str>) -> Vec<String> {
    view.cards
        .iter()
        .filter(|card| card.column.as_deref() == column)
        .map(|card| card.task.title.clone())
        .collect()
}

fn names(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// The unfolded lines of an item that the board does not own, sorted: a
/// server may reorder and refold what it stores, but not rewrite it.
fn foreign_lines(data: &str) -> Vec<String> {
    const OWNED: [&str; 11] = [
        "SUMMARY",
        "CONTACT",
        "DESCRIPTION",
        "DUE",
        "STATUS",
        "COMPLETED",
        "PERCENT-COMPLETE",
        "CATEGORIES",
        "X-APPLE-SORT-ORDER",
        "LAST-MODIFIED",
        "DTSTAMP",
    ];
    let mut lines: Vec<String> = Item::parse(data)
        .unwrap()
        .logical_lines()
        .into_iter()
        .filter(|line| !OWNED.contains(&line.split([';', ':']).next().unwrap()))
        .collect();
    lines.sort();
    lines
}

const RICH: &str = "
CREATED:20261201T081500Z
SUMMARY:ANFRAGE Müller Weide
DESCRIPTION:Zufahrt über den Hof\\, Schlüssel bei Nachbarin
DUE;VALUE=DATE:20261210
DTSTART;VALUE=DATE:20261201
CATEGORIES:Privat
PRIORITY:5
SEQUENCE:3
RELATED-TO;RELTYPE=PARENT:1234-ABCD
URL;VALUE=URI:tel:+49-170-0000000
GEO:54.32;10.12
RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO
X-NEXTCLOUD-FOO;X-PARAM=abc:some value with \\, and \"quotes\"
BEGIN:VALARM
ACTION:DISPLAY
DESCRIPTION:Reminder
TRIGGER;VALUE=DATE-TIME:20261210T080000Z
X-APPLE-STRUCTURED-LOCATION;VALUE=URI;X-APPLE-RADIUS=100;X-TITLE=Hof:geo:54.32,10.12
END:VALARM";

#[tokio::test]
async fn every_line_the_board_does_not_own_survives_its_writes() {
    let server = Server::start();
    let href = server.put("rich", RICH).await;
    let before = server.dav().fetch(&href).await.unwrap();
    let mut board = server.board(&["ANFRAGE", "ANGEBOT"]);

    // Loading mirrors the keyword into the tags; then every kind of edit.
    let view = board.load().await.unwrap();
    let loaded = card(&view, "ANFRAGE Müller Weide");
    assert_eq!(loaded.task.tags, ["ANFRAGE", "Privat"]);
    let view = board
        .move_card(&href, &loaded.etag, Some("ANGEBOT"), None)
        .await
        .unwrap();
    let moved = card(&view, "ANGEBOT Müller Weide");
    let changes = Changes {
        title: Some("ANGEBOT Müller Weide und Linde".into()),
        note: Some("Neue Notiz, mit Komma; und Semikolon\nzweite Zeile".into()),
        due: Some("2026-12-24T07:30Z".into()),
        tags: Some(names(&["ANGEBOT", "Privat", "Eilt"])),
        completed: None,
        sort: Some(7),
        contacts: Some(vec![ContactRef {
            name: "Müller, Alex; Hof".into(),
            href: "https://dav.example.org/books/kim/alex.vcf".into(),
        }]),
    };
    let view = board.edit(&href, &moved.etag, &changes).await.unwrap();
    let edited = card(&view, "ANGEBOT Müller Weide und Linde");
    assert_eq!(edited.task.contacts, changes.contacts.clone().unwrap());
    assert_eq!(edited.task.due.as_deref(), Some("2026-12-24T07:30:00Z"));
    assert_eq!(
        edited.task.note,
        "Neue Notiz, mit Komma; und Semikolon\nzweite Zeile"
    );

    let after = server.dav().fetch(&href).await.unwrap();
    assert_ne!(after.etag, before.etag);
    assert_eq!(foreign_lines(&after.data), foreign_lines(&before.data));
    // The start date was no copy of the due date, so it stayed.
    assert!(after.data.contains("DTSTART;VALUE=DATE:20261201"));

    // Completing and reopening, on the same task without its rule: a
    // repeating one is not completed here.
    let once = RICH.replace("RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO\n", "");
    assert_ne!(once, RICH);
    let href = server.put("once", &once).await;
    let before = server.dav().fetch(&href).await.unwrap();
    let mut view = board.load().await.unwrap();
    for done in [true, false] {
        let seen = card(&view, "ANFRAGE Müller Weide").clone();
        let changes = Changes {
            completed: Some(done),
            ..Changes::default()
        };
        view = board.edit(&href, &seen.etag, &changes).await.unwrap();
        assert_eq!(card(&view, "ANFRAGE Müller Weide").task.completed, done);
        let after = server.dav().fetch(&href).await.unwrap();
        assert_eq!(foreign_lines(&after.data), foreign_lines(&before.data));
    }
}

#[tokio::test]
async fn a_task_changed_elsewhere_is_refused_and_a_reload_shows_it() {
    let server = Server::start();
    let href = server.put("one", "SUMMARY:Seil prüfen").await;
    let mut board = server.board(&[]);
    let view = board.load().await.unwrap();
    let seen = card(&view, "Seil prüfen").clone();

    // Another client edits the task after the board has loaded it.
    let other = server.dav();
    let theirs = other.fetch(&href).await.unwrap();
    let changed = theirs
        .data
        .replace("SUMMARY:Seil prüfen", "SUMMARY:Seil ersetzen");
    other.update(&href, &theirs.etag, &changed).await.unwrap();

    let mine = Changes {
        title: Some("Seil prüfen und dokumentieren".into()),
        ..Changes::default()
    };
    let refused = board.edit(&href, &seen.etag, &mine).await;
    assert!(matches!(refused, Err(BoardError::Conflict)), "{refused:?}");
    let refused = board.delete(&href, &seen.etag).await;
    assert!(matches!(refused, Err(BoardError::Conflict)), "{refused:?}");
    // Nothing of the refused edit reached the server.
    assert!(
        other
            .fetch(&href)
            .await
            .unwrap()
            .data
            .contains("SUMMARY:Seil ersetzen")
    );

    // After a reload the edit goes through on the current version.
    let view = board.load().await.unwrap();
    let current = card(&view, "Seil ersetzen").clone();
    let view = board.edit(&href, &current.etag, &mine).await.unwrap();
    card(&view, "Seil prüfen und dokumentieren");

    // A stale ETag from the page is refused before anything is sent.
    let stale = board.edit(&href, &seen.etag, &mine).await;
    assert!(matches!(stale, Err(BoardError::Conflict)), "{stale:?}");
    // And so is a write straight to the server with the old ETag.
    let direct = other.update(&href, &theirs.etag, &changed).await;
    assert!(matches!(direct, Err(DavError::Conflict)), "{direct:?}");
}

#[tokio::test]
async fn the_stage_rules_place_cards_and_loading_writes_only_what_rule_1_demands() {
    let server = Server::start();
    let keyword = server
        .put("a", "SUMMARY:ANGEBOT Müller\nCATEGORIES:ANFRAGE,Privat")
        .await;
    let tagged = server
        .put("b", "SUMMARY:Thomsen Fichte\nCATEGORIES:Privat,anfrage")
        .await;
    let plain = server
        .put("c", "SUMMARY:Säge warten\nCATEGORIES:Werkstatt,EG")
        .await;
    let unknown = server.put("d", "SUMMARY:RECHNUNG Schmidt").await;
    let done = server
        .put(
            "e",
            "SUMMARY:TERMIN Lorenzen\nSTATUS:COMPLETED\nCOMPLETED:20261201T080000Z",
        )
        .await;
    // An abbreviation in front of a title tagged for a column.
    let abbreviated = server
        .put("f", "SUMMARY:PV Anlage planen\nCATEGORIES:ANGEBOT,Privat")
        .await;
    let etag = |href: &str| {
        let href = href.to_owned();
        let dav = server.dav();
        async move { dav.fetch(&href).await.unwrap().etag }
    };
    let untouched = [
        etag(&tagged).await,
        etag(&plain).await,
        etag(&done).await,
        etag(&unknown).await,
        etag(&abbreviated).await,
    ];

    let mut board = server.board(&["ANFRAGE", "ANGEBOT"]);
    let view = board.load().await.unwrap();

    // Rule 1: the title wins over the tag, and the tags follow.
    let card_a = card(&view, "ANGEBOT Müller");
    assert_eq!(card_a.column.as_deref(), Some("ANGEBOT"));
    assert_eq!(card_a.task.tags, ["ANGEBOT", "Privat"]);
    assert!(
        server
            .dav()
            .fetch(&keyword)
            .await
            .unwrap()
            .data
            .contains("CATEGORIES:ANGEBOT,Privat")
    );
    // A first word in capitals that names no column is no keyword: nothing
    // is written for it, and it is offered as a column all the same.
    let card_d = card(&view, "RECHNUNG Schmidt");
    assert_eq!(card_d.column, None);
    assert_eq!(card_d.keyword, None);
    assert_eq!(card_d.task.tags, Vec::<String>::new());
    // Rule 2 then, even behind such a word: the tag decides, and stays.
    let card_f = card(&view, "PV Anlage planen");
    assert_eq!(card_f.column.as_deref(), Some("ANGEBOT"));
    assert_eq!(card_f.keyword, None);
    assert_eq!(card_f.task.tags, ["ANGEBOT", "Privat"]);
    assert_eq!(
        card(&view, "Thomsen Fichte").column.as_deref(),
        Some("ANFRAGE")
    );
    // Rule 3: the catch-all.
    assert_eq!(card(&view, "Säge warten").column, None);
    // A tag is offered whatever its length; a word in capitals from three
    // letters on, so `PV` is not.
    assert_eq!(view.suggestions, ["Privat", "EG", "RECHNUNG", "Werkstatt"]);
    // Tasks that needed nothing, and the completed one, were not written.
    assert_eq!(
        [
            etag(&tagged).await,
            etag(&plain).await,
            etag(&done).await,
            etag(&unknown).await,
            etag(&abbreviated).await,
        ],
        untouched
    );

    // A second load finds nothing left to write.
    let again = board.load().await.unwrap();
    assert_eq!(again, view);
}

#[tokio::test]
async fn a_move_leaves_the_card_with_the_column_s_keyword_and_tag() {
    let server = Server::start();
    server
        .put("a", "SUMMARY:ANFRAGE Müller\nCATEGORIES:ANFRAGE")
        .await;
    server
        .put("b", "SUMMARY:Thomsen Fichte\nCATEGORIES:Privat")
        .await;
    server.put("c", "SUMMARY:Petersen\nCATEGORIES:Termin").await;
    let mut board = server.board(&["ANFRAGE", "Termin"]);
    let view = board.load().await.unwrap();

    // A keyword that named another column is replaced.
    let with_keyword = card(&view, "ANFRAGE Müller").clone();
    let view = board
        .move_card(&with_keyword.href, &with_keyword.etag, Some("Termin"), None)
        .await
        .unwrap();
    let moved = card(&view, "TERMIN Müller").clone();
    assert_eq!(moved.column.as_deref(), Some("Termin"));
    assert_eq!(moved.task.tags, ["Termin"]);

    // A title without one gets the keyword in front.
    let without = card(&view, "Thomsen Fichte").clone();
    let view = board
        .move_card(&without.href, &without.etag, Some("ANFRAGE"), None)
        .await
        .unwrap();
    let prefixed = card(&view, "ANFRAGE Thomsen Fichte").clone();
    assert_eq!(prefixed.column.as_deref(), Some("ANFRAGE"));
    assert_eq!(prefixed.task.tags, ["ANFRAGE", "Privat"]);

    // A new place within the column is no move into it: the title stays.
    let tagged = card(&view, "Petersen").clone();
    let view = board
        .move_card(
            &tagged.href,
            &tagged.etag,
            Some("Termin"),
            Some(&moved.href),
        )
        .await
        .unwrap();
    assert_eq!(titles(&view, Some("Termin")), ["Petersen", "TERMIN Müller"]);

    // Out of every column: keyword and tag go, the other tags stay.
    let view = board
        .move_card(&prefixed.href, &prefixed.etag, None, None)
        .await
        .unwrap();
    let freed = card(&view, "Thomsen Fichte");
    assert_eq!(freed.column, None);
    assert_eq!(freed.task.tags, ["Privat"]);

    // What a move wrote is what a fresh load reads: nothing bounces back.
    let again = server.board_reusing_settings().load().await.unwrap();
    assert_eq!(again.cards, view.cards);
}

#[tokio::test]
async fn cards_keep_their_manual_order_through_moves_and_a_renumbering() {
    let server = Server::start();
    for (uid, title, sort) in [("a", "A", 10), ("b", "B", 11), ("c", "C", 12)] {
        server
            .put(
                uid,
                &format!("SUMMARY:{title}\nCATEGORIES:TODO\nX-APPLE-SORT-ORDER:{sort}"),
            )
            .await;
    }
    let mut board = server.board(&["TODO", "DONE"]);
    let view = board.load().await.unwrap();
    assert_eq!(titles(&view, Some("TODO")), ["A", "B", "C"]);

    // C between A and B: no whole number is free, the column is renumbered.
    let (b, c) = (card(&view, "B").clone(), card(&view, "C").clone());
    let view = board
        .move_card(&c.href, &c.etag, Some("TODO"), Some(&b.href))
        .await
        .unwrap();
    assert_eq!(titles(&view, Some("TODO")), ["A", "C", "B"]);
    let sorts: Vec<i64> = ["A", "C", "B"]
        .iter()
        .map(|t| card(&view, t).task.sort)
        .collect();
    assert_eq!(sorts, [10, 1034, 2058]);

    // A to the end, then a new card: both land last, in that order.
    let a = card(&view, "A").clone();
    let view = board
        .move_card(&a.href, &a.etag, Some("TODO"), None)
        .await
        .unwrap();
    assert_eq!(titles(&view, Some("TODO")), ["C", "B", "A"]);
    let new = NewCard {
        title: "D".into(),
        column: Some("TODO".into()),
        ..NewCard::default()
    };
    let view = board.create(new).await.unwrap();
    assert_eq!(titles(&view, Some("TODO")), ["C", "B", "A", "TODO D"]);

    // The order is the server's: a fresh board reads the same.
    let fresh = server.board(&["TODO", "DONE"]).load().await.unwrap();
    assert_eq!(titles(&fresh, Some("TODO")), ["C", "B", "A", "TODO D"]);

    // Into an empty column the card keeps its number.
    let d = card(&view, "TODO D").clone();
    let view = board
        .move_card(&d.href, &d.etag, Some("DONE"), None)
        .await
        .unwrap();
    assert_eq!(card(&view, "DONE D").task.sort, d.task.sort);
    assert_eq!(titles(&view, Some("DONE")), ["DONE D"]);
}

#[tokio::test]
async fn a_card_is_created_completed_and_deleted_on_the_server() {
    let server = Server::start();
    let mut board = server.board(&["ANFRAGE"]);
    board.load().await.unwrap();

    let new = NewCard {
        title: "Petersen Kirschbaum".into(),
        note: "ruft zurück".into(),
        due: "2026-12-10".into(),
        tags: names(&["Privat"]),
        column: Some("ANFRAGE".into()),
    };
    let view = board.create(new).await.unwrap();
    // Created in a column, the card carries its keyword like a dragged one.
    let created = card(&view, "ANFRAGE Petersen Kirschbaum").clone();
    assert_eq!(created.column.as_deref(), Some("ANFRAGE"));
    assert_eq!(created.task.tags, ["ANFRAGE", "Privat"]);
    assert_eq!(created.task.due.as_deref(), Some("2026-12-10"));
    assert!(
        created.task.sort > 800_000_000,
        "sorts where other clients put a new task"
    );

    // A title that names a column overrules the column the card was created in.
    board
        .set_columns(&names(&["ANFRAGE", "TERMIN"]))
        .await
        .unwrap();
    let keyworded = NewCard {
        title: "TERMIN Thomsen".into(),
        column: Some("ANFRAGE".into()),
        ..NewCard::default()
    };
    let view = board.create(keyworded).await.unwrap();
    let termin = card(&view, "TERMIN Thomsen");
    assert_eq!(
        (termin.column.as_deref(), termin.task.tags.as_slice()),
        (Some("TERMIN"), &names(&["TERMIN"])[..])
    );
    // A first word in capitals that names none stays, behind the keyword.
    let capitals = NewCard {
        title: "PV Anlage".into(),
        column: Some("ANFRAGE".into()),
        ..NewCard::default()
    };
    let view = board.create(capitals).await.unwrap();
    let pv = card(&view, "ANFRAGE PV Anlage");
    assert_eq!(pv.column.as_deref(), Some("ANFRAGE"));

    let done = Changes {
        completed: Some(true),
        ..Changes::default()
    };
    let view = board
        .edit(&created.href, &created.etag, &done)
        .await
        .unwrap();
    let completed = card(&view, "ANFRAGE Petersen Kirschbaum").clone();
    assert!(completed.task.completed);
    let stored = server.dav().fetch(&created.href).await.unwrap().data;
    assert!(stored.contains("STATUS:COMPLETED") && stored.contains("PERCENT-COMPLETE:100"));

    let view = board
        .delete(&completed.href, &completed.etag)
        .await
        .unwrap();
    assert_eq!(titles(&view, Some("ANFRAGE")), ["ANFRAGE PV Anlage"]);
    let gone = server.dav().fetch(&created.href).await;
    assert!(matches!(gone, Err(DavError::Conflict)), "{gone:?}");
}

#[tokio::test]
async fn a_cancelled_task_stands_with_the_completed_ones_and_a_load_leaves_it() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    // Its title names a column its tags do not: an open task would be
    // mirrored on load.
    let cancelled = server
        .put(
            "a",
            "SUMMARY:ANGEBOT Hansen Linde\nCATEGORIES:ANFRAGE\nSTATUS:CANCELLED\n\
             X-APPLE-SORT-ORDER:1",
        )
        .await;
    server
        .put(
            "b",
            "SUMMARY:ANGEBOT Thomsen\nCATEGORIES:ANGEBOT\nX-APPLE-SORT-ORDER:2",
        )
        .await;
    let before = server.held(&[&cancelled]).await.remove(0);
    drop(server.board(&COLUMNS));
    let mut board = proxy.board(&server);

    let view = board.load().await.unwrap();
    assert_eq!(proxy.puts(), Vec::<String>::new());
    assert_eq!(server.held(&[&cancelled]).await.remove(0), before);
    let shown = card(&view, "ANGEBOT Hansen Linde").clone();
    assert!(shown.task.completed && shown.task.cancelled);
    // Below the open card, though it comes first in the manual order; and
    // never offered as a column's source.
    assert_eq!(
        titles(&view, Some("ANGEBOT")),
        ["ANGEBOT Thomsen", "ANGEBOT Hansen Linde"]
    );
    assert!(!view.suggestions.contains(&"ANFRAGE".to_owned()));

    // Reopened, it is an open task like any other.
    let reopen = Changes {
        completed: Some(false),
        ..Changes::default()
    };
    let view = board.edit(&shown.href, &shown.etag, &reopen).await.unwrap();
    let open = card(&view, "ANGEBOT Hansen Linde");
    assert!(!open.task.completed && !open.task.cancelled);
    assert_eq!(open.task.tags, ["ANGEBOT"]);
    let stored = server.held(&[&cancelled]).await.remove(0);
    assert!(stored.contains("STATUS:NEEDS-ACTION"), "{stored}");
}

#[tokio::test]
async fn columns_are_created_reordered_renamed_and_removed() {
    let server = Server::start();
    server
        .put("a", "SUMMARY:ANGEBOT Müller\nCATEGORIES:ANGEBOT")
        .await;
    server
        .put("b", "SUMMARY:Thomsen Fichte\nCATEGORIES:angebot,Privat")
        .await;
    server.put("c", "SUMMARY:TERMIN Petersen").await;
    let mut board = server.board(&[]);
    let view = board.load().await.unwrap();
    assert_eq!(view.columns, Vec::<String>::new());
    assert_eq!(view.suggestions, ["ANGEBOT", "Privat", "TERMIN"]);

    // Creating a column from a suggestion, in the column's own spelling.
    let view = board
        .set_columns(&names(&["Termin", "ANGEBOT"]))
        .await
        .unwrap();
    assert_eq!(
        titles(&view, Some("ANGEBOT")),
        ["ANGEBOT Müller", "Thomsen Fichte"]
    );
    assert_eq!(card(&view, "TERMIN Petersen").task.tags, ["Termin"]);
    assert_eq!(view.suggestions, ["Privat"]);
    let refused = board.set_columns(&names(&["Termin", "termin"])).await;
    assert!(
        matches!(refused, Err(BoardError::Invalid(_))),
        "{refused:?}"
    );

    // Renaming moves the tag on every task and the keyword where there was one.
    let view = board.rename_column("ANGEBOT", "OFFERTE").await.unwrap();
    assert_eq!(view.columns, ["Termin", "OFFERTE"]);
    assert_eq!(
        titles(&view, Some("OFFERTE")),
        ["OFFERTE Müller", "Thomsen Fichte"]
    );
    assert_eq!(
        card(&view, "Thomsen Fichte").task.tags,
        ["OFFERTE", "Privat"]
    );
    // A column is one word of letters: its keyword must be readable back.
    let refused = board.rename_column("OFFERTE", "In Arbeit").await;
    assert!(
        matches!(refused, Err(BoardError::Invalid(_))),
        "{refused:?}"
    );

    // The settings file is the only state: another board reads the same columns.
    let other = server.board_reusing_settings().load().await.unwrap();
    assert_eq!(other.columns, ["Termin", "OFFERTE"]);

    // Removing a column leaves the tasks alone; the tag is a suggestion again.
    let view = board.set_columns(&names(&["Termin"])).await.unwrap();
    assert_eq!(card(&view, "Thomsen Fichte").column, None);
    assert_eq!(view.suggestions, ["OFFERTE", "Privat"]);
}

#[tokio::test]
async fn a_column_named_like_a_tag_in_use_takes_that_tag_from_no_task() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    let keyword = server
        .put("a", "SUMMARY:ANGEBOT Müller\nCATEGORIES:Privat,ANGEBOT")
        .await;
    let tagged = server
        .put("b", "SUMMARY:Thomsen Fichte\nCATEGORIES:Privat")
        .await;
    drop(server.board(&["ANGEBOT"]));
    let mut board = proxy.board(&server);
    board.load().await.unwrap();
    assert_eq!(proxy.puts(), Vec::<String>::new());
    // Stored by another client since the board loaded: its tags do not name
    // its title's stage yet.
    let late = server
        .put("c", "SUMMARY:ANGEBOT Petersen\nCATEGORIES:Privat")
        .await;

    let view = board
        .set_columns(&names(&["ANGEBOT", "Privat"]))
        .await
        .unwrap();
    // The late task got its stage's tag; the column itself wrote nothing.
    assert_eq!(proxy.puts(), std::slice::from_ref(&late));
    assert_eq!(titles(&view, Some("Privat")), ["Thomsen Fichte"]);
    assert_eq!(
        titles(&view, Some("ANGEBOT")),
        ["ANGEBOT Müller", "ANGEBOT Petersen"]
    );
    assert_eq!(
        card(&view, "ANGEBOT Müller").task.tags,
        ["Privat", "ANGEBOT"]
    );
    assert_eq!(
        card(&view, "ANGEBOT Petersen").task.tags,
        ["ANGEBOT", "Privat"]
    );

    // Nor does a later load, or taking the column away again.
    proxy.board(&server).load().await.unwrap();
    board.set_columns(&names(&["ANGEBOT"])).await.unwrap();
    assert_eq!(proxy.puts(), Vec::<String>::new());
    for data in server.held(&[&keyword, &tagged, &late]).await {
        assert!(data.contains("Privat"), "{data}");
    }
}

#[tokio::test]
async fn a_column_renamed_to_a_tag_in_use_takes_that_tag_from_no_task() {
    let server = Server::start();
    server
        .put("a", "SUMMARY:TERMIN Müller\nCATEGORIES:Privat,TERMIN")
        .await;
    let mut board = server.board(&["ANGEBOT", "TERMIN"]);
    board.load().await.unwrap();
    // Stored by another client since the board loaded.
    server
        .put("b", "SUMMARY:TERMIN Petersen\nCATEGORIES:Privat")
        .await;

    let view = board.rename_column("ANGEBOT", "Privat").await.unwrap();
    assert_eq!(view.columns, ["Privat", "TERMIN"]);
    assert_eq!(
        titles(&view, Some("TERMIN")),
        ["TERMIN Müller", "TERMIN Petersen"]
    );
    assert_eq!(card(&view, "TERMIN Müller").task.tags, ["Privat", "TERMIN"]);
    assert_eq!(
        card(&view, "TERMIN Petersen").task.tags,
        ["TERMIN", "Privat"]
    );
    let again = server.board_reusing_settings().load().await.unwrap();
    assert_eq!(again.cards, view.cards);
}

#[tokio::test]
async fn the_task_lists_of_the_account_are_found_from_the_server_url() {
    let server = Server::start();
    let lists = server.dav().task_lists().await.unwrap();
    assert_eq!(lists.len(), 1, "{lists:?}");
    assert_eq!(
        (lists[0].href.as_str(), lists[0].name.as_str()),
        (server.list.as_str(), "Tasks")
    );
}

impl Server {
    /// A second board over the settings file the first one wrote.
    fn board_reusing_settings(&self) -> Board {
        Board::new(self.dav(), &self.settings)
    }
}

const COLUMNS: [&str; 3] = ["ANFRAGE", "ANGEBOT", "TERMIN"];

#[tokio::test]
async fn a_load_writes_only_what_rule_1_demands_and_a_second_load_writes_nothing() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    let other_column = server
        .put("a", "SUMMARY:ANGEBOT Müller\nCATEGORIES:ANFRAGE,Privat")
        .await;
    let no_column = server.put("b", "SUMMARY:RECHNUNG Schmidt").await;
    let agrees = server
        .put("c", "SUMMARY:TERMIN Lorenzen\nCATEGORIES:TERMIN")
        .await;
    let no_keyword = server
        .put("d", "SUMMARY:Thomsen Fichte\nCATEGORIES:ANFRAGE")
        .await;
    let done = server
        .put(
            "e",
            "SUMMARY:ANGEBOT Petersen\nSTATUS:COMPLETED\nCOMPLETED:20261201T080000Z",
        )
        .await;
    let all = [
        other_column.as_str(),
        &no_column,
        &agrees,
        &no_keyword,
        &done,
    ];
    drop(server.board(&COLUMNS));

    proxy.board(&server).load().await.unwrap();
    // A first word in capitals that names no column asks for no write.
    assert_eq!(proxy.puts(), std::slice::from_ref(&other_column));

    // A second load, in a later second than the first: a re-stamp would
    // show as a new LAST-MODIFIED, and any write at all as a PUT.
    let before = server.held(&all).await;
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let mut board = proxy.board(&server);
    board.load().await.unwrap();
    board.load().await.unwrap();
    assert_eq!(proxy.puts(), Vec::<String>::new());
    assert_eq!(server.held(&all).await, before);
}

#[tokio::test]
async fn mirroring_a_keyword_leaves_the_title_as_it_was() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    // Two spaces, an escaped comma, trailing blanks, and long enough to be
    // folded: a tidy-up of any of them would show.
    let href = server
        .put(
            "spaced",
            "SUMMARY:ANGEBOT  Müller\\, Weide und Linde am Teich hinter der Scheune  zwei Stämmlinge  \n\
             CATEGORIES:Privat",
        )
        .await;
    let before = server.held(&[&href]).await.remove(0);
    drop(server.board(&COLUMNS));

    proxy.board(&server).load().await.unwrap();

    assert_eq!(proxy.puts(), std::slice::from_ref(&href));
    let after = server.held(&[&href]).await.remove(0);
    let lines = |data: &str, changed: bool| -> Vec<String> {
        let mut lines: Vec<String> = Item::parse(data)
            .unwrap()
            .logical_lines()
            .into_iter()
            .filter(|line| {
                let name = line.split([';', ':']).next().unwrap();
                changed == ["CATEGORIES", "LAST-MODIFIED", "DTSTAMP"].contains(&name)
            })
            .collect();
        lines.sort();
        lines
    };
    // Everything but the tags and the two stamps is as it was, the SUMMARY
    // line included, byte for byte.
    assert_eq!(lines(&after, false), lines(&before, false));
    assert!(
        lines(&after, true).contains(&"CATEGORIES:ANGEBOT,Privat".to_owned()),
        "{after}"
    );
}

/// The SUMMARY line of an item, unfolded, exactly as the server holds it.
fn summary_line(data: &str) -> String {
    Item::parse(data)
        .unwrap()
        .logical_lines()
        .into_iter()
        .find(|line| line.starts_with("SUMMARY"))
        .unwrap()
}

#[tokio::test]
async fn under_the_tags_rule_no_title_is_read_or_written_and_loading_writes_nothing() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    // A keyword against the tags, with two spaces and an escaped comma: any
    // rewrite of the title would show.
    let offer = server
        .put(
            "a",
            "SUMMARY:ANGEBOT  Müller\\, Weide  \nCATEGORIES:ANFRAGE,Privat",
        )
        .await;
    let invoice = server.put("b", "SUMMARY:RECHNUNG Schmidt").await;
    let plain = server
        .put("c", "SUMMARY:Thomsen Fichte\nCATEGORIES:Privat")
        .await;
    let named = server
        .put("d", "SUMMARY:ANFRAGE Petersen\nCATEGORIES:ANFRAGE")
        .await;
    let all = [offer.as_str(), &invoice, &plain, &named];
    let before = server.held(&all).await;
    drop(server.board(&COLUMNS));
    let mut board = proxy.board(&server);

    // Switching writes no task, and neither does a load under the rule.
    board.set_stage_rule(Rule::Tags).unwrap();
    let view = board.load().await.unwrap();
    board.load().await.unwrap();
    assert_eq!(proxy.puts(), Vec::<String>::new());
    assert_eq!(server.held(&all).await, before);
    assert_eq!(view.stage_rule, Rule::Tags);

    // The tags alone place a card, and no title has a keyword.
    let title = "ANGEBOT  Müller, Weide  ";
    let card_a = card(&view, title).clone();
    assert_eq!(card_a.column.as_deref(), Some("ANFRAGE"));
    assert_eq!(card_a.keyword, None);
    assert_eq!(card(&view, "RECHNUNG Schmidt").column, None);
    assert_eq!(
        card(&view, "RECHNUNG Schmidt").task.tags,
        Vec::<String>::new()
    );
    assert!(!view.suggestions.contains(&"RECHNUNG".to_owned()));

    // A drag changes the tags, and the SUMMARY line stays byte for byte.
    let view = board
        .move_card(&card_a.href, &card_a.etag, Some("TERMIN"), None)
        .await
        .unwrap();
    assert_eq!(proxy.puts(), std::slice::from_ref(&offer));
    let moved = card(&view, title);
    assert_eq!(moved.column.as_deref(), Some("TERMIN"));
    assert_eq!(moved.task.tags, ["TERMIN", "Privat"]);
    let after = server.held(&[&offer]).await.remove(0);
    assert_eq!(summary_line(&after), summary_line(&before[0]));

    // Out of every column, a title that starts in capitals keeps them.
    let card_d = card(&view, "ANFRAGE Petersen").clone();
    let view = board
        .move_card(&card_d.href, &card_d.etag, None, None)
        .await
        .unwrap();
    let freed = card(&view, "ANFRAGE Petersen");
    assert_eq!(freed.column, None);
    assert_eq!(freed.task.tags, Vec::<String>::new());

    // Created in a column, a card gets the tag and no word.
    let view = board
        .create(NewCard {
            title: "Lorenzen Linde".into(),
            column: Some("ANFRAGE".into()),
            ..NewCard::default()
        })
        .await
        .unwrap();
    let created = card(&view, "Lorenzen Linde");
    assert_eq!(created.column.as_deref(), Some("ANFRAGE"));
    assert_eq!(created.task.tags, ["ANFRAGE"]);

    // A renamed column renames the tag and leaves every title.
    let view = board.rename_column("ANFRAGE", "ANFRAGEN").await.unwrap();
    assert_eq!(card(&view, "Lorenzen Linde").task.tags, ["ANFRAGEN"]);
    assert!(
        view.cards
            .iter()
            .any(|c| c.task.title == "ANFRAGE Petersen")
    );
    proxy.puts();

    // What the moves wrote is what a fresh load reads, and it writes nothing.
    let again = proxy.board(&server).load().await.unwrap();
    assert_eq!(again.cards, view.cards);
    assert_eq!(proxy.puts(), Vec::<String>::new());

    // Back under the title rule nothing is written by the switch; the next
    // load mirrors a keyword into the tags, as it always did.
    board.set_stage_rule(Rule::Title).unwrap();
    assert_eq!(proxy.puts(), Vec::<String>::new());
    let view = board.load().await.unwrap();
    assert_eq!(card(&view, title).column.as_deref(), Some("ANGEBOT"));
    assert_eq!(card(&view, title).task.tags, ["ANGEBOT", "Privat"]);
    let after = server.held(&[&offer]).await.remove(0);
    assert_eq!(summary_line(&after), summary_line(&before[0]));
}

/// Runs one command of the command line, as `davboard <words>` would.
async fn command(session: &Arc<Session>, words: &[&str]) -> serde_json::Value {
    let parsed = cli::Cli::try_parse_from(std::iter::once("davboard").chain(words.iter().copied()))
        .unwrap_or_else(|e| panic!("{words:?}: {e}"));
    cli::run(parsed.command.unwrap(), session)
        .await
        .unwrap_or_else(|failure| panic!("{words:?}: {}", failure.message()))
}

#[tokio::test]
async fn a_command_that_only_reads_writes_nothing_and_the_page_s_load_mirrors() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    // Both titles name a column their tags do not: a load mirrors them.
    let offer = server
        .put("a", "SUMMARY:ANGEBOT Müller\nCATEGORIES:ANFRAGE,Privat")
        .await;
    let visit = server.put("b", "SUMMARY:TERMIN Lorenzen").await;
    let all = [offer.as_str(), &visit];
    let before = server.held(&all).await;
    drop(server.board(&COLUMNS));
    let session = proxy.session(&server);

    for words in [
        &["cards", "--all"][..],
        &["columns"],
        &["stage-rule"],
        &["calendars"],
        &["lists"],
        &["status"],
    ] {
        command(&session, words).await;
    }
    assert_eq!(proxy.puts(), Vec::<String>::new());
    assert_eq!(server.held(&all).await, before);

    // The view is the one a load answers with: the title places the card.
    let answer = command(&session, &["cards", "--all"]).await;
    let placed = |cards: Vec<(String, Option<String>)>| {
        let mut cards = cards;
        cards.sort();
        cards
    };
    let read = placed(
        answer["cards"]
            .as_array()
            .unwrap()
            .iter()
            .map(|card| {
                let column = card["column"].as_str().map(str::to_owned);
                (card["title"].as_str().unwrap().to_owned(), column)
            })
            .collect(),
    );
    assert_eq!(
        read,
        [
            ("ANGEBOT Müller".to_owned(), Some("ANGEBOT".to_owned())),
            ("TERMIN Lorenzen".to_owned(), Some("TERMIN".to_owned())),
        ]
    );

    // The page's load of the same list writes what rule 1 demands.
    let view = session.board().unwrap().load().await.unwrap();
    let mut written = all.map(str::to_owned).to_vec();
    written.sort();
    assert_eq!(proxy.puts(), written);
    let loaded = placed(
        view.cards
            .iter()
            .map(|card| (card.task.title.clone(), card.column.clone()))
            .collect(),
    );
    assert_eq!(loaded, read);
    assert_eq!(
        card(&view, "ANGEBOT Müller").task.tags,
        ["ANGEBOT", "Privat"]
    );
}

#[tokio::test]
async fn a_task_changed_elsewhere_while_mirroring_is_left_for_the_next_load() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    let raced = server
        .put("raced", "SUMMARY:ANGEBOT Thomsen\nCATEGORIES:ANFRAGE")
        .await;
    let calm = server
        .put("calm", "SUMMARY:TERMIN Lorenzen\nCATEGORIES:ANFRAGE")
        .await;
    drop(server.board(&COLUMNS));
    // Between the board's listing and its write, someone adds a note.
    proxy.meddle(
        &raced,
        calendar(
            "raced",
            "SUMMARY:ANGEBOT Thomsen\nCATEGORIES:ANFRAGE\nDESCRIPTION:Rückruf am Montag",
        ),
    );
    let mut board = proxy.board(&server);

    let view = board
        .load()
        .await
        .expect("a conflict does not stop the load");

    assert_eq!(card(&view, "TERMIN Lorenzen").task.tags, ["TERMIN"]);
    assert!(server.held(&[&calm]).await[0].contains("CATEGORIES:TERMIN"));
    let held = server.held(&[&raced]).await.remove(0);
    assert!(held.contains("Rückruf am Montag"), "{held}");
    assert!(held.contains("CATEGORIES:ANFRAGE"), "{held}");

    // The next load mirrors it, over the other client's version.
    let view = board.load().await.unwrap();
    let thomsen = card(&view, "ANGEBOT Thomsen");
    assert_eq!(thomsen.task.tags, ["ANGEBOT"]);
    assert_eq!(thomsen.task.note, "Rückruf am Montag");
    assert!(
        server.held(&[&raced]).await[0].contains("CATEGORIES:ANGEBOT"),
        "the skipped task was not mirrored on the next load"
    );
}

#[tokio::test]
async fn the_overview_of_the_lists_costs_the_same_however_many_calendars_there_are() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    let session = proxy.session(&server);
    let (_, lists) = setup::lists(&session).await.unwrap();
    assert_eq!(lists.len(), 1, "{lists:?}");
    // The account, its calendar home, and the calendars of that home with
    // all the board shows of them — what it may do on each included.
    let asked = proxy.requests();
    assert_eq!(asked, ["PROPFIND /", "PROPFIND /demo/", "PROPFIND /demo/"]);
    let asked = asked.len();

    server
        .calendar("Termine", &[CalendarComponent::VEvent])
        .await;
    let shopping = server
        .calendar("Einkauf", &[CalendarComponent::VTodo])
        .await;
    let both = [CalendarComponent::VEvent, CalendarComponent::VTodo];
    let house = server.calendar("Haus", &both).await;

    // Only what can hold tasks is a list, by name where the server gives no order.
    let (_, lists) = setup::lists(&session).await.unwrap();
    let found: Vec<(&str, &str)> = lists
        .iter()
        .map(|list| (list.href.as_str(), list.name.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (shopping.as_str(), "Einkauf"),
            (house.as_str(), "Haus"),
            (server.list.as_str(), "Tasks")
        ]
    );
    assert_eq!(proxy.requests().len(), asked);
}

#[tokio::test]
async fn choosing_a_list_asks_the_server_about_that_list_alone() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    let events = server
        .calendar("Termine", &[CalendarComponent::VEvent])
        .await;
    let shopping = server
        .calendar("Einkauf", &[CalendarComponent::VTodo])
        .await;
    let session = proxy.session(&server);

    let account = setup::choose(&session, &shopping).await.unwrap();
    assert_eq!(
        (account.list.as_str(), account.list_name.as_str()),
        (shopping.as_str(), "Einkauf")
    );
    assert_eq!(proxy.requests(), [format!("PROPFIND {shopping}")]);
    // Without its closing slash it is the same list.
    let account = setup::choose(&session, shopping.trim_end_matches('/'))
        .await
        .unwrap();
    assert_eq!(account.list, shopping);

    // A calendar for events and a path that leads nowhere are no task lists.
    for href in [events.as_str(), "/demo/nichts/"] {
        let refused = setup::choose(&session, href).await;
        assert!(
            matches!(&refused, Err(OpenError::Other(message)) if message.contains("none of the account's task lists")),
            "{href}: {refused:?}"
        );
    }
    assert_eq!(session.account().unwrap().unwrap().list, shopping);
}

/// The list at `href` as the overview of the lists finds it now.
async fn listed(session: &Arc<Session>, href: &str) -> davboard::dav::List {
    let (_, lists) = setup::lists(session).await.unwrap();
    lists
        .into_iter()
        .find(|list| list.href == href)
        .unwrap_or_else(|| panic!("no list at {href}"))
}

#[tokio::test]
async fn a_list_s_colour_is_written_in_one_request_and_read_back_through_the_overview() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    let task = server.put("a", "SUMMARY:Säge warten").await;
    let before = server.held(&[&task]).await;
    drop(server.board(&[]));
    let session = proxy.session(&server);
    let tasks = listed(&session, &server.list).await;
    assert_eq!(tasks.color.as_deref(), Some("#0082c9"));
    let board = session.board().unwrap();
    proxy.requests();

    board.set_colour(&tasks, " #2E7D32 ").await.unwrap();

    assert_eq!(proxy.requests(), [format!("PROPPATCH {}", server.list)]);
    // Read back, as every client reads it: the overview asks for it anyway.
    assert_eq!(
        listed(&session, &server.list).await.color.as_deref(),
        Some("#2e7d32")
    );
    assert_eq!(proxy.requests().len(), 3);
    // It is the list's property: no task is touched.
    assert_eq!(proxy.puts(), Vec::<String>::new());
    assert_eq!(server.held(&[&task]).await, before);

    // What is no colour is refused before the server is asked.
    for bad in ["2e7d32", "#2e7d3", "#2e7d32ff", "green", "#gggggg", ""] {
        let refused = board.set_colour(&tasks, bad).await;
        assert!(
            matches!(&refused, Err(BoardError::Invalid(message)) if message.contains("#rrggbb")),
            "{bad:?}: {refused:?}"
        );
    }
    assert_eq!(proxy.requests(), Vec::<String>::new());
}

#[tokio::test]
async fn one_run_talks_to_the_server_over_one_connection() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    let shopping = server
        .calendar("Einkauf", &[CalendarComponent::VTodo])
        .await;
    server.put("a", "SUMMARY:Säge warten").await;
    let session = proxy.session(&server);

    // What a start and two switches of the list do.
    setup::lists(&session).await.unwrap();
    session.board().unwrap().load().await.unwrap();
    setup::choose(&session, &shopping).await.unwrap();
    session.board().unwrap().load().await.unwrap();
    setup::choose(&session, &server.list).await.unwrap();
    let view = session.board().unwrap().load().await.unwrap();
    assert_eq!(titles(&view, None), ["Säge warten"]);
    assert_eq!(proxy.connections(), 1);
}

// ── Contacts: read from the address books, linked on the task ──────────────

const KIM: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:kim\r\nFN:Kim Petersen\r\n\
                   N:Petersen;Kim;;;\r\nORG:Hof Petersen\r\nTEL;TYPE=CELL:+49 151 2345678\r\n\
                   EMAIL;TYPE=WORK:kim@example.org\r\n\
                   ADR;TYPE=HOME:;;Am Anger 4a;Lindenau;;12345;\r\n\
                   NOTE:Hund auf dem Hof\r\nX-FOREIGN:kept\r\nEND:VCARD\r\n";
const JO: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:jo\r\nFN:Jo Thomsen\r\n\
                  N:Thomsen;Jo;;;\r\nEMAIL:jo@example.org\r\nEND:VCARD\r\n";

/// What the server holds at `href`, whatever kind of object it is: a plain
/// GET, as `demo:demo`. `None` where nothing is.
async fn get(server: &Server, href: &str) -> Option<String> {
    let request = http::Request::get(format!("{}{href}", server.url.trim_end_matches('/')))
        .header(http::header::AUTHORIZATION, "Basic ZGVtbzpkZW1v")
        .body(String::new())
        .unwrap();
    let reply = net::send(&net::client().unwrap(), request).await.unwrap();
    reply
        .status
        .is_success()
        .then(|| String::from_utf8(reply.body).unwrap())
}

async fn raw(server: &Server, href: &str) -> String {
    get(server, href)
        .await
        .unwrap_or_else(|| panic!("nothing at {href}"))
}

#[tokio::test]
async fn contacts_are_found_in_the_address_books_and_linked_on_the_task() {
    let server = Server::start();
    let book = server.book("Kontakte").await;
    let kim = format!("{book}kim.vcf");
    server.store(&kim, KIM, "text/vcard").await;
    server
        .store(&format!("{book}jo.vcf"), JO, "text/vcard")
        .await;
    let kept = raw(&server, &kim).await;
    let mut board = server.board(&["ANFRAGE"]);
    board.load().await.unwrap();

    // Found by a part of the name, the organisation, the address or the
    // number, whatever the case; one letter finds nobody.
    let found = |people: Vec<davboard::vcard::Person>| -> Vec<String> {
        people.into_iter().map(|person| person.name).collect()
    };
    for text in ["peter", "HOF", "kim@", "2345"] {
        let people = board.search_contacts(text).await.unwrap();
        assert_eq!(found(people), ["Kim Petersen"], "searching {text:?}");
    }
    let both = board.search_contacts("example.org").await.unwrap();
    assert_eq!(found(both.clone()), ["Jo Thomsen", "Kim Petersen"]);
    assert_eq!(found(board.search_contacts("k").await.unwrap()), [""; 0]);
    assert_eq!(
        found(board.search_contacts("nobody").await.unwrap()),
        [""; 0]
    );

    // What is found says how to reach them, and where the card lies.
    let person = both.into_iter().find(|p| p.name == "Kim Petersen").unwrap();
    let address = format!("{}{kim}", server.url.trim_end_matches('/'));
    assert_eq!(person.href, address);
    assert_eq!(person.org, "Hof Petersen");
    assert_eq!(person.phones[0].value, "+49 151 2345678");
    assert_eq!(person.addresses, ["Am Anger 4a, 12345 Lindenau"]);

    // Linking writes one line on the task, in the standard's own shape. A
    // path on this server is stored as the whole address.
    let view = board
        .create(NewCard {
            title: "ANFRAGE Petersen Weide".into(),
            ..NewCard::default()
        })
        .await
        .unwrap();
    let made = card(&view, "ANFRAGE Petersen Weide").clone();
    let link = Changes {
        contacts: Some(vec![ContactRef {
            name: "Kim Petersen".into(),
            href: kim.clone(),
        }]),
        ..Changes::default()
    };
    let view = board.edit(&made.href, &made.etag, &link).await.unwrap();
    let linked = card(&view, "ANFRAGE Petersen Weide").clone();
    assert_eq!(linked.task.contacts[0].href, address);
    assert_eq!(view.people[&address], person);
    assert!(view.problems.is_empty(), "{:?}", view.problems);
    let line = format!("CONTACT;ALTREP=\"{address}\":Kim Petersen");
    let stored = Item::parse(&raw(&server, &made.href).await).unwrap();
    assert!(
        stored.logical_lines().contains(&line),
        "{:?}",
        stored.logical_lines()
    );

    // Another board reads the link and the contact behind it.
    let again = server.board_reusing_settings().load().await.unwrap();
    assert_eq!(again.people[&address].name, "Kim Petersen");

    // The address book was read and nothing else: the card is as it was.
    assert_eq!(raw(&server, &kim).await, kept);

    // A contact deleted elsewhere leaves the name the link carries, and no
    // complaint: the board still shows whom the task is for.
    server
        .other_client()
        .request(Delete::new(&kim).force())
        .await
        .unwrap();
    let gone = server.board_reusing_settings().load().await.unwrap();
    assert!(gone.people.is_empty());
    assert!(gone.problems.is_empty(), "{:?}", gone.problems);
    assert_eq!(
        card(&gone, "ANFRAGE Petersen Weide").task.contacts[0].name,
        "Kim Petersen"
    );

    // Unlinking takes the line away again.
    let unlink = Changes {
        contacts: Some(Vec::new()),
        ..Changes::default()
    };
    board
        .edit(&linked.href, &linked.etag, &unlink)
        .await
        .unwrap();
    assert!(!raw(&server, &made.href).await.contains("CONTACT"));
}

#[tokio::test]
async fn an_account_without_an_address_book_says_so_and_the_board_still_loads() {
    let server = Server::start();
    let mut board = server.board(&["ANFRAGE"]);
    let view = board.load().await.unwrap();
    assert!(view.problems.is_empty(), "{:?}", view.problems);
    match board.search_contacts("kim").await {
        Err(BoardError::Invalid(message)) => assert!(message.contains("address book")),
        other => panic!("{other:?}"),
    }
}

// ── Appointments: made in a calendar, linked from the event ────────────────

#[tokio::test]
async fn an_appointment_is_made_in_the_chosen_calendar_read_back_and_deleted() {
    let server = Server::start();
    let calendar = server
        .calendar("Termine", &[CalendarComponent::VEvent])
        .await;
    let mut board = server.board(&["TERMIN"]);
    let view = board
        .create(NewCard {
            title: "TERMIN Thomsen Fichte".into(),
            ..NewCard::default()
        })
        .await
        .unwrap();
    let task = card(&view, "TERMIN Thomsen Fichte").clone();
    let before = raw(&server, &task.href).await;
    let new = NewEvent {
        start: "2026-12-10T08:00Z".into(),
        end: "2026-12-10T11:00Z".into(),
        location: "Am Anger 4a, 12345 Lindenau".into(),
    };

    // No calendar is chosen yet, and a task list is none.
    assert!(matches!(
        board.schedule(&task.href, &new).await,
        Err(BoardError::Invalid(_))
    ));
    assert!(matches!(
        board.set_calendar(Some(&server.list)).await,
        Err(BoardError::Invalid(_))
    ));
    let offered = board.calendars().await.unwrap();
    assert_eq!(offered.len(), 1, "{offered:?}");
    assert_eq!(offered[0].href, calendar);
    let view = board.set_calendar(Some(&calendar)).await.unwrap();
    assert_eq!(view.calendar.as_deref(), Some(calendar.as_str()));

    // The appointment names the task; the task itself is not written.
    let view = board.schedule(&task.href, &new).await.unwrap();
    let made = view.events[&task.task.uid][0].clone();
    assert_eq!(made.title, "TERMIN Thomsen Fichte");
    assert_eq!(made.start, "2026-12-10T08:00:00Z");
    assert_eq!(made.end.as_deref(), Some("2026-12-10T11:00:00Z"));
    assert_eq!(made.location, "Am Anger 4a, 12345 Lindenau");
    assert!(made.href.starts_with(&calendar), "{}", made.href);
    assert_eq!(raw(&server, &task.href).await, before);
    let stored = Item::parse_event(&raw(&server, &made.href).await).unwrap();
    assert!(
        stored
            .logical_lines()
            .contains(&format!("RELATED-TO:{}", task.task.uid))
    );

    // An event of the calendar that names no task is none of the board's.
    let own = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//other client//EN\r\n\
               BEGIN:VEVENT\r\nUID:zahnarzt\r\nDTSTAMP:20261201T080000Z\r\n\
               DTSTART:20261210T090000Z\r\nSUMMARY:Zahnarzt\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let dentist = format!("{calendar}zahnarzt.ics");
    server.store(&dentist, own, "text/calendar").await;

    // The phone moves the appointment: the board shows what it says now,
    // and the calendar this list uses is remembered.
    let moved = raw(&server, &made.href)
        .await
        .replace("DTSTART:20261210T080000Z", "DTSTART:20261211T080000Z")
        .replace("DTEND:20261210T110000Z", "DTEND:20261211T093000Z");
    let put = PutResource::new(&made.href).update(moved, "text/calendar", made.etag.clone());
    server.other_client().request(put).await.unwrap();
    let mut second = server.board_reusing_settings();
    let view = second.load().await.unwrap();
    assert_eq!(view.calendar.as_deref(), Some(calendar.as_str()));
    let events = &view.events[&task.task.uid];
    assert_eq!(view.events.len(), 1, "{:?}", view.events);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].start, "2026-12-11T08:00:00Z");
    assert_eq!(events[0].end.as_deref(), Some("2026-12-11T09:30:00Z"));

    // The first board still holds the event as it made it, so its delete
    // is refused; the one that read the move deletes it.
    assert!(matches!(
        board.unschedule(&made.href, &made.etag).await,
        Err(BoardError::Conflict)
    ));
    let current = events[0].clone();
    let view = second
        .unschedule(&current.href, &current.etag)
        .await
        .unwrap();
    assert!(view.events.is_empty());
    assert_eq!(get(&server, &made.href).await, None);
    assert!(raw(&server, &dentist).await.contains("SUMMARY:Zahnarzt"));

    // Without the calendar the board shows no appointments and says nothing.
    let view = second.set_calendar(None).await.unwrap();
    assert_eq!(view.calendar, None);
    assert_eq!(view.problems, Vec::<String>::new());
}

#[tokio::test]
async fn a_calendar_that_went_away_leaves_the_board_with_its_cards_and_a_sentence() {
    let server = Server::start();
    let calendar = server
        .calendar("Termine", &[CalendarComponent::VEvent])
        .await;
    let mut board = server.board(&["TERMIN"]);
    board
        .create(NewCard {
            title: "TERMIN Thomsen Fichte".into(),
            ..NewCard::default()
        })
        .await
        .unwrap();
    board.set_calendar(Some(&calendar)).await.unwrap();
    server
        .other_client()
        .request(Delete::new(&calendar).force())
        .await
        .unwrap();

    let view = server.board_reusing_settings().load().await.unwrap();
    assert_eq!(titles(&view, Some("TERMIN")), ["TERMIN Thomsen Fichte"]);
    assert_eq!(view.problems.len(), 1, "{:?}", view.problems);
    assert!(view.problems[0].contains("appointments"));
}

#[tokio::test]
async fn only_a_calendar_the_account_may_write_is_offered_or_written_to() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    let own = server
        .calendar("Termine", &[CalendarComponent::VEvent])
        .await;
    // Generated and shared for reading, like a Nextcloud's contact birthdays.
    let made = CreateCalendar::new(SHARED)
        .with_display_name("Geburtstage")
        .with_components(&[CalendarComponent::VEvent]);
    server.client_of(OWNER).request(made).await.unwrap();
    let task = server
        .put("a", "SUMMARY:TERMIN Thomsen Fichte\nCATEGORIES:TERMIN")
        .await;
    drop(server.board(&["TERMIN"]));
    let mut board = proxy.board(&server);
    board.load().await.unwrap();
    proxy.requests();

    // Offered: the one it may write, from the listing that was made anyway.
    let offered = board.calendars().await.unwrap();
    let offered: Vec<&str> = offered.iter().map(|c| c.href.as_str()).collect();
    assert_eq!(offered, [own.as_str()]);
    assert_eq!(proxy.requests().len(), 3);
    let refused = board.set_calendar(Some(SHARED)).await;
    assert!(matches!(refused, Err(BoardError::ReadOnly)), "{refused:?}");

    // Chosen before the board knew to ask: refused when an appointment is
    // made, before anything is written.
    let file = server.settings.join(settings::FILE);
    let mut chosen = settings::load(&file).unwrap();
    chosen.set_calendar(&server.list, Some(SHARED.to_owned()));
    settings::save(&file, &chosen).unwrap();
    let mut board = proxy.board(&server);
    let view = board.load().await.unwrap();
    assert_eq!(view.calendar.as_deref(), Some(SHARED));
    let new = NewEvent {
        start: "2026-12-10T08:00Z".into(),
        end: String::new(),
        location: String::new(),
    };
    let refused = board.schedule(&task, &new).await;
    assert!(matches!(refused, Err(BoardError::ReadOnly)), "{refused:?}");
    assert_eq!(proxy.puts(), Vec::<String>::new());

    // In the calendar it may write, the appointment is made as ever.
    board.set_calendar(Some(&own)).await.unwrap();
    let view = board.schedule(&task, &new).await.unwrap();
    assert_eq!(view.events.len(), 1);
}

// ── Repeating tasks: shown, and never ended or rewritten by the board ───────

/// A weekly task whose date of 14 December another client moved: one
/// calendar object with two VTODOs, the changed date first, then the series.
/// The series' title names a stage its tags do not name yet, so a load under
/// the title rule would want to write.
const CHANGED_DATE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//other client//EN\r\n\
    BEGIN:VTODO\r\nUID:hecke\r\nDTSTAMP:20261201T080000Z\r\n\
    RECURRENCE-ID:20261214T080000Z\r\nSUMMARY:Hecke schneiden (verschoben)\r\n\
    DUE:20261215T080000Z\r\nX-FOREIGN;X-PARAM=abc:of the changed date\r\nEND:VTODO\r\n\
    BEGIN:VTODO\r\nUID:hecke\r\nDTSTAMP:20261201T080000Z\r\nCREATED:20261201T080000Z\r\n\
    SUMMARY:TERMIN Hecke schneiden\r\nDUE:20261207T080000Z\r\nCATEGORIES:Garten\r\n\
    X-APPLE-SORT-ORDER:11\r\nRRULE:FREQ=WEEKLY\r\nX-FOREIGN:of the series\r\nEND:VTODO\r\n\
    END:VCALENDAR\r\n";

#[tokio::test]
async fn completing_a_repeating_task_is_refused_and_its_series_goes_on() {
    let server = Server::start();
    let href = server
        .put(
            "giessen",
            "SUMMARY:TERMIN Beete gießen\nCATEGORIES:TERMIN\nDUE:20261207T080000Z\n\
             RRULE:FREQ=WEEKLY;BYDAY=MO\nX-FOREIGN:kept",
        )
        .await;
    let plain = server.put("einmal", "SUMMARY:Säge warten").await;
    let before = server.held(&[&href]).await.remove(0);
    let mut board = server.board(&["TERMIN", "ERLEDIGT"]);
    let view = board.load().await.unwrap();
    let seen = card(&view, "TERMIN Beete gießen").clone();
    assert!(seen.task.repeats);
    assert!(!card(&view, "Säge warten").task.repeats);

    // Completed here, the whole series would end.
    let done = Changes {
        completed: Some(true),
        ..Changes::default()
    };
    let refused = board.edit(&href, &seen.etag, &done).await;
    assert!(matches!(refused, Err(BoardError::Repeating)), "{refused:?}");
    assert_eq!(server.held(&[&href]).await.remove(0), before);
    // A task that does not repeat is completed as ever.
    let once = card(&view, "Säge warten").clone();
    let view = board.edit(&plain, &once.etag, &done).await.unwrap();
    assert!(card(&view, "Säge warten").task.completed);

    // One VTODO is edited and moved like any other, and its rule stays.
    let changes = Changes {
        title: Some("TERMIN Beete und Kübel gießen".into()),
        due: Some("2026-12-14".into()),
        ..Changes::default()
    };
    let view = board.edit(&href, &seen.etag, &changes).await.unwrap();
    let edited = card(&view, "TERMIN Beete und Kübel gießen").clone();
    let view = board
        .move_card(&href, &edited.etag, Some("ERLEDIGT"), None)
        .await
        .unwrap();
    let moved = card(&view, "ERLEDIGT Beete und Kübel gießen").clone();
    assert!(moved.task.repeats && !moved.task.completed);
    let after = server.held(&[&href]).await.remove(0);
    assert_eq!(foreign_lines(&after), foreign_lines(&before));
    assert!(after.contains("RRULE:FREQ=WEEKLY;BYDAY=MO"), "{after}");

    // Completed by another client, it can be reopened here: no rule for that.
    let theirs = server.dav().fetch(&href).await.unwrap();
    let completed = theirs
        .data
        .replace("END:VTODO", "STATUS:COMPLETED\r\nEND:VTODO");
    server
        .dav()
        .update(&href, &theirs.etag, &completed)
        .await
        .unwrap();
    let view = board.load().await.unwrap();
    let closed = card(&view, "ERLEDIGT Beete und Kübel gießen").clone();
    assert!(closed.task.completed);
    // Completing what is completed changes nothing and is no refusal.
    board.edit(&href, &closed.etag, &done).await.unwrap();
    let reopen = Changes {
        completed: Some(false),
        ..Changes::default()
    };
    let view = board.edit(&href, &closed.etag, &reopen).await.unwrap();
    assert!(
        !card(&view, "ERLEDIGT Beete und Kübel gießen")
            .task
            .completed
    );
}

#[tokio::test]
async fn a_repeating_task_with_changed_single_dates_is_shown_and_never_written() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    let href = format!("{}hecke.ics", server.list);
    server.store(&href, CHANGED_DATE, "text/calendar").await;
    let before = server.held(&[&href]).await.remove(0);
    // Both VTODOs are there, with every line of each.
    for line in [
        "RECURRENCE-ID:20261214T080000Z",
        "X-FOREIGN;X-PARAM=abc:of the changed date",
        "X-FOREIGN:of the series",
    ] {
        assert!(before.contains(line), "{before}");
    }
    let first = server
        .put(
            "a",
            "SUMMARY:TERMIN A\nCATEGORIES:TERMIN\nX-APPLE-SORT-ORDER:10",
        )
        .await;
    let last = server
        .put(
            "c",
            "SUMMARY:TERMIN C\nCATEGORIES:TERMIN\nX-APPLE-SORT-ORDER:12",
        )
        .await;
    drop(server.board(&["TERMIN", "Garten"]));
    let mut board = proxy.board(&server);

    // What is shown is the series, and the load mirrors nothing into it.
    let view = board.load().await.unwrap();
    let seen = card(&view, "TERMIN Hecke schneiden").clone();
    assert_eq!(seen.column.as_deref(), Some("TERMIN"));
    assert_eq!(seen.task.tags, ["Garten"]);
    assert_eq!(seen.task.due.as_deref(), Some("2026-12-07T08:00:00Z"));
    assert!(seen.task.repeats);
    assert_eq!(view.cards.len(), 3, "one card per calendar object");

    // No edit, no move — within the column or out of it — and no completion.
    let refused = |result: Result<View, BoardError>| {
        assert!(
            matches!(result, Err(BoardError::ChangedDates)),
            "{result:?}"
        );
    };
    let retitled = Changes {
        title: Some("TERMIN Hecke und Buchs".into()),
        ..Changes::default()
    };
    refused(board.edit(&href, &seen.etag, &retitled).await);
    let done = Changes {
        completed: Some(true),
        ..Changes::default()
    };
    refused(board.edit(&href, &seen.etag, &done).await);
    refused(
        board
            .move_card(&href, &seen.etag, Some("Garten"), None)
            .await,
    );
    refused(
        board
            .move_card(&href, &seen.etag, Some("TERMIN"), Some(&first))
            .await,
    );
    assert_eq!(proxy.puts(), Vec::<String>::new());

    // A neighbour placed where no number is free renumbers the column, and
    // passes this card by; so does a rename of its column.
    let c = card(&view, "TERMIN C").clone();
    board
        .move_card(&last, &c.etag, Some("TERMIN"), Some(&href))
        .await
        .unwrap();
    board.rename_column("TERMIN", "TERMINE").await.unwrap();
    board.set_columns(&names(&["TERMINE"])).await.unwrap();
    board.load().await.unwrap();
    assert!(!proxy.puts().contains(&href));
    assert_eq!(server.held(&[&href]).await.remove(0), before);

    // Deleting stays possible, and takes the whole object: every date.
    let view = board.load().await.unwrap();
    let seen = card(&view, "TERMIN Hecke schneiden").clone();
    let view = board.delete(&href, &seen.etag).await.unwrap();
    assert_eq!(view.cards.len(), 2);
    assert_eq!(get(&server, &href).await, None);
}

// ── A list the account may read and not write ──────────────────────────────

/// The list the test server lets `demo` read and not write, and the user who
/// may write it (`testserver.py`).
const SHARED: &str = "/demo/shared/";
const OWNER: &str = "owner";

impl Server {
    /// Makes the read-only list with these tasks in it, as its owner does;
    /// their addresses.
    async fn shared(&self, tasks: &[(&str, &str)]) -> Vec<String> {
        let owner = self.client_of(OWNER);
        let made = CreateCalendar::new(SHARED)
            .with_display_name("Shared")
            .with_components(&[CalendarComponent::VTodo]);
        owner.request(made).await.unwrap();
        let mut hrefs = Vec::new();
        for (uid, body) in tasks {
            let href = format!("{SHARED}{uid}.ics");
            let put = PutResource::new(&href).create(calendar(uid, body), "text/calendar");
            owner.request(put).await.unwrap();
            hrefs.push(href);
        }
        hrefs
    }
}

impl Proxy {
    /// A board on the read-only list that was not told it is one: what a
    /// server that reports no privileges leaves the board with.
    fn board_on_shared(&self, server: &Server) -> Board {
        let url = self.url.parse().unwrap();
        let dav = Dav::new(net::client().unwrap(), &url, "demo", "demo", SHARED);
        Board::new(dav, &server.settings)
    }
}

/// What the server holds at `href` on the read-only list, byte for byte.
async fn held_shared(server: &Server, href: &str) -> String {
    let url = server.url.parse().unwrap();
    let reader = Dav::new(net::client().unwrap(), &url, "demo", "demo", SHARED);
    reader.fetch(href).await.unwrap().data
}

#[tokio::test]
async fn a_list_the_account_may_only_read_is_shown_and_never_written() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    // The first title names a column its tags do not: on a list the account
    // may write, a load would mirror it.
    let hrefs = server
        .shared(&[
            ("a", "SUMMARY:ANGEBOT Müller\nCATEGORIES:ANFRAGE"),
            ("b", "SUMMARY:Säge warten"),
        ])
        .await;
    let before = held_shared(&server, &hrefs[0]).await;
    drop(server.board(&COLUMNS));
    let session = proxy.session(&server);

    // The overview says which list is which, in the requests it always made.
    let (_, lists) = setup::lists(&session).await.unwrap();
    let rights: Vec<(&str, bool)> = lists
        .iter()
        .map(|list| (list.href.as_str(), list.read_only))
        .collect();
    assert_eq!(rights, [(SHARED, true), (server.list.as_str(), false)]);
    assert_eq!(proxy.requests().len(), 3);

    // Choosing the list keeps the answer with the account, in its one request.
    let account = setup::choose(&session, SHARED).await.unwrap();
    assert!(account.read_only);
    assert_eq!(proxy.requests(), [format!("PROPFIND {SHARED}")]);

    // The cards are shown as the server holds them, and nothing is written.
    let mut board = session.board().unwrap();
    let view = board.load().await.unwrap();
    assert!(view.read_only);
    assert_eq!(view.problems, Vec::<String>::new());
    assert_eq!(view.cards.len(), 2);
    let offer = card(&view, "ANGEBOT Müller").clone();
    assert_eq!(offer.column.as_deref(), Some("ANGEBOT"));
    assert_eq!(offer.task.tags, ["ANFRAGE"]);
    assert_eq!(proxy.puts(), Vec::<String>::new());
    proxy.requests();

    // Every change to a task is refused here, before the server is asked.
    let read_only = |refused: Result<View, BoardError>, what: &str| {
        assert!(
            matches!(refused, Err(BoardError::ReadOnly)),
            "{what}: {refused:?}"
        );
    };
    let new = NewCard {
        title: "Kette schärfen".into(),
        ..NewCard::default()
    };
    read_only(board.create(new).await, "create");
    let note = Changes {
        note: Some("Rückruf".into()),
        ..Changes::default()
    };
    read_only(board.edit(&offer.href, &offer.etag, &note).await, "edit");
    let done = Changes {
        completed: Some(true),
        ..Changes::default()
    };
    read_only(
        board.edit(&offer.href, &offer.etag, &done).await,
        "complete",
    );
    read_only(
        board
            .move_card(&offer.href, &offer.etag, Some("TERMIN"), None)
            .await,
        "move",
    );
    read_only(board.delete(&offer.href, &offer.etag).await, "delete");
    read_only(board.rename_column("ANGEBOT", "OFFERTE").await, "rename");
    assert_eq!(proxy.requests(), Vec::<String>::new());
    assert_eq!(BoardError::ReadOnly.kind(), "read_only");
    assert_eq!(
        BoardError::ReadOnly.to_string(),
        "This account may only read this list."
    );

    // The columns are the board's own and not the list's: they change, and
    // still no task is written.
    let view = board.set_columns(&names(&["ANGEBOT"])).await.unwrap();
    assert_eq!(view.columns, ["ANGEBOT"]);
    assert_eq!(proxy.puts(), Vec::<String>::new());
    assert_eq!(held_shared(&server, &hrefs[0]).await, before);

    // Back on a list of its own the account writes as ever.
    let account = setup::choose(&session, &server.list).await.unwrap();
    assert!(!account.read_only);
    let mut board = session.board().unwrap();
    board.load().await.unwrap();
    let view = board
        .create(NewCard {
            title: "Kette schärfen".into(),
            ..NewCard::default()
        })
        .await
        .unwrap();
    assert!(!view.read_only);
    assert_eq!(titles(&view, None), ["Kette schärfen"]);
}

#[tokio::test]
async fn a_list_the_account_may_only_read_gets_no_colour() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    server.shared(&[("a", "SUMMARY:Säge warten")]).await;
    drop(server.board(&[]));
    let session = proxy.session(&server);
    let shared = listed(&session, SHARED).await;
    assert!(shared.read_only);
    let board = session.board().unwrap();
    proxy.requests();

    // The overview said so: refused before any request.
    let refused = board.set_colour(&shared, "#2e7d32").await;
    assert!(matches!(refused, Err(BoardError::ReadOnly)), "{refused:?}");
    assert_eq!(proxy.requests(), Vec::<String>::new());

    // Where the server reported nothing, its own refusal is what is said.
    let unsaid = davboard::dav::List {
        read_only: false,
        ..shared.clone()
    };
    let refused = board.set_colour(&unsaid, "#2e7d32").await;
    assert!(matches!(refused, Err(BoardError::Denied)), "{refused:?}");
    assert_eq!(listed(&session, SHARED).await.color, shared.color);
}

#[tokio::test]
async fn the_overview_tells_an_account_what_it_may_now_do_on_its_list() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    server.shared(&[("a", "SUMMARY:Säge warten")]).await;
    drop(server.board(&[]));
    // The account was on the list before the board knew to ask: nothing
    // says yet that it may only read there.
    let session = proxy.session_on(&server, SHARED);
    assert!(!session.account().unwrap().unwrap().read_only);

    let (account, _) = setup::lists(&session).await.unwrap();

    assert!(account.read_only);
    assert!(session.account().unwrap().unwrap().read_only);
    let mut board = session.board().unwrap();
    assert!(board.load().await.unwrap().read_only);
    let refused = board.create(NewCard::default()).await;
    assert!(matches!(refused, Err(BoardError::ReadOnly)), "{refused:?}");
}

#[tokio::test]
async fn a_mirroring_write_the_server_refuses_does_not_fail_the_load() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    // Two titles name a column their tags do not: a load mirrors them.
    server
        .shared(&[
            ("a", "SUMMARY:ANGEBOT Müller\nCATEGORIES:ANFRAGE"),
            ("b", "SUMMARY:TERMIN Lorenzen"),
            ("c", "SUMMARY:ANFRAGE Petersen\nCATEGORIES:ANFRAGE"),
        ])
        .await;
    drop(server.board(&COLUMNS));
    let mut board = proxy.board_on_shared(&server);

    let view = board
        .load()
        .await
        .expect("a refused mirroring write does not stop the load");

    // The tasks stand as the server holds them, and the columns follow the
    // titles all the same.
    assert_eq!(view.cards.len(), 3);
    let offer = card(&view, "ANGEBOT Müller");
    assert_eq!(offer.task.tags, ["ANFRAGE"]);
    assert_eq!(offer.column.as_deref(), Some("ANGEBOT"));
    // One sentence for the load, not one per task.
    assert_eq!(
        view.problems,
        ["2 tasks could not be brought in line with their titles: \
          the server did not allow the change"]
    );
    assert_eq!(proxy.puts().len(), 2);

    // Under the tags rule nothing is mirrored, and the sentence goes.
    let view = board.set_stage_rule(Rule::Tags).unwrap();
    assert_eq!(view.problems.len(), 1);
    let view = board.load().await.unwrap();
    assert_eq!(view.problems, Vec::<String>::new());
}

#[tokio::test]
async fn one_refused_mirroring_write_leaves_the_others_to_go_through() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    let stuck = server
        .put("stuck", "SUMMARY:ANGEBOT Thomsen\nCATEGORIES:ANFRAGE")
        .await;
    let calm = server
        .put("calm", "SUMMARY:TERMIN Lorenzen\nCATEGORIES:ANFRAGE")
        .await;
    drop(server.board(&COLUMNS));
    proxy.forbid(&stuck);
    let mut board = proxy.board(&server);

    let view = board.load().await.expect("the load goes on");

    assert_eq!(card(&view, "TERMIN Lorenzen").task.tags, ["TERMIN"]);
    assert!(server.held(&[&calm]).await[0].contains("CATEGORIES:TERMIN"));
    assert_eq!(card(&view, "ANGEBOT Thomsen").task.tags, ["ANFRAGE"]);
    assert_eq!(
        view.problems,
        ["1 task could not be brought in line with its title: \
          the server did not allow the change"]
    );

    // Once the server takes the write, the next load mirrors it and says
    // nothing.
    proxy.seen.lock().unwrap().forbidden = None;
    let view = board.load().await.unwrap();
    assert_eq!(card(&view, "ANGEBOT Thomsen").task.tags, ["ANGEBOT"]);
    assert_eq!(view.problems, Vec::<String>::new());
}

#[tokio::test]
async fn a_write_the_server_forbids_says_that_the_server_did_not_allow_it() {
    let server = Server::start();
    let proxy = Proxy::start(&server).await;
    let hrefs = server.shared(&[("a", "SUMMARY:Säge warten")]).await;
    let before = held_shared(&server, &hrefs[0]).await;
    drop(server.board(&[]));
    // The board was not told that the account may only read here, as with
    // a server that reports no privileges: the server's own refusal is what
    // is left, and it is said as what it is.
    let mut board = proxy.board_on_shared(&server);
    let view = board.load().await.unwrap();
    let saw = card(&view, "Säge warten").clone();
    let denied = |refused: Result<View, BoardError>, what: &str| {
        assert!(
            matches!(refused, Err(BoardError::Denied)),
            "{what}: {refused:?}"
        );
    };

    let new = NewCard {
        title: "Kette schärfen".into(),
        ..NewCard::default()
    };
    denied(board.create(new).await, "create");
    let note = Changes {
        note: Some("Öl nachfüllen".into()),
        ..Changes::default()
    };
    denied(board.edit(&saw.href, &saw.etag, &note).await, "edit");
    denied(board.delete(&saw.href, &saw.etag).await, "delete");

    assert_eq!(BoardError::Denied.kind(), "denied");
    assert_eq!(
        BoardError::Denied.to_string(),
        "The server did not allow the change."
    );
    assert_eq!(held_shared(&server, &hrefs[0]).await, before);
}

// ── A server that takes the connection and never answers ───────────────────

/// A stand-in that accepts every connection and says nothing; how many it
/// accepted so far.
async fn silent_server() -> (String, Arc<Mutex<usize>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let accepted = Arc::new(Mutex::new(0));
    let count = accepted.clone();
    tokio::spawn(async move {
        // Kept open: a closed connection would be an answer of a kind.
        let mut held = Vec::new();
        while let Ok((connection, _)) = listener.accept().await {
            *count.lock().unwrap() += 1;
            held.push(connection);
        }
    });
    (url, accepted)
}

#[tokio::test]
async fn a_server_that_never_answers_is_given_up_on_and_not_asked_again() {
    let (url, accepted) = silent_server().await;
    let patience = Duration::from_millis(300);
    let dav = || {
        Dav::new(
            net::client().unwrap(),
            &url.parse().unwrap(),
            "demo",
            "demo",
            "/demo/tasks/",
        )
        .with_timeout(patience)
    };
    let gave_up = |error: DavError, what: &str| {
        assert!(
            matches!(&error, DavError::Server(message)
                if message.starts_with(what) && message.ends_with("the server did not answer within 0.3 seconds")),
            "{what}: {error:?}"
        );
    };
    let started = std::time::Instant::now();

    // A read, a write, and the way to the account's lists.
    gave_up(dav().list().await.unwrap_err(), "reading the task list");
    let written = dav()
        .update(
            "/demo/tasks/a.ics",
            "\"etag\"",
            &calendar("a", "SUMMARY:Säge warten"),
        )
        .await;
    gave_up(written.unwrap_err(), "writing the task");
    gave_up(dav().task_lists().await.unwrap_err(), "finding the account");

    // Each was asked once and given up on in its own time.
    assert_eq!(*accepted.lock().unwrap(), 3);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );

    // For the board it is a server that cannot be reached.
    let settings = std::env::temp_dir().join(format!("davboard-test-{}", uuid::Uuid::new_v4()));
    let failed = Board::new(dav(), &settings).load().await.unwrap_err();
    assert_eq!(failed.kind(), "server");
    assert!(
        failed.to_string().contains("did not answer within"),
        "{failed}"
    );
}
