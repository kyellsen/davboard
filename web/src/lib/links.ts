/**
 * The links in a note: addresses a click can follow, found in plain text.
 *
 * A note is text on the server and stays text; nothing here is written back.
 * Only what names its own scheme, or is an e-mail address, becomes a link —
 * a phone number without `tel:` in front is not guessed at. The schemes are
 * a fixed list, so a note can never carry a `javascript:` link into the page.
 *
 *   https://… http://…   a page
 *   mailto:…  or a bare address   a new mail, in the mail program
 *   tel:…                a call, with whatever the system uses for that
 *   mid:…                one mail by its Message-ID, in the mail program
 *   geo:…                a place, in the map program
 */

export type LinkKind = 'web' | 'mail' | 'phone' | 'message' | 'place';

export type Link = {
  kind: LinkKind;
  /** Where the click goes. */
  href: string;
  /** What stands on the chip: the host, the address, the number. */
  text: string;
};

const SCHEMES: Record<string, LinkKind> = {
  http: 'web',
  https: 'web',
  mailto: 'mail',
  tel: 'phone',
  mid: 'message',
  geo: 'place',
};

// A scheme of the list with what follows it up to the next blank or bracket,
// or a bare e-mail address.
const PATTERN = /\b(https?:\/\/|mailto:|tel:|mid:|geo:)[^\s<>"]+|[\w.+-]+@[\w-]+(?:\.[\w-]+)+/gi;

/** What a sentence ends with and an address does not. */
const TRAILING = /[.,;:!?)\]}'»“”]+$/;

function label(kind: LinkKind, href: string): string {
  const rest = href.slice(href.indexOf(':') + 1);
  if (kind === 'web') {
    try {
      return new URL(href).host.replace(/^www\./, '');
    } catch {
      return href;
    }
  }
  if (kind === 'mail' || kind === 'phone') {
    // Without `?subject=…`, and readable where it was percent-encoded.
    const plain = rest.split('?')[0] ?? rest;
    try {
      return decodeURIComponent(plain);
    } catch {
      return plain;
    }
  }
  return rest;
}

/** The links of `text`, in order, each address once. */
export function links(text: string): Link[] {
  const found: Link[] = [];
  for (const match of text.matchAll(PATTERN)) {
    const raw = match[0].replace(TRAILING, '');
    const scheme = match[1]?.replace(/:(\/\/)?$/, '').toLowerCase();
    const kind = scheme ? SCHEMES[scheme] : 'mail';
    if (!kind) continue;
    const href = scheme ? raw : `mailto:${raw}`;
    // A scheme with nothing behind it is no address.
    if (href.length <= href.indexOf(':') + (kind === 'web' ? 3 : 1)) continue;
    if (found.some((link) => link.href === href)) continue;
    found.push({ kind, href, text: label(kind, href) });
  }
  return found;
}

/** A link to call `number`: digits and a leading plus, nothing else. */
export function phoneLink(number: string): string {
  const plus = number.trim().startsWith('+') ? '+' : '';
  return `tel:${plus}${number.replace(/\D/g, '')}`;
}

/** A link that writes to `address`. */
export const mailLink = (address: string) => `mailto:${address.trim()}`;

/**
 * A link that shows `address` on a map: OpenStreetMap's search, because a
 * `geo:` link needs coordinates and an address book holds none.
 */
export const placeLink = (address: string) =>
  `https://www.openstreetmap.org/search?query=${encodeURIComponent(address)}`;
