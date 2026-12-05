import { describe, expect, it } from 'vitest';
import { flip, resolve } from './theme';

describe('resolve', () => {
  it('follows the system without a pick, and with a value it does not know', () => {
    expect(resolve(null, 'dark')).toBe('dark');
    expect(resolve('blue', 'light')).toBe('light');
  });

  it('shows the pick against the system', () => {
    expect(resolve('light', 'dark')).toBe('light');
  });
});

describe('flip', () => {
  it('keeps a pick that differs from the system', () => {
    expect(flip('light', 'light')).toEqual({ theme: 'dark', store: 'dark' });
  });

  it('keeps nothing once the board is back on the system’s look', () => {
    expect(flip('dark', 'light')).toEqual({ theme: 'light', store: null });
  });
});
