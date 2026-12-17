import { X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import type { CalendarEventView, LocalEventDraft } from "../services";
import { PressButton } from "./TopBar";

function pad(value: number): string {
  return String(value).padStart(2, "0");
}

function localInput(ms: number): string {
  const date = new Date(ms);
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function dateInput(ms: number): string {
  const date = new Date(ms);
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

function utcMidnight(value: string): number | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
  if (!match) return null;
  const [, year, month, day] = match;
  return Date.UTC(Number(year), Number(month) - 1, Number(day));
}

function defaultStart(): string {
  const now = new Date();
  const start = new Date(now);
  start.setHours(9, 0, 0, 0);
  if (start.getTime() <= now.getTime()) start.setDate(start.getDate() + 1);
  return localInput(start.getTime());
}

function initialValues(event: CalendarEventView | null) {
  if (!event) {
    const start = defaultStart();
    return {
      title: "",
      allDay: false,
      start,
      end: localInput(new Date(start).getTime() + 30 * 60_000),
      description: "",
      location: "",
    };
  }
  if (event.allDay) {
    const inclusiveEnd = new Date(event.endsAt);
    inclusiveEnd.setDate(inclusiveEnd.getDate() - 1);
    return {
      title: event.title,
      allDay: true,
      start: dateInput(event.startsAt),
      end: dateInput(inclusiveEnd.getTime()),
      description: event.detail,
      location: event.location ?? "",
    };
  }
  return {
    title: event.title,
    allDay: false,
    start: localInput(event.startsAt),
    end: localInput(event.endsAt),
    description: event.detail,
    location: event.location ?? "",
  };
}

/** Fixed copy only: a rejected command may carry a local path. */
export const SAVE_EVENT_ERROR = "Couldn't save event. Try again.";
export const DELETE_EVENT_ERROR = "Couldn't delete event. Try again.";

export function CalendarEventEditor({
  open,
  event,
  onClose,
  onSave,
  onDelete,
}: {
  open: boolean;
  event: CalendarEventView | null;
  onClose: () => void;
  onSave: (id: string | null, draft: LocalEventDraft) => Promise<void> | void;
  onDelete: (event: CalendarEventView) => Promise<void> | void;
}) {
  const [title, setTitle] = useState("");
  const [allDay, setAllDay] = useState(false);
  const [start, setStart] = useState("");
  const [end, setEnd] = useState("");
  const [description, setDescription] = useState("");
  const [location, setLocation] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState<"save" | "delete" | null>(null);

  useEffect(() => {
    if (!open) return;
    const values = initialValues(event);
    setTitle(values.title);
    setAllDay(values.allDay);
    setStart(values.start);
    setEnd(values.end);
    setDescription(values.description);
    setLocation(values.location);
    setError(null);
    setPending(null);
  }, [open, event]);

  const save = async () => {
    if (pending) return;
    if (!title.trim()) {
      setError("Add a title");
      return;
    }
    const startMs = allDay ? utcMidnight(start) : new Date(start).getTime();
    const endMs = allDay
      ? (utcMidnight(end) ?? Number.NaN) + 86_400_000
      : new Date(end).getTime();
    if (startMs == null || !Number.isFinite(startMs) || !Number.isFinite(endMs)) {
      setError("Check the times");
      return;
    }
    if (endMs <= startMs) {
      setError("End must be after start");
      return;
    }
    setError(null);
    setPending("save");
    try {
      await onSave(event?.id ?? null, {
        title: title.trim(),
        startMs,
        endMs,
        allDay,
        description: description.trim() || null,
        location: location.trim() || null,
      });
      onClose();
    } catch {
      // The backend rejected the write: keep the form open with the typed values.
      setError(SAVE_EVENT_ERROR);
    } finally {
      setPending(null);
    }
  };

  const remove = async () => {
    if (!event || pending) return;
    setError(null);
    setPending("delete");
    try {
      await onDelete(event);
      onClose();
    } catch {
      setError(DELETE_EVENT_ERROR);
    } finally {
      setPending(null);
    }
  };

  const inputClass =
    "h-7 w-full rounded-lg border border-white/10 bg-[#1c1c1c] px-2 text-[11px] text-white outline-none focus-visible:ring-2 focus-visible:ring-white/70";

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          initial={{ opacity: 0, y: 8, filter: "blur(5px)" }}
          animate={{ opacity: 1, y: 0, filter: "blur(0px)" }}
          exit={{ opacity: 0, y: 6, filter: "blur(5px)" }}
          className="absolute inset-0 z-40 flex flex-col overflow-hidden rounded-[14px] border border-[#1f1f1f] bg-[#121212] p-3"
        >
          <div className="flex h-6 shrink-0 items-center justify-between">
            <p className="text-[13px] font-semibold text-white">
              {event ? "Edit event" : "Add event"}
            </p>
            <PressButton
              aria-label="Close editor"
              onClick={onClose}
              className="grid h-6 w-6 place-items-center rounded-full text-white/45 hover:bg-white/[0.06] hover:text-white"
            >
              <X className="h-3.5 w-3.5" />
            </PressButton>
          </div>
          <div className="notch-scroll mt-1 min-h-0 flex-1 space-y-1.5 overflow-y-auto pr-0.5">
            <input
              aria-label="Title"
              value={title}
              onChange={(change) => setTitle(change.target.value)}
              placeholder="Event title"
              className={inputClass}
            />
            <div className="flex items-center justify-between">
              <span className="text-[11px] text-white/45">All day</span>
              <button
                type="button"
                aria-label="All day"
                aria-pressed={allDay}
                onClick={() => setAllDay((value) => !value)}
                className={`h-5 w-9 rounded-full transition-colors ${allDay ? "bg-white" : "bg-[#2a2a2a]"}`}
              >
                <span
                  className={`block h-3.5 w-3.5 rounded-full ${allDay ? "ml-[19px] bg-black" : "ml-[3px] bg-white/55"}`}
                />
              </button>
            </div>
            <div className="flex gap-1.5">
              <input
                aria-label="Start"
                type={allDay ? "date" : "datetime-local"}
                value={start}
                onChange={(change) => setStart(change.target.value)}
                className={inputClass}
              />
              <input
                aria-label="End"
                type={allDay ? "date" : "datetime-local"}
                value={end}
                onChange={(change) => setEnd(change.target.value)}
                className={inputClass}
              />
            </div>
            <input
              aria-label="Description"
              value={description}
              onChange={(change) => setDescription(change.target.value)}
              placeholder="Description"
              className={inputClass}
            />
            <input
              aria-label="Location"
              value={location}
              onChange={(change) => setLocation(change.target.value)}
              placeholder="Location or meeting link"
              className={inputClass}
            />
            {error && (
              <p role="alert" className="text-[10px] leading-3 text-[#ff453a]">
                {error}
              </p>
            )}
          </div>
          <div className="flex shrink-0 items-center justify-end gap-2 pt-1">
            {event && (
              <PressButton
                onClick={() => void remove()}
                disabled={pending != null}
                className="h-7 rounded-full px-3 text-[11px] text-[#ff453a] hover:bg-white/[0.06] disabled:opacity-50"
              >
                {pending === "delete" ? "Deleting…" : "Delete"}
              </PressButton>
            )}
            <PressButton
              onClick={onClose}
              disabled={pending != null}
              className="h-7 rounded-full px-3 text-[11px] text-white/55 hover:bg-white/[0.06] disabled:opacity-50"
            >
              Cancel
            </PressButton>
            <PressButton
              onClick={() => void save()}
              disabled={pending != null}
              className="h-7 rounded-full bg-white px-4 text-[11px] font-semibold text-black hover:bg-white/85 disabled:opacity-60"
            >
              {pending === "save" ? "Saving…" : "Save"}
            </PressButton>
          </div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
