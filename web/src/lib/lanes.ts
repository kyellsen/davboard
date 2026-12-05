// The board's view as lanes: the catch-all first, then one lane per column.

import type { Card, View } from './api';

/** A card as the drag-and-drop library wants it: with an `id`. */
export type Item = Card & { id: string };

export type Lane = {
  /** The key for the library; the column's name, or a fixed one for the catch-all. */
  id: string;
  /** The column's name; null is the catch-all. */
  column: string | null;
  cards: Item[];
};

export const CATCH_ALL = '\u0000catch-all';

/** True when every word of `filter` occurs in the card's title, note or tags. */
export function matches(card: Card, filter: string): boolean {
  const text = [card.title, card.note, ...card.tags].join('\n').toLowerCase();
  return filter
    .toLowerCase()
    .split(/\s+/)
    .every((word) => text.includes(word));
}

export function buildLanes(view: View, filter: string, showDone: boolean): Lane[] {
  const lane = (column: string | null): Lane => ({
    id: column ?? CATCH_ALL,
    column,
    cards: view.cards
      .filter((c) => c.column === column && (showDone || !c.completed) && matches(c, filter))
      .map((c) => ({ ...c, id: c.href })),
  });
  return [lane(null), ...view.columns.map(lane)];
}

/** The tags a card shows as labels: all but the one that is its column. */
export function labels(card: Card): string[] {
  const column = card.column?.toLowerCase();
  return card.tags.filter((tag) => tag.toLowerCase() !== column);
}

/** Where each card stands: its lane and the card after it, to tell a drop that moved nothing. */
export function positions(lanes: Lane[]): Map<string, string> {
  const at = new Map<string, string>();
  for (const lane of lanes) {
    lane.cards.forEach((card, i) =>
      at.set(card.href, `${lane.id}\n${lane.cards[i + 1]?.href ?? ''}`),
    );
  }
  return at;
}
