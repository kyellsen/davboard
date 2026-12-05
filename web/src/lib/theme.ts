/**
 * Light or dark: the system's choice, or the one picked here.
 *
 * The pick is kept in this browser's localStorage and only while it differs
 * from the system's, so a board switched back follows the system again. The
 * colours themselves are `light-dark()` values in app.css; this only sets
 * which side `color-scheme` allows.
 */

export type Theme = 'light' | 'dark';

const KEY = 'davboard.theme';

/** What is shown: a valid stored pick, otherwise the system's. */
export function resolve(stored: string | null, system: Theme): Theme {
  return stored === 'light' || stored === 'dark' ? stored : system;
}

/** The other look, and what to keep for it: nothing where the system agrees. */
export function flip(shown: Theme, system: Theme): { theme: Theme; store: Theme | null } {
  const theme: Theme = shown === 'dark' ? 'light' : 'dark';
  return { theme, store: theme === system ? null : theme };
}

function system(): Theme {
  return matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
}

function stored(): string | null {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null; // a browser without storage follows the system
  }
}

/** Applies the stored pick, or the system's look, and returns what is shown. */
export function applyTheme(): Theme {
  const pick = stored();
  const theme = resolve(pick, system());
  document.documentElement.style.colorScheme = pick === theme ? theme : '';
  return theme;
}

/** Switches to the other look and returns it. */
export function toggleTheme(): Theme {
  const { theme, store } = flip(resolve(stored(), system()), system());
  try {
    if (store) localStorage.setItem(KEY, store);
    else localStorage.removeItem(KEY);
  } catch {
    // Without storage the switch lasts until the page is reloaded.
  }
  // Set even where nothing is stored: without storage the pick must still show.
  document.documentElement.style.colorScheme = theme;
  return theme;
}
