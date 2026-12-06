/**
 * The board as it was last loaded, kept in this browser so the next start —
 * and a switch to another list — shows something at once.
 *
 * It is a picture for start-up speed and nothing else: the server's list
 * stays the only truth. The page shows the picture, fetches the list, and
 * takes no input until the list has answered. One picture is kept per list of
 * the signed-in account; all of them are thrown away on sign-out, and when
 * another account signs in.
 */

import type { View } from './api';

const KEY = 'davboard.snapshot';

export type Account = { server: string; user: string };

type Stored = { for: string; views: Record<string, View> };

const name = ({ server, user }: Account) => [server, user].join('\n');
/** A list's path with or without its closing slash is the same list. */
const key = (list: string) => list.replace(/\/+$/, '');

function read(account: Account, text: string | null): Stored {
  const empty = { for: name(account), views: {} };
  if (!text) return empty;
  try {
    const stored = JSON.parse(text) as Partial<Stored>;
    if (stored.for !== empty.for || typeof stored.views !== 'object' || !stored.views) return empty;
    return { for: empty.for, views: stored.views };
  } catch {
    return empty;
  }
}

/** What is stored once `view` is added to `text`, as text; exported for the tests. */
export function pack(account: Account, view: View, text: string | null = null): string {
  const stored = read(account, text);
  stored.views[key(view.list)] = view;
  return JSON.stringify(stored);
}

/**
 * The picture of `list` in `text`, if it is this account's and looks like a
 * view. A picture taken before cards had contacts and appointments is filled
 * up with none, and one taken before there was a stage rule reads `title`,
 * so the page that reads it finds what it expects.
 */
export function unpack(account: Account, list: string, text: string | null): View | null {
  const view = read(account, text).views[key(list)];
  if (!view || !Array.isArray(view.cards) || !Array.isArray(view.columns)) return null;
  return {
    ...view,
    cards: view.cards.map((card) => ({ ...card, contacts: card.contacts ?? [] })),
    people: view.people ?? {},
    events: view.events ?? {},
    calendar: view.calendar ?? null,
    stage_rule: view.stage_rule ?? 'title',
    problems: [],
  };
}

export function save(account: Account, view: View) {
  try {
    localStorage.setItem(KEY, pack(account, view, localStorage.getItem(KEY)));
  } catch {
    // A full or missing storage only costs the quick start.
  }
}

export function load(account: Account, list: string): View | null {
  try {
    return unpack(account, list, localStorage.getItem(KEY));
  } catch {
    return null;
  }
}

export function clear() {
  try {
    localStorage.removeItem(KEY);
  } catch {
    // Nothing was stored.
  }
}
