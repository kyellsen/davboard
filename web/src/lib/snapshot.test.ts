import { expect, test } from 'vitest';
import type { View } from './api';
import { pack, unpack } from './snapshot';

const kim = { server: 'https://cloud.example', user: 'kim' };
const view = (list: string): View => ({
  list,
  columns: ['ANGEBOT'],
  suggestions: [],
  cards: [],
  people: {},
  events: {},
  calendar: null,
  stage_rule: 'title',
  problems: [],
});

test('a picture comes back for the list it was taken of', () => {
  const text = pack(kim, view('/kim/tasks/'));

  expect(unpack(kim, '/kim/tasks/', text)).toEqual(view('/kim/tasks/'));
  expect(unpack(kim, '/kim/tasks', text)).toEqual(view('/kim/tasks/'));
  expect(unpack(kim, '/kim/home/', text)).toBeNull();
});

test('each list of the account keeps its own picture', () => {
  const text = pack(kim, view('/kim/home/'), pack(kim, view('/kim/tasks/')));

  expect(unpack(kim, '/kim/tasks/', text)?.list).toBe('/kim/tasks/');
  expect(unpack(kim, '/kim/home/', text)?.list).toBe('/kim/home/');
});

test('another account sees none of them, and starts the store afresh', () => {
  const text = pack(kim, view('/kim/tasks/'));
  const ada = { ...kim, user: 'ada' };

  expect(unpack(ada, '/kim/tasks/', text)).toBeNull();
  expect(unpack(kim, '/kim/tasks/', pack(ada, view('/ada/tasks/'), text))).toBeNull();
});

test('a picture from before contacts and appointments is filled up with none', () => {
  const old = {
    for: 'https://cloud.example\nkim',
    views: {
      '/kim/tasks': {
        list: '/kim/tasks/',
        columns: [],
        suggestions: [],
        cards: [{ href: '/a.ics', title: 'Weide' }],
      },
    },
  };

  const read = unpack(kim, '/kim/tasks/', JSON.stringify(old));

  expect(read?.cards[0]?.contacts).toEqual([]);
  expect(read).toMatchObject({
    people: {},
    events: {},
    calendar: null,
    stage_rule: 'title',
    problems: [],
  });
});

test('what could not be read last time is not shown again from the picture', () => {
  const text = pack(kim, { ...view('/kim/tasks/'), problems: ['The contacts could not be read'] });

  expect(unpack(kim, '/kim/tasks/', text)?.problems).toEqual([]);
});

test('text that is no picture is ignored', () => {
  expect(unpack(kim, '/kim/tasks/', null)).toBeNull();
  expect(unpack(kim, '/kim/tasks/', 'not json')).toBeNull();
  expect(
    unpack(kim, '/kim/tasks/', '{"for":"https://cloud.example\\nkim","views":{"/kim/tasks":{}}}'),
  ).toBeNull();
});
