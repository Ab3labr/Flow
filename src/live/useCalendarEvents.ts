import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { eventsForToday, upcomingEvents } from "../services/calendarFormat.ts";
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
  /** Today's events, which is what the Calendar tab shows. */
  events: CalendarEventView[];
  /** Everything from now onward, which is what Home's Events card shows. */
  upcoming: CalendarEventView[];
  nextEvent: CalendarEventView | null;
  error: string | null;
  refresh: () => Promise<void>;
} {
  const [snapshot, setSnapshot] = useState<CalendarSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [nowMs, setNowMs] = useState(() => Date.now());

  useEffect(() => {
    const id = window.setInterval(() => setNowMs(Date.now()), 60_000);
    return () => window.clearInterval(id);
  }, []);

  useEffect(() => {
    let active = true;
    const unsubscribe = service.subscribe((next) => {
      if (active) {
        setSnapshot(next);
        setError(null);
        setNowMs(Date.now());
      }
    });
    void service
      .getState()
      .then((initial) => {
        if (active) {
          setSnapshot(initial);
          setError(null);
          setNowMs(Date.now());
        }
      })
      .catch(() => {
        // Fixed copy only: a rejected command may carry local paths.
        if (active) setError("Calendar unavailable");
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
    () => (snapshot ? eventsForToday(snapshot.events, nowMs) : []),
    [snapshot, nowMs],
  );

  const upcoming = useMemo(
    () => (snapshot ? upcomingEvents(snapshot.events, nowMs) : []),
    [snapshot, nowMs],
  );

  return {
    snapshot,
    events,
    upcoming,
    nextEvent: upcoming[0] ?? null,
    error,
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
