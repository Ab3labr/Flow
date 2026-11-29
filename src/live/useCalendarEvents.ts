import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { eventsForToday } from "../services/calendarFormat.ts";
import { calendarReadService } from "../services/index.ts";
import type {
  CalendarEventView,
  CalendarReminder,
  CalendarService,
  CalendarSnapshot,
} from "../services/index.ts";

/**
 * Single React read model for Calendar. The service is the only source of
 * canonical state; this hook never mutates events locally.
 */
export function useCalendarEvents(service: CalendarService = calendarReadService): {
  snapshot: CalendarSnapshot | null;
  events: CalendarEventView[];
  nextEvent: CalendarEventView | null;
  refresh: () => Promise<void>;
} {
  const [snapshot, setSnapshot] = useState<CalendarSnapshot | null>(null);

  useEffect(() => {
    let active = true;
    const unsubscribe = service.subscribe((next) => {
      if (active) setSnapshot(next);
    });
    void service.getState().then((initial) => {
      if (active) setSnapshot(initial);
    });
    return () => {
      active = false;
      unsubscribe();
    };
  }, [service]);

  const refresh = useCallback(async () => {
    await service.refresh();
  }, [service]);

  const events = useMemo(
    () => (snapshot ? eventsForToday(snapshot.events) : []),
    [snapshot],
  );

  return {
    snapshot,
    events,
    nextEvent: snapshot?.nextEvent ?? null,
    refresh,
  };
}

/**
 * Rust emits reminders on a 30 s cycle and clears with `null`. Only an
 * emission received while the compact bar is enabled may surface; disabling
 * the bar clears the current reminder so it cannot replay when re-enabled.
 */
export function useCalendarReminder(
  compactBar: boolean,
  service: Pick<CalendarService, "subscribeReminder"> = calendarReadService,
): CalendarReminder | null {
  const [reminder, setReminder] = useState<CalendarReminder | null>(null);
  const compactBarRef = useRef(compactBar);
  compactBarRef.current = compactBar;

  useEffect(
    () =>
      service.subscribeReminder((next) => {
        if (!next || !compactBarRef.current) {
          setReminder(null);
          return;
        }
        setReminder(next);
      }),
    [service],
  );

  useEffect(() => {
    if (!compactBar) setReminder(null);
  }, [compactBar]);

  return reminder;
}
