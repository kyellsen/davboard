import { describe, expect, it } from 'vitest';
import { fill, isColumnName, pickLang } from './lang';
import { messages } from './messages';

describe('pickLang', () => {
  it('takes the first browser language the board speaks', () => {
    expect(pickLang(null, ['fr-FR', 'de-DE', 'en'])).toBe('de');
    expect(pickLang(null, ['en-GB', 'de'])).toBe('en');
  });

  it('falls back to English', () => {
    expect(pickLang(null, ['fr', 'nl'])).toBe('en');
    expect(pickLang(null, [])).toBe('en');
  });

  it('lets a stored pick win, unless it is none of the languages', () => {
    expect(pickLang('en', ['de'])).toBe('en');
    expect(pickLang('xx', ['de'])).toBe('de');
  });
});

describe('fill', () => {
  it('puts the values into their places', () => {
    expect(fill('Delete “{title}”? {n} left', { title: 'A', n: 2 })).toBe('Delete “A”? 2 left');
  });

  it('leaves a place without a value as written', () => {
    expect(fill('Hello {name}')).toBe('Hello {name}');
  });
});

describe('isColumnName', () => {
  it('accepts one word of letters, umlauts included', () => {
    expect(isColumnName('ANGEBOT')).toBe(true);
    expect(isColumnName('Prüfung')).toBe(true);
  });

  it('refuses two words, digits and single letters', () => {
    expect(isColumnName('In Arbeit')).toBe(false);
    expect(isColumnName('Q3')).toBe(false);
    expect(isColumnName('A')).toBe(false);
    expect(isColumnName('')).toBe(false);
  });
});

describe('messages', () => {
  it('have the same places in both languages', () => {
    const places = (text: string) => [...text.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
    for (const key of Object.keys(messages.en) as (keyof typeof messages.en)[]) {
      expect(places(messages.de[key]), key).toEqual(places(messages.en[key]));
    }
  });
});
