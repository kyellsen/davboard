// The board's JSON API (crates/davboard/src/server.rs). Every write answers
// with the whole board, so the page never patches its own copy.

/** Who a card is about: a name, and the address of the contact in an address book. */
export type ContactRef = {
  name: string;
  /** Empty for a contact another client wrote as text alone. */
  href: string;
};

/** A number or a mail address, with what the address book says it is for. */
export type Reach = { value: string; kinds: string[] };

/** A contact as the address book holds it (vcard.rs); read only. */
export type Person = {
  href: string;
  name: string;
  org: string;
  phones: Reach[];
  emails: Reach[];
  /** Postal addresses, each on one line. */
  addresses: string[];
  urls: string[];
};

/** An appointment made from a card (event.rs). */
export type Appointment = {
  href: string;
  etag: string;
  uid: string;
  title: string;
  /** `YYYY-MM-DD` for whole days, else like a card's `due`. */
  start: string;
  /** The last day, or the instant it ends. */
  end: string | null;
  location: string;
  /** The uid of the card it belongs to. */
  task: string;
};

/** An appointment to make: `end` in the shape of `start`, or empty. */
export type NewAppointment = { start: string; end: string; location: string };

export type Card = {
  href: string;
  etag: string;
  uid: string;
  title: string;
  note: string;
  /** `YYYY-MM-DD`, `…THH:MM:SSZ`, or `…THH:MM:SS` without a zone. */
  due: string | null;
  /** Closed: completed, or cancelled — either way it stands with the completed cards. */
  completed: boolean;
  /** Closed as cancelled (`STATUS:CANCELLED`), not completed. */
  cancelled: boolean;
  /** The task repeats; the board shows its series and does not complete it. */
  repeats: boolean;
  tags: string[];
  /** The people the card is about. */
  contacts: ContactRef[];
  sort: number;
  /** When it last changed, `YYYY-MM-DDTHH:MM:SSZ`; empty where the task says nothing. */
  modified: string;
  /** The column the stage rules put the card in; null is the catch-all. */
  column: string | null;
  /** The column the title names with its first word in capitals; always null under the `tags` rule. */
  keyword: string | null;
};

/** Where a list reads a task's column from: the title's first word, or the tags alone. */
export type StageRule = 'title' | 'tags';

export type View = {
  list: string;
  columns: string[];
  stage_rule: StageRule;
  suggestions: string[];
  cards: Card[];
  /** The contacts the cards link to, by the address the link names. */
  people: Record<string, Person>;
  /** The appointments of the cards, by the card's uid, the earliest first. */
  events: Record<string, Appointment[]>;
  /** The calendar appointments are made in; null until one is picked. */
  calendar: string | null;
  /**
   * The account may read this list and not write it: no task on it is
   * changed. A picture kept by an older version does not say.
   */
  read_only?: boolean;
  /** What could not be read beside the tasks, and what a load could not write, in sentences. */
  problems: string[];
};

export type Changes = {
  title?: string;
  note?: string;
  due?: string;
  tags?: string[];
  /** All of the card's contacts; an empty list unlinks every one. */
  contacts?: ContactRef[];
  completed?: boolean;
};

export type NewCard = {
  title: string;
  note: string;
  due: string;
  tags: string[];
  column: string | null;
};

/** Where the session stands before there is a board (session.rs, `Status`). */
export type State = {
  /** What is still to do: sign in, choose a list — or `keyring` when it does not answer. */
  stage: 'login' | 'list' | 'board' | 'keyring';
  server: string;
  user: string;
  list: string;
  list_name: string;
  /** Whether the sign-in survives a restart. */
  keyring: boolean;
  /** The account comes from the environment (demo, tests) and cannot be changed. */
  fixed: boolean;
  /** A Nextcloud login is waiting for the user in the other tab. */
  waiting: boolean;
  /** Why the last Nextcloud login ended without a sign-in. */
  login_problem: string | null;
  /** After a sign-out: why the access could not be revoked on the server. */
  left_behind?: string | null;
};

