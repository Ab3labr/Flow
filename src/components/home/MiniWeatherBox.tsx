import { RefreshCw } from "lucide-react";
import type { WeatherLocation, WeatherSnapshot } from "../../services/types";
import { PressButton } from "../TopBar";
import {
  WEATHER_GLYPH_LABELS,
  weatherGlyphKind,
  type WeatherGlyphKind,
} from "./weatherGlyph";
import {
  WEATHER_ERROR_COPY,
  WEATHER_OFF_COPY,
  WEATHER_SETUP_COPY,
  formatWeatherHour,
  formatWeatherTemperature,
  weatherCardMode,
} from "./weatherState";

function Sun({ x, y, r }: { x: number; y: number; r: number }) {
  const rays = Array.from({ length: 8 }, (_, i) => {
    const a = (i * Math.PI) / 4;
    const x1 = x + Math.cos(a) * (r + 2.2);
    const y1 = y + Math.sin(a) * (r + 2.2);
    const x2 = x + Math.cos(a) * (r + 5.2);
    const y2 = y + Math.sin(a) * (r + 5.2);
    return <line key={i} x1={x1} y1={y1} x2={x2} y2={y2} stroke="#f6c35c" strokeWidth="1.6" strokeLinecap="round" />;
  });
  return (
    <g>
      <circle cx={x} cy={y} r={r} fill="#f6c35c" />
      {rays}
    </g>
  );
}

function Moon({ x, y, r }: { x: number; y: number; r: number }) {
  return (
    <g>
      <circle cx={x} cy={y} r={r} fill="#d7dbe8" />
      <circle cx={x + r * 0.45} cy={y - r * 0.2} r={r * 0.82} fill="#152233" />
    </g>
  );
}

function Cloud({ x, y, scale = 1, fill = "#d6e2f0" }: { x: number; y: number; scale?: number; fill?: string }) {
  return (
    <g transform={`translate(${x} ${y}) scale(${scale})`}>
      <path
        d="M10 24h18a5 5 0 0 0 0-10 7 7 0 0 0-13.5-1.8A5.5 5.5 0 0 0 10 24Z"
        fill={fill}
      />
      <path
        d="M10 24h18a5 5 0 0 0 0-10 7 7 0 0 0-13.5-1.8A5.5 5.5 0 0 0 10 24Z"
        fill="none"
        stroke="#ffffff"
        strokeOpacity="0.18"
        strokeWidth="1"
      />
    </g>
  );
}

function RainDrops({ x, y, count = 3, heavy = false }: { x: number; y: number; count?: number; heavy?: boolean }) {
  const drops = Array.from({ length: count }, (_, i) => {
    const dx = x + i * 6;
    const dy = y + (i % 2) * 2;
    return (
      <line
        key={i}
        x1={dx}
        y1={dy}
        x2={dx - 1.8}
        y2={dy + (heavy ? 5.2 : 4.2)}
        stroke="#7dc8ff"
        strokeWidth={heavy ? "1.7" : "1.5"}
        strokeLinecap="round"
      />
    );
  });
  return <g>{drops}</g>;
}

function SnowDrops({ x, y }: { x: number; y: number }) {
  return (
    <g fill="#eaf6ff">
      {[0, 7, 14].map((dx, i) => (
        <g key={i} transform={`translate(${x + dx} ${y + (i % 2) * 2})`}>
          <circle r="1.1" />
          <line x1="-2" y1="0" x2="2" y2="0" stroke="#eaf6ff" strokeWidth="0.8" />
          <line x1="0" y1="-2" x2="0" y2="2" stroke="#eaf6ff" strokeWidth="0.8" />
        </g>
      ))}
    </g>
  );
}

function FogLines({ x, y }: { x: number; y: number }) {
  return (
    <g stroke="#b8c8d8" strokeWidth="1.6" strokeLinecap="round">
      <line x1={x} y1={y} x2={x + 18} y2={y} />
      <line x1={x + 2} y1={y + 4} x2={x + 16} y2={y + 4} />
      <line x1={x} y1={y + 8} x2={x + 14} y2={y + 8} />
    </g>
  );
}

function Lightning({ x, y }: { x: number; y: number }) {
  return (
    <path
      d={`M${x} ${y}l-4 6h4l-2.5 7L${x + 4} ${y + 5}h-3.5z`}
      fill="#ffd36a"
      stroke="#ffe7a3"
      strokeWidth="0.8"
      strokeLinejoin="round"
    />
  );
}

