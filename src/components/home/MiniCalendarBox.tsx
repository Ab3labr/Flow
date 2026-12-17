import { CALENDAR_WEEKDAYS, buildMonthGrid, padMonthGrid } from "./calendarGrid";

/**
 * Reference-style month calendar: one coral month heading, one weekday row and
 * a fixed six-row date grid. The grid shares the available height equally, so
 * every month (including five-week months padded with blanks) keeps the same
 * row rhythm and the card never changes size.
 */
export function MiniCalendarBox({ now = new Date() }: { now?: Date }) {
  const year = now.getFullYear();
  const month = now.getMonth();
  const today = now.getDate();

  const cells = padMonthGrid(buildMonthGrid(year, month));
  const monthLabel = now.toLocaleDateString([], { month: "long" }).toLocaleUpperCase();
  const monthValue = `${year}-${String(month + 1).padStart(2, "0")}`;

  return (
    <div className="flex h-full w-full flex-col">
      <time
        dateTime={monthValue}
        className="block text-[10px] font-bold leading-3 tracking-[0.16em] text-[#ff453a]"
      >
        {monthLabel}
      </time>

      <div className="mt-2 grid shrink-0 grid-cols-7 text-center" aria-hidden="true">
        {CALENDAR_WEEKDAYS.map((day, index) => (
          <span
            key={`${day}-${index}`}
            className="grid place-items-center text-[9px] font-medium leading-3 text-white/52"
          >
            {day}
          </span>
        ))}
      </div>

      <div
        className="mt-1 grid min-h-0 flex-1 grid-cols-7 grid-rows-6 text-center tabular-nums"
        role="group"
        aria-label={`${monthLabel} ${year}`}
      >
        {cells.map((day, index) => {
          if (day == null) {
            return <span key={index} aria-hidden="true" className="min-h-0 min-w-0" />;
          }
          const isToday = day === today;
          return (
            <span key={index} className="grid min-h-0 min-w-0 place-items-center">
              <span
                aria-current={isToday ? "date" : undefined}
                aria-label={`${monthLabel} ${day}`}
                className={`grid h-[14px] w-[14px] place-items-center rounded-full text-[9px] leading-none ${
                  isToday
                    ? "bg-[#ff453a] font-semibold text-white"
                    : "text-white/74"
                }`}
              >
                {day}
              </span>
            </span>
          );
        })}
      </div>
    </div>
  );
}
