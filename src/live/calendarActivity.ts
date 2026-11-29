import { CalendarDays } from "lucide-react";
import { createElement, type MouseEvent } from "react";
import { hasJoinableMeeting, meetingMark } from "../services/calendarFormat.ts";
import type { CalendarEventView, CalendarReminder } from "../services/types.ts";
import { LIVE_PRIORITIES } from "./priorities.ts";
import type { LiveActivity, LiveAction, LiveRenderContext } from "./types.ts";

function activityColor(activity: LiveActivity, color: string): string {
  return activity.accent || color;
}

/** Stable renderers keep `sameActivity` from republishing on every snapshot. */
function renderUpcoming({ activity, color }: LiveRenderContext) {
  const trailing =
    activity.trailing && typeof activity.trailing === "object" ? activity.trailing.value : "";
  const accent = activityColor(activity, color);
  return createElement(
    "div",
    { className: "flex min-w-0 w-full items-center gap-1.5" },
    createElement(
      "span",
      { className: "grid h-5 w-5 shrink-0 place-items-center rounded-[6px] bg-white/10" },
      createElement(CalendarDays, {
        className: "h-3 w-3",
        style: { color: accent },
        strokeWidth: 1.8,
      }),
    ),
    createElement(
      "span",
      { className: "min-w-0 flex-1 truncate text-[11px] font-medium text-white" },
      activity.label,
    ),
    trailing
      ? createElement(
          "span",
          { className: "shrink-0 text-[11px] text-white/50 tabular-nums" },
          trailing,
        )
      : null,
  );
}

function renderMeeting({ activity, color }: LiveRenderContext) {
  const accent = activityColor(activity, color);
  const join = activity.actions?.find((action) => action.id === "join");
  return createElement(
    "div",
    { className: "flex min-w-0 w-full items-center gap-1.5" },
    createElement(
      "span",
      { className: "grid h-5 w-5 shrink-0 place-items-center rounded-[6px] bg-white/10" },
      createElement(CalendarDays, {
        className: "h-3 w-3",
        style: { color: accent },
        strokeWidth: 1.8,
      }),
    ),
    createElement(
      "span",
      { className: "min-w-0 flex-1 truncate text-[11px] font-medium text-white" },
      activity.label,
    ),
    join
      ? createElement(
          "button",
          {
            type: "button",
            onClick: (click: MouseEvent<HTMLButtonElement>) => {
              click.stopPropagation();
              join.onClick();
            },
            className:
              "flex h-6 shrink-0 items-center gap-1 rounded-full bg-[#30d158] px-2 text-[11px] font-semibold text-black",
          },
          join.icon,
          createElement("span", null, "Join"),
        )
      : null,
  );
}

/** Persistent compact-bar slot for the next visible calendar event. */
export function buildCalendarActivity(nextEvent: CalendarEventView | null): LiveActivity | null {
  if (!nextEvent) return null;
  return {
    id: "calendar-upcoming",
    kind: "calendar",
    mode: "persistent",
    priority: LIVE_PRIORITIES.calendarUpcoming,
    accent: nextEvent.color,
    leading: { type: "icon", name: "meeting", color: nextEvent.color },
    label: nextEvent.title,
    trailing: { type: "text", value: nextEvent.time, color: nextEvent.color },
    hover: "expand",
    expandTab: "calendar",
    render: renderUpcoming,
  };
}

/**
 * Rust sends the five-minute candidate; the matching snapshot event supplies
 * the meeting action. A stale/unknown event never gets a Join button.
 */
export function buildReminderActivity(
  reminder: CalendarReminder | null,
  event: CalendarEventView | null,
  onJoin?: () => void,
): LiveActivity | null {
  if (!reminder) return null;
  let actions: LiveAction[] | undefined;
  if (event && hasJoinableMeeting(event) && onJoin) {
    const mark = meetingMark(event.meetingProvider) ?? "J";
    actions = [
      {
        id: "join",
        icon: createElement(
          "span",
          {
            className:
              "grid h-3 w-3 place-items-center rounded-full bg-black/15 text-[11px] font-bold leading-none",
          },
          mark,
        ),
        label: "Join meeting",
        onClick: onJoin,
      },
    ];
  }
  return {
    id: "meeting",
    kind: "meeting",
    mode: "transient",
    ttlMs: 6_000,
    priority: LIVE_PRIORITIES.meetingReminder,
    accent: "#30d158",
    leading: { type: "icon", name: "meeting" },
    label: `${reminder.title} in 5 min`,
    hover: "none",
    expandTab: "calendar",
    actions,
    render: renderMeeting,
  };
}