/**
 * A task list of the account; `color` is `#rrggbb` where the server has one.
 * `read_only`: the server says the account may read it and not write it.
 */
export type TaskList = { href: string; name: string; color: string | null; read_only?: boolean };

/**
 * `conflict`: changed elsewhere, reload. `invalid`: a rule says no.
 * `repeating`, `changed_dates`: a repeating task is not completed here, and
 * one with changed single dates not changed at all.
 * `read_only`: the account may only read the list. `denied`: the server
 * answered the change with 403.
 * `setup`: nobody is signed in or no list is chosen. `keyring`: it is locked.
 */
export class ApiError extends Error {
  constructor(
    readonly kind:
      | 'conflict'
      | 'invalid'
      | 'repeating'
      | 'changed_dates'
      | 'read_only'
      | 'denied'
      | 'server'
      | 'forbidden'
      | 'network'
      | 'setup'
      | 'keyring',
    message: string,
  ) {
    super(message);
  }
}

// The server writes the token of this start into the page (index.html).
const token = document.querySelector<HTMLMetaElement>('meta[name="davboard-token"]')?.content ?? '';

async function call<T = View>(method: string, path: string, body?: unknown): Promise<T> {
  let response: Response;
  try {
    response = await fetch(`/api${path}`, {
      method,
      headers: { 'x-davboard-token': token, 'content-type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    throw new ApiError('network', 'davboard is not running any more');
  }
  const answer = await response.json().catch(() => null);
  if (!response.ok) {
    throw new ApiError(answer?.error ?? 'server', answer?.message ?? `HTTP ${response.status}`);
  }
  return answer as T;
}

type Ref = Pick<Card, 'href' | 'etag'>;
const ref = ({ href, etag }: Ref) => ({ href, etag });

export const api = {
  load: () => call('GET', '/board'),
  create: (card: NewCard) => call('POST', '/tasks', card),
  edit: (card: Ref, changes: Changes) => call('PATCH', '/tasks', { ...ref(card), changes }),
  move: (card: Ref, column: string | null, before: string | null) =>
    call('POST', '/tasks/move', { ...ref(card), column, before }),
  remove: (card: Ref) => call('DELETE', '/tasks', ref(card)),
  setColumns: (columns: string[]) => call('PUT', '/columns', { columns }),
  renameColumn: (from: string, to: string) => call('POST', '/columns/rename', { from, to }),
  setStageRule: (rule: StageRule) => call('PUT', '/stage-rule', { rule }),
  /** The contacts of the account's address books that match `text`. */
  searchContacts: (text: string) =>
    call<{ contacts: Person[] }>('POST', '/contacts/search', { text }),
  /** The calendars an appointment can be made in. */
  calendars: () => call<{ calendars: TaskList[] }>('GET', '/calendars'),
  setCalendar: (href: string | null) => call('PUT', '/calendar', { href }),
  schedule: (card: Pick<Card, 'href'>, event: NewAppointment) =>
    call('POST', '/events', { href: card.href, event }),
  unschedule: (event: Ref) => call('DELETE', '/events', ref(event)),
};

/** Signing in, choosing the list, signing out. */
export const setup = {
  state: () => call<State>('GET', '/state'),
  /** Starts a Nextcloud login; the answer is the page to sign in on. */
  nextcloud: (server: string) =>
    call<{ login_url: string }>('POST', '/login/nextcloud', { server }),
  cancel: () => call<State>('POST', '/login/cancel'),
  password: (server: string, user: string, password: string) =>
    call<State>('POST', '/login/password', { server, user, password }),
  lists: () => call<{ chosen: string; lists: TaskList[] }>('GET', '/lists'),
  /** Gives a list a colour on the server; the answer is the lists as the server holds them then. */
  colour: (href: string, color: string) =>
    call<{ chosen: string; lists: TaskList[] }>('PUT', '/lists/color', { href, color }),
  choose: (href: string) => call<State>('PUT', '/list', { href }),
  signOut: () => call<State>('POST', '/logout'),
};
