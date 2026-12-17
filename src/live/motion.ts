/**
 * One easing/curve per kind of motion. Native window geometry is owned by
 * Rust/`windowTransition`; React Motion only animates the visible shell and
 * the content inside it, so related changes share the same curve.
 *
 * The transition objects are module constants: clock/media state updates
 * re-render the notch several times per second, and returning a fresh spring
 * or tween every render makes Motion diff a new animation config each time.
 * Reusing one frozen object keeps those repeated renders out of the animation
 * setup.
 */
export const CONTENT_EASE: [number, number, number, number] = [0.22, 1, 0.36, 1];

/**
 * Shell size/radii. A deterministic ease-out (no spring overshoot) keeps the
 * React resize and the native-window settle in sync, so open↔open morphs never
 * bounce past the target and then get recentered by the settle.
 */
export const SURFACE_TWEEN = { duration: 0.22, ease: CONTENT_EASE } as const;

const CONTENT_TWEEN = { duration: 0.18, ease: CONTENT_EASE } as const;
const MINI_BOX_TWEEN = { duration: 0.16, ease: CONTENT_EASE } as const;
const REDUCED_TWEEN = { duration: 0.15 } as const;
const REDUCED_MINI_BOX_TWEEN = { duration: 0.12 } as const;

/** Visible content (tab crossfade, panel reveal). */
export function contentTransition(reducedMotion: boolean | null) {
  return reducedMotion ? REDUCED_TWEEN : CONTENT_TWEEN;
}

/** Mini-box card switch: overlapping enter/exit, never a blank pause. */
export function miniBoxTransition(reducedMotion: boolean | null) {
  return reducedMotion ? REDUCED_MINI_BOX_TWEEN : MINI_BOX_TWEEN;
}

/** Reduced motion keeps the same end state, only without animation physics. */
export function surfaceTransition(reducedMotion: boolean | null) {
  return reducedMotion ? REDUCED_TWEEN : SURFACE_TWEEN;
}
