/**
 * What this browser remembers about how the board is looked at: whether the
 * sidebar is open, and how each column of each list is sorted. None of it is
 * the list's state — another device sorts as it likes — so it stays here and
 * never reaches the server.
 */

import { SORTS, type Sorts } from './lanes';

const SIDEBAR = 'davboard.sidebar';
const SORT = 'davboard.sort';

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null; // a browser without storage starts from the defaults
  }
}

function write(key: string, value: string | null) {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {
    // Without storage the choice lasts until the page is reloaded.
  }
}

/** Whether the sidebar is open; `wide` is the answer nothing was stored for. */
export function sidebarOpen(wide: boolean): boolean {
  const stored = read(SIDEBAR);
  return stored === null ? wide : stored === 'open';
}

export function keepSidebar(open: boolean) {
  write(SIDEBAR, open ? 'open' : 'closed');
}

const key = (list: string) => list.replace(/\/+$/, '');

/** The sorts in `text` for `list`, without anything that is no sort; exported for the tests. */
export function parseSorts(text: string | null, list: string): Sorts {
  try {
    const stored: unknown = JSON.parse(text ?? '{}');
    const lanes = (stored as Record<string, unknown>)[key(list)];
    if (typeof lanes !== 'object' || lanes === null) return {};
    return Object.fromEntries(
      Object.entries(lanes).filter(
        ([, sort]) => sort !== 'manual' && (SORTS as readonly unknown[]).includes(sort),
      ),
    ) as Sorts;
  } catch {
    return {};
  }
}

/** `text` with the sorts of `list` replaced; exported for the tests. */
export function withSorts(text: string | null, list: string, sorts: Sorts): string {
  let stored: Record<string, Sorts> = {};
  try {
    const parsed: unknown = JSON.parse(text ?? '{}');
    if (typeof parsed === 'object' && parsed !== null) stored = parsed as Record<string, Sorts>;
  } catch {
    // What was stored is unreadable: start again.
  }
  if (Object.keys(sorts).length) stored[key(list)] = sorts;
  else delete stored[key(list)];
  return JSON.stringify(stored);
}

export const loadSorts = (list: string): Sorts => parseSorts(read(SORT), list);
export const keepSorts = (list: string, sorts: Sorts) =>
  write(SORT, withSorts(read(SORT), list, sorts));
