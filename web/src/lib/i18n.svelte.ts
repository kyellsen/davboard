// The page's language as reactive state: a text read through `t` in a
// template follows a switch of language by itself.

import { ApiError } from './api';
import { fill, pickLang, type Lang } from './lang';
import { messages, type Messages } from './messages';

const KEY = 'davboard.lang';

function stored(): string | null {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null; // a browser without storage follows its own language
  }
}

let lang = $state<Lang>(pickLang(stored(), navigator.languages));

function apply() {
  document.documentElement.lang = lang;
}
apply();

export const language = {
  get current(): Lang {
    return lang;
  },
  /** Switches to the other language and keeps the pick in this browser. */
  toggle() {
    lang = lang === 'de' ? 'en' : 'de';
    try {
      localStorage.setItem(KEY, lang);
    } catch {
      // Without storage the switch lasts until the page is reloaded.
    }
    apply();
  },
};

/** The text for `key` in the page's language, with `values` in its places. */
export function t(key: keyof Messages, values?: Record<string, string | number>): string {
  return fill(messages[lang][key], values);
}

/** A failure in plain words, with what to do next. */
export function explain(error: unknown): string {
  const known = error instanceof ApiError ? error : new ApiError('server', String(error));
  switch (known.kind) {
    case 'conflict':
      return t('errConflict');
    case 'network':
      return t('errNetwork');
    case 'forbidden':
      return t('errForbidden');
    case 'setup':
      return t('errSetup');
    case 'keyring':
      return t('keyringLead');
    case 'repeating':
      return t('errRepeating');
    case 'changed_dates':
      return t('errChangedDates');
    case 'read_only':
      return t('readOnly');
    case 'denied':
      return t('errDenied');
    case 'invalid':
      return t('errInvalid', { detail: known.message });
    default:
      return t('errServer', { detail: known.message });
  }
}
