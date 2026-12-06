import { describe, expect, it } from 'vitest';
import { links, phoneLink, placeLink } from './links';

describe('links', () => {
  it('finds a page, a mail, a call and a message, each with what the chip says', () => {
    const note = [
      'Angebot: https://www.example.org/angebote/42?x=1 und Plan.',
      'Schreiben an mailto:kim@example.org?subject=Weide, anrufen tel:+49-30-23125-104',
      'Die Anfrage: mid:abc.123@mail.example.org',
    ].join('\n');

    expect(links(note)).toEqual([
      { kind: 'web', href: 'https://www.example.org/angebote/42?x=1', text: 'example.org' },
      { kind: 'mail', href: 'mailto:kim@example.org?subject=Weide', text: 'kim@example.org' },
      { kind: 'phone', href: 'tel:+49-30-23125-104', text: '+49-30-23125-104' },
      { kind: 'message', href: 'mid:abc.123@mail.example.org', text: 'abc.123@mail.example.org' },
    ]);
  });

  it('takes a bare e-mail address as a mail', () => {
    expect(links('Hofweg 2, jo@example.org ')).toEqual([
      { kind: 'mail', href: 'mailto:jo@example.org', text: 'jo@example.org' },
    ]);
  });

  it('leaves the end of the sentence out of the address', () => {
    expect(links('(siehe https://example.org/a).')[0]?.href).toBe('https://example.org/a');
    expect(links('Mail an kim@example.org, dann warten')[0]?.href).toBe('mailto:kim@example.org');
  });

  it('names an address once', () => {
    expect(links('https://example.org https://example.org')).toHaveLength(1);
  });

  it('makes no link of another scheme, of a bare number or of a scheme alone', () => {
    expect(links('javascript:alert(1) file:///etc/passwd data:text/html,x')).toEqual([]);
    expect(links('030 23125 104, 40€ netto, 200x30-35')).toEqual([]);
    expect(links('tel: und https:// und mailto:')).toEqual([]);
  });

  it('shows a place by its coordinates', () => {
    expect(links('geo:54.17,10.55')).toEqual([
      { kind: 'place', href: 'geo:54.17,10.55', text: '54.17,10.55' },
    ]);
  });
});

describe('links for a contact', () => {
  it('calls the digits of a number, with its plus', () => {
    expect(phoneLink('+49 (30) 23 125-104')).toBe('tel:+493023125104');
    expect(phoneLink('030 / 23125104')).toBe('tel:03023125104');
  });

  it('searches an address on the map', () => {
    expect(placeLink('Am Anger 4a, 12345 Lindenau')).toBe(
      'https://www.openstreetmap.org/search?query=Am%20Anger%204a%2C%2012345%20Lindenau',
    );
  });
});
