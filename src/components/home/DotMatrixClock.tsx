import { useEffect, useState } from "react";
import { useReducedMotion } from "motion/react";

/** 5x7 dot-matrix bitmaps for digits 0-9 (each string is 5 chars wide, 7 rows). */
const DIGITS: Record<string, readonly string[]> = {
  "0": ["01110", "10001", "10011", "10101", "11001", "10001", "01110"],
  "1": ["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
  "2": ["01110", "10001", "00001", "00110", "01000", "10000", "11111"],
  "3": ["11110", "00001", "00001", "01110", "00001", "00001", "11110"],
  "4": ["00010", "00110", "01010", "10010", "11111", "00010", "00010"],
  "5": ["11111", "10000", "11110", "00001", "00001", "10001", "01110"],
  "6": ["01110", "10000", "11110", "10001", "10001", "10001", "01110"],
  "7": ["11111", "00001", "00010", "00100", "01000", "01000", "01000"],
  "8": ["01110", "10001", "10001", "01110", "10001", "10001", "01110"],
  "9": ["01110", "10001", "10001", "01111", "00001", "00001", "01110"],
};

/** 3x5 dot-matrix bitmaps for AM/PM indicator. */
const LETTERS: Record<string, readonly string[]> = {
  A: ["010", "101", "111", "101", "101"],
  P: ["110", "101", "110", "100", "100"],
  M: ["101", "111", "111", "101", "101"],
};

function DotGlyph({
  rows,
  dotSize = 3,
  gap = 2,
}: {
  rows: readonly string[];
  dotSize?: number;
  gap?: number;
}) {
  const cols = rows[0]?.length ?? 0;
  return (
    <div
      className="grid shrink-0"
      style={{
        gridTemplateColumns: `repeat(${cols}, ${dotSize}px)`,
        gap: `${gap}px`,
      }}
      aria-hidden="true"
    >
      {rows.flatMap((row, r) =>
        Array.from(row).map((cell, c) => {
          const active = cell === "1";
          return (
            <span
              key={`${r}-${c}`}
              className="rounded-full"
              style={{
                width: dotSize,
                height: dotSize,
                backgroundColor: active ? "#ffffff" : "#1c1c1c",
                boxShadow: active ? "0 0 4px rgba(255, 255, 255, 0.2)" : undefined,
              }}
            />
          );
        }),
      )}
    </div>
  );
}

function ColonGlyph({ visible }: { visible: boolean }) {
  return (
    <div className="flex h-[40px] flex-col justify-center gap-[10px] px-1" aria-hidden="true">
      {[0, 1].map((idx) => (
        <span
          key={idx}
          className="h-[5px] w-[5px] rounded-full transition-opacity duration-300"
          style={{
            backgroundColor: visible ? "#ffffff" : "#1c1c1c",
            boxShadow: visible ? "0 0 4px rgba(255, 255, 255, 0.2)" : undefined,
          }}
        />
      ))}
    </div>
  );
}

export function DotMatrixClock() {
  const reducedMotion = useReducedMotion();
  const [now, setNow] = useState(() => new Date());

  useEffect(() => {
    const id = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(id);
  }, []);

  const hours24 = now.getHours();
  const period = hours24 >= 12 ? "PM" : "AM";
  const hours12 = hours24 % 12 || 12;
  const hh = String(hours12).padStart(2, "0");
  const mm = String(now.getMinutes()).padStart(2, "0");
  const colonVisible = reducedMotion ? true : now.getSeconds() % 2 === 0;

  const weekday = now.toLocaleDateString([], { weekday: "long" });
  const dateRest = now.toLocaleDateString([], { month: "short", day: "numeric" });

  return (
    <div
      className="flex h-full w-full flex-col items-center justify-center rounded-[14px] border border-[#1f1f1f] bg-[#121212] px-2"
      aria-label={`Current time ${hh}:${mm} ${period}, ${weekday} ${dateRest}`}
    >
      <div className="flex items-end gap-2.5">
        <div className="flex items-center gap-1.5">
          <DotGlyph rows={DIGITS[hh[0]]} />
          <DotGlyph rows={DIGITS[hh[1]]} />
          <ColonGlyph visible={colonVisible} />
          <DotGlyph rows={DIGITS[mm[0]]} />
          <DotGlyph rows={DIGITS[mm[1]]} />
        </div>
        <div className="mb-0.5 flex items-center gap-1 pl-1">
          <DotGlyph rows={LETTERS[period[0]]} dotSize={2.5} gap={1.5} />
          <DotGlyph rows={LETTERS[period[1]]} dotSize={2.5} gap={1.5} />
        </div>
      </div>

      <p className="mt-1.5 text-[11px] font-medium tracking-[0.01em] tabular-nums">
        <span className="text-[#ff453a]">{weekday}</span>
        <span className="mx-1.5 text-white/30">·</span>
        <span className="text-white/90">{dateRest}</span>
      </p>
    </div>
  );
}
