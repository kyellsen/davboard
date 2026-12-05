// Which language the page speaks, and how a text takes its values. The texts
// themselves are in messages.ts; the reactive part is i18n.svelte.ts.

export type Lang = 'en' | 'de';

export const LANGS: Lang[] = ['en', 'de'];

/** A stored pick if it is valid, otherwise the first browser language the board speaks. */
export function pickLang(stored: string | null, preferred: readonly string[]): Lang {
  if (stored === 'en' || stored === 'de') return stored;
  for (const tag of preferred) {
    const base = tag.toLowerCase().split('-')[0];
    if (base === 'en' || base === 'de') return base;
  }
  return 'en';
}

/** Puts `values` into the `{name}` places of `text`; an unknown place stays as written. */
export function fill(text: string, values: Record<string, string | number> = {}): string {
  return text.replace(/\{(\w+)\}/g, (place, name: string) =>
    name in values ? String(values[name]) : place,
  );
}

/** Whether `name` can be a column: one word of at least two letters (stage.rs). */
export function isColumnName(name: string): boolean {
  return /^\p{L}{2,}$/u.test(name);
}
