// A due date between the API's three shapes and the form's two fields.
//
//   `YYYY-MM-DD`            a day
//   `YYYY-MM-DDTHH:MM:SSZ`  an instant, shown in this machine's time zone
//   `YYYY-MM-DDTHH:MM:SS`   a wall-clock time whose zone the server could not
//                           resolve; shown as written

export type DueFields = { date: string; time: string };

const pad = (n: number) => String(n).padStart(2, '0');
const day = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

/** The form fields for a due value; both empty for none. */
export function toFields(due: string | null): DueFields {
  if (!due) return { date: '', time: '' };
  if (due.length === 10) return { date: due, time: '' };
  if (due.endsWith('Z')) {
    const local = new Date(due);
    return { date: day(local), time: `${pad(local.getHours())}:${pad(local.getMinutes())}` };
  }
  return { date: due.slice(0, 10), time: due.slice(11, 16) };
}

/** The API value for the form fields: a day, an instant, or '' for none. */
export function fromFields({ date, time }: DueFields): string {
  if (!date) return '';
  if (!time) return date;
  return new Date(`${date}T${time}`).toISOString().replace(/\.\d+Z$/, 'Z');
}

export type DueLabel = { text: string; state: 'overdue' | 'today' | 'later' };

/** What a card shows for its due date, relative to `now`. */
export function label(due: string | null, now: Date, locale?: string): DueLabel | null {
  if (!due) return null;
  const { date, time } = toFields(due);
  const today = day(now);
  const [y, m, d] = date.split('-').map(Number) as [number, number, number];
  const at = new Date(y, m - 1, d);
  const sameYear = y === now.getFullYear();
  let text = new Intl.DateTimeFormat(locale, {
    weekday: 'short',
    day: 'numeric',
    month: 'short',
    year: sameYear ? undefined : 'numeric',
  }).format(at);
  if (time) text += `, ${time}`;
  const passed =
    date < today ||
    (date === today && time !== '' && fromFields({ date, time }) < now.toISOString());
  return { text, state: passed ? 'overdue' : date === today ? 'today' : 'later' };
}
