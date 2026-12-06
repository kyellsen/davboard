// What a card shows of its appointments: which one, and when.
//
// An appointment's start and end come in the shapes of a due date (due.ts):
// a day for whole days, an instant shown in this machine's time zone, or a
// wall-clock time whose zone the server could not resolve.

import type { Appointment } from './api';
import { fromFields, toFields } from './due';

/** The moment an appointment is over, to compare with now; a day lasts until its end. */
function over(event: Appointment): string {
  const { date, time } = toFields(event.end ?? event.start);
  return time ? fromFields({ date, time }) : `${date}T23:59:59Z`;
}

/** The appointment a card shows: the next one that is not over, else the last one. */
export function current(events: Appointment[], now: Date): Appointment | null {
  const at = now.toISOString();
  return events.find((event) => over(event) >= at) ?? events.at(-1) ?? null;
}

export type EventLabel = { text: string; state: 'past' | 'today' | 'later' };

/** When an appointment is, as a card says it: `Thu 10 Dec, 09:00–11:30`. */
export function label(event: Appointment, now: Date, locale?: string): EventLabel {
  const start = toFields(event.start);
  const end = toFields(event.end);
  const day = (date: string) => {
    const [year, month, dayOf] = date.split('-').map(Number) as [number, number, number];
    return new Intl.DateTimeFormat(locale, {
      weekday: 'short',
      day: 'numeric',
      month: 'short',
      year: year === now.getFullYear() ? undefined : 'numeric',
    }).format(new Date(year, month - 1, dayOf));
  };
  let text = day(start.date);
  if (start.time) {
    text += `, ${start.time}`;
    if (end.time && end.date === start.date) text += `–${end.time}`;
    else if (end.date && end.date !== start.date) text += ` – ${day(end.date)}, ${end.time}`;
  } else if (end.date && end.date !== start.date) {
    text += ` – ${day(end.date)}`;
  }
  const pad = (n: number) => String(n).padStart(2, '0');
  const today = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
  const last = end.date || start.date;
  const state =
    over(event) < now.toISOString()
      ? 'past'
      : start.date <= today && today <= last
        ? 'today'
        : 'later';
  return { text, state };
}
