// The board's view as lanes: the catch-all first, then one lane per column.
// Within a lane the open cards come first, in the order the lane is sorted
// by; the completed ones stand below them, always.

import type { Card, View } from './api';

/** A card as the drag-and-drop library wants it: with an `id`. */
export type Item = Card & { id: string };

export type Lane = {
  /** The key for the library; the column's name, or a fixed one for the catch-all. */
  id: string;
  /** The column's name; null is the catch-all. */
  column: string | null;
  /** The open cards, which can be dragged. */
  cards: Item[];
  /** The completed cards, below the open ones. */
  done: Item[];
};

export const CATCH_ALL = '\u0000catch-all';

/** How a lane orders its cards. `manual` is the order on the server, which a drag changes. */
export const SORTS = ['manual', 'due', 'title', 'modified'] as const;
export type Sort = (typeof SORTS)[number];
/** The sort of each lane that is not `manual`, by lane id. */
export type Sorts = Record<string, Sort>;

export const sortOf = (sorts: Sorts, lane: string): Sort => sorts[lane] ?? 'manual';

/** True when every word of `filter` occurs in the card's title, note, tags or contacts. */
export function matches(card: Card, filter: string): boolean {
  const text = [card.title, card.note, ...card.tags, ...card.contacts.map((c) => c.name)]
    .join('\n')
    .toLowerCase();
  return filter
    .toLowerCase()
    .split(/\s+/)
    .every((word) => text.includes(word));
}

const manual = (a: Card, b: Card) => a.sort - b.sort || a.href.localeCompare(b.href);

/** The order `sort` puts two cards in; ties fall back to the manual order. */
export function compare(sort: Sort, locale?: string): (a: Card, b: Card) => number {
  switch (sort) {
    case 'due':
      // The soonest first; a card without a due date has time, so it is last.
      return (a, b) =>
        Number(a.due === null) - Number(b.due === null) ||
        (a.due ?? '').localeCompare(b.due ?? '') ||
        manual(a, b);
    case 'title':
      return (a, b) =>
        a.title.localeCompare(b.title, locale, { numeric: true, sensitivity: 'base' }) ||
        manual(a, b);
    case 'modified':
      // The latest change first.
      return (a, b) => b.modified.localeCompare(a.modified) || manual(a, b);
    default:
      return manual;
  }
}

export function buildLanes(view: View, filter: string, sorts: Sorts = {}, locale?: string): Lane[] {
  const lane = (column: string | null): Lane => {
    const id = column ?? CATCH_ALL;
    const all = view.cards
      .filter((c) => c.column === column && matches(c, filter))
      .map((c) => ({ ...c, id: c.href }))
      .sort(compare(sortOf(sorts, id), locale));
    return {
      id,
      column,
      cards: all.filter((c) => !c.completed),
      done: all.filter((c) => c.completed),
    };
  };
  return [lane(null), ...view.columns.map(lane)];
}

/** The tags a card shows as labels: all but the one that is its column. */
export function labels(card: Card): string[] {
  const column = card.column?.toLowerCase();
  return card.tags.filter((tag) => tag.toLowerCase() !== column);
}

/** Where each open card stands: its lane and the card after it, to tell a drop that moved nothing. */
export function positions(lanes: Lane[]): Map<string, string> {
  const at = new Map<string, string>();
  for (const lane of lanes) {
    lane.cards.forEach((card, i) =>
      at.set(card.href, `${lane.id}\n${lane.cards[i + 1]?.href ?? ''}`),
    );
  }
  return at;
}

/** The lane a position names. */
export const laneOf = (position: string | undefined) => position?.split('\n')[0];
