import { describe, expect, it } from 'vitest';
import type { Appointment } from './api';
import { current, label } from './events';

const event = (start: string, end: string | null = null): Appointment => ({
  href: `/${start}.ics`,
  etag: '"1"',
  uid: start,
  title: 'Besichtigung',
  start,
  end,
  location: '',
  task: 'task-1',
});

// Wall-clock times keep the test independent of the machine's time zone.
const now = new Date(2026, 11, 10, 12, 0);

describe('the appointment a card shows', () => {
  const morning = event('2026-12-10T09:00:00', '2026-12-10T10:00:00');
  const afternoon = event('2026-12-10T15:00:00', '2026-12-10T16:00:00');
  const nextWeek = event('2026-12-17');

  it('is the next one that is not over', () => {
    expect(current([morning, afternoon, nextWeek], now)).toBe(afternoon);
  });

  it('is the last one when all are over, and none without any', () => {
    expect(current([morning], now)).toBe(morning);
    expect(current([], now)).toBeNull();
  });

  it('counts a whole day until its end', () => {
    expect(current([event('2026-12-10'), nextWeek], now)?.start).toBe('2026-12-10');
  });
});

describe('when an appointment is', () => {
  it('names day and hours', () => {
    const shown = label(event('2026-12-11T09:00:00', '2026-12-11T11:30:00'), now, 'en-GB');
    expect(shown).toEqual({ text: 'Fri 11 Dec, 09:00–11:30', state: 'later' });
  });

  it('names the days of one that lasts several', () => {
    expect(label(event('2026-12-30', '2027-01-02'), now, 'en-GB').text).toBe(
      'Wed 30 Dec – Sat, 2 Jan 2027',
    );
    expect(label(event('2026-12-12'), now, 'en-GB').text).toBe('Sat 12 Dec');
  });

  it('knows today from what is over', () => {
    expect(label(event('2026-12-10T15:00:00', '2026-12-10T16:00:00'), now).state).toBe('today');
    expect(label(event('2026-12-10T09:00:00', '2026-12-10T10:00:00'), now).state).toBe('past');
    expect(label(event('2026-12-09', '2026-12-11'), now).state).toBe('today');
    expect(label(event('2026-12-08'), now).state).toBe('past');
  });
});
