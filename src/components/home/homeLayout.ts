import { PANEL_CHROME } from "../panelGeometry.ts";

/**
 * Approved Home geometry. Keep these values together so the panel height,
 * the content row and the mini-box can never drift apart again.
 *
 * Compact footprint (smaller than the 540x232 oversized pass, close to the
 * original 480x180 panel): 500px wide panel, 156px content row. The mini-box
 * still fits a 30px tab row, month heading, weekday row and six 14px date
 * rows at 10px type, while the whole notch stays ~8-9% smaller than before.
 */
export const HOME_PANEL_WIDTH = 500;

/** The row that holds the clock/media card and the mini-box. */
export const HOME_CONTENT_HEIGHT = 156;

/** Main card : mini-box. 500 - 20px padding - 8px gap = 472; 176 keeps ~63:37. */
export const MINI_BOX_WIDTH = 176;

/** Panel height = Home row + the shared chrome (top inset, TopBar, margin, bottom inset). */
export const HOME_PANEL_HEIGHT = HOME_CONTENT_HEIGHT + PANEL_CHROME;