/** Recognizable weather illustration. Local SVG only, no remote assets. */
export function WeatherGlyph({ kind }: { kind: WeatherGlyphKind }) {
  return (
    <svg
      className="pointer-events-none absolute right-0 top-0 h-[48px] w-[48px]"
      viewBox="0 0 48 48"
      fill="none"
      role="img"
      aria-label={WEATHER_GLYPH_LABELS[kind]}
      data-weather-glyph={kind}
    >
      {kind === "clear-day" && <Sun x={24} y={24} r={8.5} />}

      {kind === "clear-night" && <Moon x={25} y={23} r={10} />}

      {kind === "partly-day" && (
        <g>
          <Sun x={30} y={16} r={6} />
          <Cloud x={4} y={10} scale={0.95} />
        </g>
      )}

      {kind === "partly-night" && (
        <g>
          <Moon x={31} y={15} r={6.5} />
          <Cloud x={4} y={10} scale={0.95} />
        </g>
      )}

      {(kind === "cloudy" || kind === "unknown") && <Cloud x={6} y={11} scale={1} />}

      {kind === "fog" && (
        <g>
          <Cloud x={6} y={6} scale={1} />
          <FogLines x={12} y={33} />
        </g>
      )}

      {kind === "drizzle" && (
        <g>
          <Cloud x={6} y={8} scale={1} />
          <RainDrops x={17} y={33} count={3} />
        </g>
      )}

      {kind === "rain" && (
        <g>
          <Cloud x={6} y={7} scale={1} />
          <RainDrops x={15} y={32} count={3} heavy />
        </g>
      )}

      {kind === "snow" && (
        <g>
          <Cloud x={6} y={7} scale={1} />
          <SnowDrops x={16} y={35} />
        </g>
      )}

      {kind === "thunderstorm" && (
        <g>
          <Cloud x={6} y={6} scale={1} fill="#c9d6e3" />
          <RainDrops x={15} y={31} count={2} />
          <Lightning x={31} y={30} />
        </g>
      )}
    </svg>
  );
}

export function MiniWeatherBox({
  enabled,
  location,
  snapshot,
  loading,
  error,
  onRefresh,
  onSetup,
  onOpenAttribution,
}: {
  enabled: boolean;
  location: WeatherLocation | null;
  snapshot: WeatherSnapshot | null;
  loading: boolean;
  error: string | null;
  onRefresh: () => void;
  onSetup: () => void;
  onOpenAttribution: () => void;
}) {
  const mode = weatherCardMode({ enabled, location, snapshot, loading, error });

  if (mode !== "ready" || !snapshot) {
    return (
      <div className="flex h-full w-full flex-col justify-between">
        <p className="truncate text-[10px] font-medium text-[#64b5ff]">
          {mode === "error" ? "" : "Weather"}
        </p>
        <p className="text-[11px] leading-4 text-white/55">
          {mode === "off"
            ? WEATHER_OFF_COPY
            : mode === "setup"
              ? "No city chosen"
              : mode === "error"
                ? WEATHER_ERROR_COPY
                : "Loading…"}
        </p>
        <div className="flex items-center gap-1.5">
          {mode === "error" ? (
            <PressButton
              type="button"
              onClick={onRefresh}
              className="flex h-6 items-center gap-1 rounded-full bg-[#1c1c1c] px-2 text-[10px] text-white/70 hover:bg-white/15 hover:text-white"
            >
              <RefreshCw className="h-2.5 w-2.5" /> Retry
            </PressButton>
          ) : (
            <PressButton
              type="button"
              onClick={onSetup}
              className="h-6 rounded-full bg-[#1c1c1c] px-2 text-[10px] text-white/70 hover:bg-white/15 hover:text-white"
            >
              {WEATHER_SETUP_COPY}
            </PressButton>
          )}
        </div>
      </div>
    );
  }

  return (
    <div className="relative flex h-full w-full flex-col justify-between overflow-hidden">
      <WeatherGlyph kind={weatherGlyphKind(snapshot.weatherCode, snapshot.isDay)} />
      <div className="relative z-10">
        <p className="truncate pr-12 text-[10px] font-medium text-[#64b5ff]" title={snapshot.locationName}>
          {snapshot.locationName}
        </p>
        <div className="flex items-end gap-1.5">
          <span className="text-[20px] font-semibold leading-[20px] tracking-[-0.03em] tabular-nums text-white">
            {formatWeatherTemperature(snapshot.temperature)}
          </span>
          <span className="mb-1 min-w-0 flex-1 truncate text-[9px] text-white/55" title={snapshot.summary}>
            {snapshot.summary}
          </span>
          <PressButton
            type="button"
            aria-label="Refresh weather"
            title="Refresh weather"
            onClick={onRefresh}
            className="grid h-3 w-3 shrink-0 place-items-center rounded-full text-white/35 hover:bg-white/10 hover:text-white/80"
          >
            <RefreshCw className="h-2 w-2" />
          </PressButton>
        </div>
      </div>
      <div className="relative z-10 flex h-[28px] items-stretch overflow-hidden rounded-[6px] bg-[#1a1a1a]">
        {snapshot.hourly.length === 0 ? (
          <span className="grid flex-1 place-items-center text-[8px] text-white/35">
            No hourly data
          </span>
        ) : (
          snapshot.hourly.map((hour, index) => (
            <div
              key={`${hour.time}-${index}`}
              className={`flex min-w-0 flex-1 flex-col items-center justify-center ${
                index > 0 ? "border-t border-white/[0.04]" : ""
              }`}
            >
              <span className="text-[7px] tabular-nums text-white/40">
                {formatWeatherHour(hour.time)}
              </span>
              <span className="text-[8px] font-medium tabular-nums text-white/90">
                {formatWeatherTemperature(hour.temperature)}
              </span>
            </div>
          ))
        )}
      </div>
      <PressButton
        type="button"
        onClick={onOpenAttribution}
        className="relative z-10 -mt-0.5 text-left text-[8px] leading-3 text-white/30 hover:text-white/60"
      >
        {snapshot.attribution}
      </PressButton>
    </div>
  );
}