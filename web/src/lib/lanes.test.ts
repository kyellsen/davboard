import { describe, expect, it } from 'vitest';
import type { Card, View } from './api';
import { buildLanes, labels, matches, positions } from './lanes';

const card = (title: string, over: Partial<Card> = {}): Card => ({
  href: `/${title}.ics`,
  etag: '"1"',
  uid: title,
  title,
  note: '',
  due: null,
  completed: false,
  tags: [],
  sort: 0,
  column: null,
  keyword: null,
  ...over,
});

const view: View = {
  list: '/tasks/',
  columns: ['ANGEBOT', 'Termin'],
  suggestions: [],
  cards: [
    card('Säge warten', { tags: ['Werkstatt'] }),
    card('ANGEBOT Müller', {
      column: 'ANGEBOT',
      tags: ['ANGEBOT', 'Privat'],
      note: 'Weide am Hof',
    }),
    card('ANGEBOT Clausen', { column: 'ANGEBOT', completed: true }),
    card('Hansen Fichte', { column: 'Termin', tags: ['termin'] }),
  ],
};

const titles = (lanes: ReturnType<typeof buildLanes>) =>
  lanes.map((l) => l.cards.map((c) => c.title));

describe('lanes', () => {
  it('puts the catch-all first and hides completed cards unless asked', () => {
    expect(titles(buildLanes(view, '', false))).toEqual([
      ['Säge warten'],
      ['ANGEBOT Müller'],
      ['Hansen Fichte'],
    ]);
    expect(titles(buildLanes(view, '', true))[1]).toEqual(['ANGEBOT Müller', 'ANGEBOT Clausen']);
  });

  it('filters on every word across title, note and tags', () => {
    expect(titles(buildLanes(view, 'müller hof', false))).toEqual([[], ['ANGEBOT Müller'], []]);
    expect(matches(view.cards[0]!, 'werkstatt')).toBe(true);
    expect(matches(view.cards[0]!, 'säge fichte')).toBe(false);
  });

  it('labels a card with its tags except its column, whatever the case', () => {
    expect(labels(view.cards[1]!)).toEqual(['Privat']);
    expect(labels(view.cards[3]!)).toEqual([]);
  });

  it('tells a drop back into the same place from a move', () => {
    const before = positions(buildLanes(view, '', true));
    const moved = buildLanes(view, '', true);
    moved[1]!.cards.reverse();
    const after = positions(moved);
    expect(after.get('/Hansen Fichte.ics')).toBe(before.get('/Hansen Fichte.ics'));
    expect(after.get('/ANGEBOT Müller.ics')).not.toBe(before.get('/ANGEBOT Müller.ics'));
  });
});
