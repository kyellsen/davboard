import { describe, expect, it } from 'vitest';
import type { View } from './api';
import { pack, unpack } from './snapshot';

const kim = { server: 'https://cloud.example/remote.php/dav', user: 'kim', list: '/tasks/' };
const view: View = { list: '/tasks/', columns: ['ANGEBOT'], suggestions: [], cards: [] };

describe('snapshot', () => {
  it('comes back for the account and list it was taken for', () => {
    expect(unpack(kim, pack(kim, view))).toEqual(view);
  });

  it('is not shown to another account or on another list', () => {
    expect(unpack({ ...kim, user: 'ana' }, pack(kim, view))).toBeNull();
    expect(unpack({ ...kim, list: '/other/' }, pack(kim, view))).toBeNull();
  });

  it('is dropped when it is not a view', () => {
    expect(unpack(kim, null)).toBeNull();
    expect(unpack(kim, 'not json')).toBeNull();
    expect(unpack(kim, JSON.stringify({ for: 'x', view: {} }))).toBeNull();
    expect(
      unpack(kim, JSON.stringify({ for: [kim.server, kim.user, kim.list].join('\n'), view: {} })),
    ).toBeNull();
  });
});
