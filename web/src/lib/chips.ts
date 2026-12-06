// The links a card offers, as chips: those found in its note, and the ways
// to reach the people it is about. One place says what each chip does, so
// the card and its dialog tell the same thing.

import type { Person } from './api';
import { t } from './i18n.svelte';
import { links, mailLink, phoneLink, placeLink, type LinkKind } from './links';

export type Chip = {
  kind: LinkKind;
  href: string;
  /** What the chip says beside its icon. */
  text: string;
  /** What the click does, in words. */
  title: string;
};

/** The links of a note. A mail by its Message-ID says "Mail": the id says nothing. */
export function noteChips(note: string): Chip[] {
  return links(note).map((link) => {
    switch (link.kind) {
      case 'mail':
        return { ...link, title: t('writeTo', { text: link.text }) };
      case 'phone':
        return { ...link, title: t('call', { text: link.text }) };
      case 'message':
        return { ...link, text: t('theMail'), title: t('openMessage') };
      case 'place':
        return { ...link, title: t('showPlace', { text: link.text }) };
      default:
        return { ...link, title: t('openPage', { text: link.href }) };
    }
  });
}

/** The ways to reach a contact: every number, mail address, postal address and page. */
export function personChips(person: Person): Chip[] {
  const named = (value: string) => `${person.name} (${value})`;
  return [
    ...person.phones.map(({ value }) => ({
      kind: 'phone' as const,
      href: phoneLink(value),
      text: value,
      title: t('call', { text: named(value) }),
    })),
    ...person.emails.map(({ value }) => ({
      kind: 'mail' as const,
      href: mailLink(value),
      text: value,
      title: t('writeTo', { text: named(value) }),
    })),
    ...person.addresses.map((value) => ({
      kind: 'place' as const,
      href: placeLink(value),
      text: value,
      title: t('showPlace', { text: value }),
    })),
    ...person.urls.map((value) => ({
      kind: 'web' as const,
      href: value,
      text: value.replace(/^https?:\/\/(www\.)?/, ''),
      title: t('openPage', { text: value }),
    })),
  ];
}

/** Of the ways to reach a contact, the first of each kind: what fits on a card. */
export function firstOfEach(chips: Chip[]): Chip[] {
  return chips.filter(
    (chip, index) => chips.findIndex((other) => other.kind === chip.kind) === index,
  );
}
