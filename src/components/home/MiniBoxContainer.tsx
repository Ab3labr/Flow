import { BatteryCharging, CalendarClock, CalendarDays, CloudSun } from "lucide-react";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useRef, type KeyboardEvent } from "react";
import type {
  CalendarEventView,
  HomeMiniBoxId,
  PowerState,
  WeatherLocation,
  WeatherSnapshot,
} from "../../services/types";
import { miniBoxTransition } from "../../live/motion";
import { MINI_BOX_WIDTH } from "./homeLayout";
import { MiniBatteryBox } from "./MiniBatteryBox";
import { MiniCalendarBox } from "./MiniCalendarBox";
import { MiniEventsBox } from "./MiniEventsBox";
import { MiniWeatherBox } from "./MiniWeatherBox";

export const MINI_BOX_OPTIONS: {
  id: HomeMiniBoxId;
  label: string;
  icon: typeof CalendarDays;
}[] = [
  { id: "calendar", label: "Calendar", icon: CalendarDays },
  { id: "events", label: "Events", icon: CalendarClock },
  { id: "weather", label: "Weather", icon: CloudSun },
  { id: "battery", label: "Battery", icon: BatteryCharging },
];

export function MiniBoxContainer({
  active,
  onSelect,
  events,
  calendarLoading = false,
  calendarError = null,
  eventNotice = null,
  power,
  weather,
  onAddEvent,
  onJoinEvent,
  onEditEvent,
  onRefreshWeather,
  onSetupWeather,
  onWeatherAttribution,
}: {
  active: HomeMiniBoxId;
  onSelect: (id: HomeMiniBoxId) => void;
  events: CalendarEventView[];
  calendarLoading?: boolean;
  calendarError?: string | null;
  eventNotice?: { kind: "success" | "error"; text: string } | null;
  power: PowerState | null;
  weather: {
    enabled: boolean;
    location: WeatherLocation | null;
    snapshot: WeatherSnapshot | null;
    loading: boolean;
    error: string | null;
  };
  onAddEvent: () => void;
  onJoinEvent: (event: CalendarEventView) => void;
  onEditEvent: (event: CalendarEventView) => void;
  onRefreshWeather: () => void;
  onSetupWeather: () => void;
  onWeatherAttribution: () => void;
}) {
  const reducedMotion = useReducedMotion();
  const tabRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const panelId = "home-mini-box-panel";

  const activateTab = (index: number) => {
    const option = MINI_BOX_OPTIONS[index];
    if (!option) return;
    onSelect(option.id);
    tabRefs.current[index]?.focus();
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const idx = MINI_BOX_OPTIONS.findIndex((o) => o.id === active);
    if (idx < 0) return;
    let next: number;
    if (event.key === "ArrowRight") next = (idx + 1) % MINI_BOX_OPTIONS.length;
    else if (event.key === "ArrowLeft")
      next = (idx - 1 + MINI_BOX_OPTIONS.length) % MINI_BOX_OPTIONS.length;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = MINI_BOX_OPTIONS.length - 1;
    else return;
    event.preventDefault();
    activateTab(next);
  };

  return (
    <div
      data-mini-box="shell"
      style={{ width: MINI_BOX_WIDTH }}
      className="flex h-full shrink-0 flex-col rounded-[16px] border border-white/[0.08] bg-black px-2.5 pb-1 pt-1"
    >
      <div
        className="mb-1.5 flex h-[30px] shrink-0 items-center gap-[2px] rounded-[8px] bg-[#1a1a1a] p-[2px]"
        role="tablist"
        aria-label="Mini-box view"
        aria-orientation="horizontal"
        onKeyDown={handleKeyDown}
      >
        {MINI_BOX_OPTIONS.map(({ id, label, icon: Icon }, index) => {
          const isActive = active === id;
          return (
            <button
              key={id}
              ref={(element) => {
                tabRefs.current[index] = element;
              }}
              type="button"
              role="tab"
              id={`home-mini-box-tab-${id}`}
              aria-selected={isActive}
              aria-controls={panelId}
              aria-label={label}
              title={label}
              tabIndex={isActive ? 0 : -1}
              onClick={(event) => {
                event.stopPropagation();
                onSelect(id);
              }}
              className={`h-full shrink-0 rounded-[6px] transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-white/60 ${
                isActive
                  ? "flex min-w-0 flex-1 items-center justify-center gap-1 overflow-hidden bg-[#242424] px-1 text-[10px] font-medium text-white shadow-[inset_0_0_0_1px_rgba(255,255,255,0.07)]"
                  : "grid w-[24px] place-items-center text-white/40 hover:bg-white/[0.06] hover:text-white/80"
              }`}
            >
              <Icon
                className={`shrink-0 ${isActive ? "h-[13px] w-[13px]" : "h-[13px] w-[13px]"}`}
                strokeWidth={isActive ? 2 : 1.8}
              />
              {isActive && <span className="whitespace-nowrap leading-none">{label}</span>}
            </button>
          );
        })}
      </div>

      <div
        id={panelId}
        role="tabpanel"
        aria-labelledby={`home-mini-box-tab-${active}`}
        className="relative min-h-0 flex-1 overflow-hidden"
      >
        <AnimatePresence initial={false}>
          <motion.div
            key={active}
            className="absolute inset-0"
            initial={reducedMotion ? false : { opacity: 0, y: 3 }}
            animate={{ opacity: 1, y: 0 }}
            exit={reducedMotion ? undefined : { opacity: 0, y: -3 }}
            transition={miniBoxTransition(reducedMotion)}
          >
            {active === "calendar" && <MiniCalendarBox />}
            {active === "events" && (
              <MiniEventsBox
                events={events}
                loading={calendarLoading}
                error={calendarError}
                notice={eventNotice}
                onAdd={onAddEvent}
                onJoin={onJoinEvent}
                onEdit={onEditEvent}
              />
            )}
            {active === "weather" && (
              <MiniWeatherBox
                enabled={weather.enabled}
                location={weather.location}
                snapshot={weather.snapshot}
                loading={weather.loading}
                error={weather.error}
                onRefresh={onRefreshWeather}
                onSetup={onSetupWeather}
                onOpenAttribution={onWeatherAttribution}
              />
            )}
            {active === "battery" && <MiniBatteryBox power={power} />}
          </motion.div>
        </AnimatePresence>
      </div>
    </div>
  );
}
