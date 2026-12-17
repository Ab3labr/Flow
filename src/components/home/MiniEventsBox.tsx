import { Plus } from "lucide-react";
import {
  eventDateHeading,
  formatEventTime,
  hasJoinableMeeting,
  sameLocalDay,
} from "../../services/calendarFormat";
import type { CalendarEventView } from "../../services/types";
import { JoinButton } from "../EventCard";
import { PressButton } from "../TopBar";

export function MiniEventsBox({
  events,
  loading = false,
  error = null,
  notice = null,
  onAdd,
  onJoin,
  onEdit,
}: {
  events: CalendarEventView[];
  loading?: boolean;
  error?: string | null;
  notice?: { kind: "success" | "error"; text: string } | null;
  onAdd: () => void;
  onJoin: (event: CalendarEventView) => void;
  onEdit: (event: CalendarEventView) => void;
}) {
  const nextEvent = events[0] ?? null;
  const secondEvent = events[1] ?? null;
  const eventCount = events.length;
  // The card's period is "from now onward"; the heading names the next event's
  // local day so a future event is never presented as today's.
  const heading = eventDateHeading(nextEvent);
  const secondWhen =
    secondEvent == null
      ? ""
      : nextEvent && sameLocalDay(secondEvent.startsAt, nextEvent.startsAt)
        ? formatEventTime(secondEvent)
        : eventDateHeading(secondEvent);

  return (
    <div className="flex h-full w-full flex-col justify-between">
      <div className="flex h-5 items-center justify-between">
        <p className="text-[11px] font-bold tracking-[0.04em] text-[#ff453a]">{heading}</p>
        <PressButton
          type="button"
          aria-label="Add event"
          title="Add event"
          onClick={onAdd}
          className="grid h-5 w-5 place-items-center rounded-full bg-[#1c1c1c] text-white/70 hover:bg-white/15 hover:text-white"
        >
          <Plus className="h-3 w-3" />
        </PressButton>
      </div>

      <p
        className={`truncate text-[13px] font-semibold leading-[18px] ${
          notice?.kind === "error"
            ? "text-[#ff453a]"
            : notice?.kind === "success"
              ? "text-[#30d158]"
              : "text-white"
        }`}
        title={notice?.text}
      >
        {notice
          ? notice.text
          : error
            ? error
            : loading
              ? "Loading…"
              : `${eventCount} upcoming`}
      </p>

      <div
        role={nextEvent?.isEditable ? "button" : undefined}
        tabIndex={nextEvent?.isEditable ? 0 : undefined}
        aria-label={nextEvent?.isEditable ? `Edit ${nextEvent.title}` : undefined}
        onClick={nextEvent?.isEditable ? () => onEdit(nextEvent) : undefined}
        onKeyDown={
          nextEvent?.isEditable
            ? (key) => {
                if (key.key === "Enter" || key.key === " ") {
                  key.preventDefault();
                  onEdit(nextEvent);
                }
              }
            : undefined
        }
        className="relative h-[56px] rounded-[9px] bg-[#1a1a1a] px-2 py-2 text-left outline-none focus-visible:ring-2 focus-visible:ring-white/70"
        title={error ?? undefined}
      >
        {error ? (
          <p className="grid h-full place-items-center px-1 text-center text-[10px] leading-3 text-white/45">
            {error}
          </p>
        ) : nextEvent ? (
          <>
            <span
              className="absolute bottom-1.5 left-0 top-1.5 w-[3px] rounded-full"
              style={{ backgroundColor: nextEvent.color || "#bf5af2" }}
            />
            <div className="flex h-6 items-center gap-1.5 pl-1">
              <p className="min-w-0 flex-1 truncate text-[11px] font-medium text-white">
                {nextEvent.title}
              </p>
              <p
                className="max-w-[52px] shrink-0 truncate text-[9px] text-white/45"
                title={formatEventTime(nextEvent)}
              >
                {nextEvent.live ? "Live · " : ""}
                {formatEventTime(nextEvent)}
              </p>
              {hasJoinableMeeting(nextEvent) && (
                <JoinButton
                  live={nextEvent.live}
                  provider={nextEvent.meetingProvider}
                  compact
                  onClick={() => onJoin(nextEvent)}
                />
              )}
            </div>
            {secondEvent && (
              <div className="mt-0.5 flex h-3 items-center gap-1 pl-1 text-[9px] text-white/35">
                <span
                  className="h-1.5 w-1.5 shrink-0 rounded-full"
                  style={{ backgroundColor: secondEvent.color || "#bf5af2" }}
                />
                <p className="min-w-0 flex-1 truncate">{secondEvent.title}</p>
                <p className="shrink-0 truncate">{secondWhen}</p>
              </div>
            )}
          </>
        ) : (
          <p className="grid h-full place-items-center text-[11px] text-white/40">
            {loading ? "Syncing events…" : "Nothing planned"}
          </p>
        )}
      </div>
    </div>
  );
}
