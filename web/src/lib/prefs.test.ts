import { expect, test } from 'vitest';
import { parseSorts, withSorts } from './prefs';

test('each list keeps the sorts of its own columns', () => {
  const text = withSorts(withSorts(null, '/kim/tasks/', { ANGEBOT: 'due' }), '/kim/home/', {
    HEUTE: 'title',
  });

  expect(parseSorts(text, '/kim/tasks')).toEqual({ ANGEBOT: 'due' });
  expect(parseSorts(text, '/kim/home/')).toEqual({ HEUTE: 'title' });
});

test('a list sorted by hand again is forgotten', () => {
  const text = withSorts(withSorts(null, '/kim/tasks/', { ANGEBOT: 'due' }), '/kim/tasks/', {});

  expect(text).toBe('{}');
});

test('what is no sort is dropped', () => {
  expect(
    parseSorts('{"/kim/tasks":{"A":"due","B":"sideways","C":"manual"}}', '/kim/tasks/'),
  ).toEqual({ A: 'due' });
  expect(parseSorts('not json', '/kim/tasks/')).toEqual({});
  expect(parseSorts(null, '/kim/tasks/')).toEqual({});
});
