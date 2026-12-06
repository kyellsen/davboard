import { describe, expect, it } from 'vitest';
import type { Card, View } from './api';
import { buildLanes, labels, laneOf, matches, positions } from './lanes';

const card = (title: string, over: Partial<Card> = {}): Card => ({
  href: `/${title}.ics`,
  etag: '"1"',
  uid: title,
  title,
  note: '',
  due: null,
  completed: false,
  cancelled: false,
  repeats: false,
  tags: [],
  contacts: [],
  sort: 0,
  modified: '',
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
      sort: 2,
      due: '2027-03-01',
      modified: '2026-12-01T08:00:00Z',
    }),
    card('ANGEBOT Lorenzen', { column: 'ANGEBOT', completed: true, sort: 1 }),
    card('ANGEBOT Ahrens', {
      column: 'ANGEBOT',
      sort: 3,
      due: '2027-02-01',
      modified: '2026-12-04T08:00:00Z',
    }),
    card('ANGEBOT Zander', { column: 'ANGEBOT', sort: 4, modified: '2026-12-02T08:00:00Z' }),
    card('Thomsen Fichte', {
      column: 'Termin',
      tags: ['termin'],
      contacts: [{ name: 'Jo Thomsen', href: 'https://dav.example.org/books/jo.vcf' }],
    }),
  ],
  people: {},
  events: {},
  calendar: null,
  stage_rule: 'title',
  problems: [],
};

const titles = (lanes: ReturnType<typeof buildLanes>) =>
  lanes.map((l) => l.cards.map((c) => c.title));
const offers = (sort: 'manual' | 'due' | 'title' | 'modified') =>
  buildLanes(view, '', { ANGEBOT: sort })[1]!;

describe('lanes', () => {
  it('puts the catch-all first and the completed cards below the open ones', () => {
    const lanes = buildLanes(view, '');
    expect(titles(lanes)).toEqual([
      ['Säge warten'],
      ['ANGEBOT Müller', 'ANGEBOT Ahrens', 'ANGEBOT Zander'],
      ['Thomsen Fichte'],
    ]);
    expect(lanes[1]!.done.map((c) => c.title)).toEqual(['ANGEBOT Lorenzen']);
  });

  it('sorts one lane by due date, title or last change, and leaves the others alone', () => {
    const names = (lane: ReturnType<typeof offers>) =>
      lane.cards.map((c) => c.title.replace('ANGEBOT ', ''));
    expect(names(offers('manual'))).toEqual(['Müller', 'Ahrens', 'Zander']);
    expect(names(offers('due'))).toEqual(['Ahrens', 'Müller', 'Zander']);
    expect(names(offers('title'))).toEqual(['Ahrens', 'Müller', 'Zander']);
    expect(names(offers('modified'))).toEqual(['Ahrens', 'Zander', 'Müller']);
    expect(offers('title').done.map((c) => c.title)).toEqual(['ANGEBOT Lorenzen']);
  });

  it('filters on every word across title, note and tags', () => {
    expect(titles(buildLanes(view, 'müller hof'))).toEqual([[], ['ANGEBOT Müller'], []]);
    expect(matches(view.cards[0]!, 'werkstatt')).toBe(true);
    expect(matches(view.cards[0]!, 'säge fichte')).toBe(false);
    // The people a card is about are found by name.
    expect(matches(view.cards[5]!, 'jo fichte')).toBe(true);
  });

  it('labels a card with its tags except its column, whatever the case', () => {
    expect(labels(view.cards[1]!)).toEqual(['Privat']);
    expect(labels(view.cards[5]!)).toEqual([]);
  });

  it('tells a drop back into the same place from a move', () => {
    const before = positions(buildLanes(view, ''));
    const moved = buildLanes(view, '');
    const [first, second, third] = moved[1]!.cards;
    moved[1]!.cards = [second!, first!, third!];
    const after = positions(moved);
    expect(after.get('/Thomsen Fichte.ics')).toBe(before.get('/Thomsen Fichte.ics'));
    expect(after.get('/ANGEBOT Müller.ics')).not.toBe(before.get('/ANGEBOT Müller.ics'));
    expect(laneOf(after.get('/ANGEBOT Müller.ics'))).toBe('ANGEBOT');
  });
});
