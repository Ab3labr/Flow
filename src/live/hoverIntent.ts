/**
 * Hover intent for the open panel.
 *
 * Native window resizes can make the webview emit a pointerleave even though
 * the cursor is still over the panel, which used to start a 400 ms close and
 * then re-open as the shell changed under the pointer. The leave is scheduled
 * as before, but it only closes the panel when the pointer really ended up
 * outside the settled panel rect.
 */
export const HOVER_LEAVE_GRACE_MS = 400;

export type Point = { x: number; y: number };

export type Box = {
  left: number;
  top: number;
  right: number;
  bottom: number;
};

/** True when the point is inside the box, ignoring the 1 px boundary band. */
export function pointerInside(box: Box, point: Point, inset = 1): boolean {
  return (
    point.x > box.left + inset &&
    point.x < box.right - inset &&
    point.y > box.top + inset &&
    point.y < box.bottom - inset
  );
}
