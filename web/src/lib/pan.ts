// Moving a board that is wider than the window: how fast it scrolls under a
// card held near its edge, and whether a turn of the wheel moves it sideways.

/** How near an edge (px) a held card starts the board scrolling. */
export const EDGE = 110;
/** The step per frame (px) at the very edge. */
export const TOP_STEP = 12;

/**
 * The scroll step for a pointer at `x` over a board from `left` to `right`:
 * nothing in the middle, faster the nearer the edge, negative to the left.
 * The drag library scrolls too, in the last 30 px; this starts earlier, so a
 * card need not be pushed against the window's edge.
 */
export function edgeStep(x: number, left: number, right: number): number {
  const fromLeft = Math.max(0, x - left);
  const fromRight = Math.max(0, right - x);
  if (fromLeft < EDGE && fromLeft <= fromRight) return -TOP_STEP * (1 - fromLeft / EDGE);
  if (fromRight < EDGE) return TOP_STEP * (1 - fromRight / EDGE);
  return 0;
}

/** What a wheel event says, as far as panning cares. */
export type Turn = {
  deltaX: number;
  deltaY: number;
  /** 0: pixels, 1: lines, 2: pages. */
  deltaMode: number;
  /** Shift, Ctrl or Meta is held: the browser has its own meaning for that. */
  modified: boolean;
  /** The pointer is over a stack of cards that scrolls up and down itself. */
  overScrollingStack: boolean;
};

/**
 * How far (px) a turn of the wheel moves the board sideways; 0 leaves the
 * event to the browser. An up-down turn pans the board where nothing under
 * the pointer could scroll up or down — a mouse has no sideways wheel.
 */
export function wheelPan(turn: Turn): number {
  if (turn.modified || turn.deltaX !== 0 || turn.overScrollingStack) return 0;
  const unit = turn.deltaMode === 1 ? 32 : turn.deltaMode === 2 ? 320 : 1;
  return turn.deltaY * unit;
}
