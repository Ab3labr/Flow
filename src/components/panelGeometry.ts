/**
 * Vertical panel budget shared by every tab.
 *
 * Panel padding-top (10 px) + TopBar (26 px) + tab-content margin (6 px) +
 * the 10 px bottom inset that keeps tab content off the shell edge.
 *
 * A tab view's content height must be `panelHeight - PANEL_CHROME`; the Home
 * view previously used 42 px instead of 52 px, which is why its mini-box
 * landed exactly on the shell's bottom edge.
 */
export const PANEL_CHROME = 52;

/** Panel padding-top, used where a view needs the chrome split up. */
export const PANEL_TOP_INSET = 10;
/** TopBar height. */
export const TOP_BAR_HEIGHT = 26;
/** Gap between TopBar and the active tab view. */
export const TAB_CONTENT_MARGIN = 6;
/** Visible inset below the compact bar before the shadow bleed. */
export const PANEL_BOTTOM_INSET = 10;
