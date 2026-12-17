import type { HomeMiniBoxId } from "../../services/types";

/** The cards the Home mini-box can show, in tab order. */
export const HOME_MINI_BOX_IDS: readonly HomeMiniBoxId[] = [
  "calendar",
  "events",
  "weather",
  "battery",
];

/**
 * Runtime settings can be old or hand-edited, so never trust the stored value.
 * Anything unknown is treated as Calendar, which is also the legacy default.
 */
export function normalizeHomeMiniBox(value: unknown): HomeMiniBoxId {
  if (value === "events" || value === "weather" || value === "battery") return value;
  return "calendar";
}

/**
 * Selection state owned by the component that survives tab changes (Notch).
 * `initialized` makes the async settings load idempotent; `userSelected`
 * records that a click happened before settings resolved.
 */
export type MiniBoxSelection = {
  active: HomeMiniBoxId;
  initialized: boolean;
  userSelected: boolean;
};

export const initialMiniBoxSelection: MiniBoxSelection = {
  active: "calendar",
  initialized: false,
  userSelected: false,
};

/** A click immediately owns the selection, even before settings finish loading. */
export function selectMiniBox(state: MiniBoxSelection, id: HomeMiniBoxId): MiniBoxSelection {
  return { active: id, initialized: true, userSelected: true };
}

/**
 * Apply the saved startup preference exactly once. A late settings response or
 * a preference change during the session must never replace the current card.
 */
export function applyStartupMiniBox(
  state: MiniBoxSelection,
  saved: unknown,
): MiniBoxSelection {
  if (state.initialized) return state;
  return {
    active: normalizeHomeMiniBox(saved),
    initialized: true,
    userSelected: false,
  };
}
