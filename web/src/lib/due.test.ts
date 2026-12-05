import { describe, expect, it } from 'vitest';
import { fromFields, label, toFields } from './due';

describe('due dates between the API and the form', () => {
  it('keeps a day a day', () => {
    expect(toFields('2026-12-10')).toEqual({ date: '2026-12-10', time: '' });
    expect(fromFields({ date: '2026-12-10', time: '' })).toBe('2026-12-10');
    expect(fromFields({ date: '', time: '09:00' })).toBe('');
    expect(toFields(null)).toEqual({ date: '', time: '' });
  });

  it('round-trips an instant through the local fields', () => {
    const instant = '2026-12-10T08:00:00Z';
    expect(fromFields(toFields(instant))).toBe(instant);
  });

  it('shows a time without a zone as written', () => {
    expect(toFields('2026-12-10T09:30:00')).toEqual({ date: '2026-12-10', time: '09:30' });
  });
});

describe('the due label on a card', () => {
  const now = new Date(2026, 11, 10, 12, 0);

  it('tells overdue, today and later apart', () => {
    expect(label('2026-12-09', now, 'en-GB')?.state).toBe('overdue');
    expect(label('2026-12-10', now, 'en-GB')?.state).toBe('today');
    expect(label('2026-12-11', now, 'en-GB')?.state).toBe('later');
    expect(label(null, now)).toBeNull();
  });

  it('counts a time earlier today as overdue', () => {
    const morning = fromFields({ date: '2026-12-10', time: '09:00' });
    const evening = fromFields({ date: '2026-12-10', time: '18:00' });
    expect(label(morning, now, 'en-GB')?.state).toBe('overdue');
    expect(label(evening, now, 'en-GB')?.state).toBe('today');
  });

  it('names the year only when it is another one', () => {
    // The exact punctuation is the ICU release's; the year is ours.
    expect(label('2026-12-24', now, 'en-GB')?.text).not.toContain('2026');
    expect(label('2027-01-05', now, 'en-GB')?.text).toContain('2027');
  });
});
