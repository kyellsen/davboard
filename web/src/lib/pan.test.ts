import { expect, test } from 'vitest';
import { EDGE, edgeStep, TOP_STEP, wheelPan, type Turn } from './pan';

test('a held card scrolls the board only near an edge, faster the nearer', () => {
  expect(edgeStep(500, 0, 1000)).toBe(0);
  expect(edgeStep(1000 - EDGE, 0, 1000)).toBe(0);
  expect(edgeStep(1000 - EDGE / 2, 0, 1000)).toBeCloseTo(TOP_STEP / 2);
  expect(edgeStep(1000, 0, 1000)).toBe(TOP_STEP);
  expect(edgeStep(EDGE / 2, 0, 1000)).toBeCloseTo(-TOP_STEP / 2);
  // Past the edge it stays at full speed, in the same direction.
  expect(edgeStep(1040, 0, 1000)).toBe(TOP_STEP);
  expect(edgeStep(-5, 0, 1000)).toBe(-TOP_STEP);
});

test('the wheel pans the board where nothing scrolls up and down', () => {
  const turn: Turn = {
    deltaX: 0,
    deltaY: 100,
    deltaMode: 0,
    modified: false,
    overScrollingStack: false,
  };
  expect(wheelPan(turn)).toBe(100);
  expect(wheelPan({ ...turn, deltaMode: 1, deltaY: -3 })).toBe(-96);
  expect(wheelPan({ ...turn, overScrollingStack: true })).toBe(0);
  expect(wheelPan({ ...turn, modified: true })).toBe(0);
  // A sideways turn is the browser's own.
  expect(wheelPan({ ...turn, deltaX: 20 })).toBe(0);
});
