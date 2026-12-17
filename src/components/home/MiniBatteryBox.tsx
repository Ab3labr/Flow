import type { PowerState } from "../../services/types";

export function MiniBatteryBox({ power }: { power: PowerState | null }) {
  const percent = power?.percent ?? null;
  const pluggedIn = power?.pluggedIn ?? false;
  const charging = power?.charging ?? false;
  const low = power != null && !pluggedIn && percent != null && percent <= 20;
  const accent = low ? "#ff453a" : "#30d158";

  const statusLabel =
    power == null
      ? "Battery"
      : pluggedIn
        ? percent != null && percent >= 100
          ? "Charged"
          : charging
            ? "Charging"
            : "Plugged in"
        : "On battery";

  return (
    <div className="relative flex h-full w-full flex-col justify-between overflow-hidden">
      {/* Subtle dark-grey diagonal geometric backdrop */}
      <svg
        className="pointer-events-none absolute -right-3 -top-3 h-28 w-28 text-[#1c1c1c]"
        viewBox="0 0 120 120"
        fill="none"
        aria-hidden="true"
      >
        <path d="M40 0L120 0L80 120L0 120Z" fill="currentColor" opacity="0.6" />
        <path d="M84 0L120 0L120 64L64 120L46 120Z" fill="currentColor" opacity="0.35" />
      </svg>

      <div className="relative z-10 flex items-start justify-between">
        <div>
          <p className="text-[11px] font-medium text-white/55">{statusLabel}</p>
          <p className="mt-0.5 text-[28px] font-semibold leading-8 tracking-[-0.03em] tabular-nums text-white">
            {percent != null ? `${percent}%` : "--%"}
          </p>
        </div>

        {/* Oversized geometric lightning bolt */}
        <svg
          className="h-9 w-9 shrink-0"
          viewBox="0 0 36 36"
          fill="none"
          aria-hidden="true"
        >
          <path
            d="M20.5 3L8.5 20H17.5L15.5 33L27.5 16H18.5L20.5 3Z"
            fill={pluggedIn || power == null ? accent : "#2c2c2e"}
            stroke={accent}
            strokeWidth="1.5"
            strokeLinejoin="round"
          />
        </svg>
      </div>

      {/* Minimal charge bar */}
      <div className="relative z-10 h-1.5 w-full overflow-hidden rounded-full bg-[#1c1c1c]">
        <div
          className="h-full rounded-full transition-[width] duration-300"
          style={{
            width: `${percent != null ? Math.max(0, Math.min(100, percent)) : 0}%`,
            backgroundColor: accent,
          }}
        />
      </div>
    </div>
  );
}
