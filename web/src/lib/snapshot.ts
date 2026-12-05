/**
 * The board as it was last loaded, kept in this browser so the next start
 * shows something at once.
 *
 * It is a picture for start-up speed and nothing else: the server's list
 * stays the only truth. The page shows the picture, fetches the list, and
 * takes no input until the list has answered. It is kept per account and
 * list, and thrown away on sign-out and when the list is switched.
 */

import type { View } from './api';

const KEY = 'davboard.snapshot';

export type Identity = { server: string; user: string; list: string };

type Stored = { for: string; view: View };

const name = ({ server, user, list }: Identity) => [server, user, list].join('\n');

/** What is stored, as text; exported for the tests. */
export function pack(identity: Identity, view: View): string {
  return JSON.stringify({ for: name(identity), view } satisfies Stored);
}

/** The view in `text` if it is this account's and looks like a view. */
export function unpack(identity: Identity, text: string | null): View | null {
  if (!text) return null;
  try {
    const stored = JSON.parse(text) as Partial<Stored>;
    const view = stored.view;
    if (stored.for !== name(identity) || !view) return null;
    return Array.isArray(view.cards) && Array.isArray(view.columns) ? view : null;
  } catch {
    return null;
  }
}

export function save(identity: Identity, view: View) {
  try {
    localStorage.setItem(KEY, pack(identity, view));
  } catch {
    // A full or missing storage only costs the quick start.
  }
}

export function load(identity: Identity): View | null {
  try {
    return unpack(identity, localStorage.getItem(KEY));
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
