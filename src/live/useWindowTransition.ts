import { useCallback, useEffect, useRef, useState } from "react";
import { setUiMode } from "../services/uiService";
import { debugLog } from "../services/debugLog";
import {
  planWindow,
  retargetTransition,
  targetKey,
  type WindowTarget,
  type WindowTransition,
} from "./windowTransition";

/** Shell tween is 220ms (reduced 150ms); settle after it so Rust never resizes mid-morph. */
export const TRANSITION_SETTLE_MS = 220;
export const REDUCED_TRANSITION_SETTLE_MS = 140;

export function useWindowTransition(
  target: WindowTarget,
  pinned: boolean,
  reducedMotion: boolean,
): { transitioning: boolean; resend: () => void } {
  const [transition, setTransition] = useState<WindowTransition | null>(null);
  const settled = useRef<WindowTarget>(target);
  const rafSeen = useRef(false);
  const key = targetKey(target);

  // Start a morph on the first geometry change; retarget it if the user
  // reverses direction instead of jumping straight to the new window size.
  useEffect(() => {
    setTransition((current) => {
      if (!current) {
        if (key === targetKey(settled.current)) return current;
        return { from: settled.current, to: target };
      }
      return retargetTransition(current, target);
    });
  }, [key, target]);

  // Use the pending transition during this render so Rust never receives a
  // stable plan for a frame where the visual state is already changing.
  const effectiveTransition: WindowTransition | null =
    transition ??
    (key === targetKey(settled.current) ? null : { from: settled.current, to: target });
  const fromKey = effectiveTransition ? targetKey(effectiveTransition.from) : null;
  const toKey = effectiveTransition ? targetKey(effectiveTransition.to) : null;

  // A single final resize per morph: grow before expanding, shrink after.
  useEffect(() => {
    if (!transition) return;
    const id = window.setTimeout(
      () => {
        debugLog(
          `[morph] end ${toKey} visibility=${document.visibilityState} rafRunning=${rafSeen.current}`,
        );
        settled.current = transition.to;
        setTransition(null);
      },
      reducedMotion ? REDUCED_TRANSITION_SETTLE_MS : TRANSITION_SETTLE_MS,
    );
    return () => window.clearTimeout(id);
  }, [fromKey, toKey, reducedMotion, transition]);

  // A hidden WebView2 may pause rAF; logging both values makes that visible.
  useEffect(() => {
    if (!fromKey || !toKey) return;
    const startedAt = performance.now();
    rafSeen.current = false;
    debugLog(`[morph] start ${fromKey} -> ${toKey} visibility=${document.visibilityState}`);
    requestAnimationFrame(() => {
      rafSeen.current = true;
      debugLog(
        `[morph] rAF running +${Math.round(performance.now() - startedAt)}ms visibility=${document.visibilityState}`,
      );
    });
  }, [fromKey, toKey]);

  const plan = planWindow(effectiveTransition, target, pinned);
  const planRef = useRef(plan);
  useEffect(() => {
    planRef.current = plan;
  }, [
    plan.barHeight,
    plan.barWidth,
    plan.mode,
    plan.open,
    plan.panelHeight,
    plan.panelWidth,
    plan.pinned,
    plan.phase,
  ]);

  useEffect(() => {
    setUiMode(plan);
  }, [
    plan.barHeight,
    plan.barWidth,
    plan.mode,
    plan.open,
    plan.panelHeight,
    plan.panelWidth,
    plan.pinned,
    plan.phase,
  ]);

  // Re-sends the latest plan after the ui_ready handshake, bypassing dedupe.
  const resend = useCallback(() => {
    setUiMode(planRef.current, true);
  }, []);

  return { transitioning: effectiveTransition !== null, resend };
}
