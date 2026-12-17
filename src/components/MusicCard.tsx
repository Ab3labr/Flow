import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import {
  AudioLines,
  Captions,
  Ellipsis,
  Pause,
  Play,
  SkipBack,
  SkipForward,
  Speaker,
} from "lucide-react";
import { useEffect, useState } from "react";
import { isMockMode } from "../services/env";
import { logWebview } from "../services/uiService";
import type { Track } from "../services";
import { Equalizer } from "../live/Equalizer";
import { PressButton } from "./TopBar";

// Whole seconds, always floored: elapsed + remaining equals the duration.
function formatTime(seconds: number) {
  if (!Number.isFinite(seconds)) return "0:00";
  const value = Math.floor(Math.max(0, seconds));
  return `${Math.floor(value / 60)}:${String(value % 60).padStart(2, "0")}`;
}

function TransportControls({
  playing,
  onPlayingChange,
  onSkip,
}: {
  playing: boolean;
  onPlayingChange: (playing: boolean) => void;
  onSkip: (direction: number) => void;
}) {
  const reducedMotion = Boolean(useReducedMotion());
  return (
    <>
      <PressButton
        className="grid h-[24px] w-[24px] place-items-center rounded-full hover:bg-white/[0.06]"
        aria-label="Previous track"
        onClick={(event) => {
          event.stopPropagation();
          onSkip(-1);
        }}
      >
        <SkipBack className="h-[18px] w-[18px] fill-current text-white" strokeWidth={1.2} />
      </PressButton>
      <PressButton
        className="relative grid h-[28px] w-[28px] place-items-center rounded-full text-white hover:bg-white/[0.07]"
        aria-label={playing ? "Pause" : "Play"}
        onClick={(event) => {
          event.stopPropagation();
          onPlayingChange(!playing);
        }}
      >
        <motion.span
          className="absolute"
          animate={
            reducedMotion
              ? { opacity: playing ? 1 : 0, scale: 1, rotate: 0 }
              : {
                  opacity: playing ? 1 : 0,
                  scale: playing ? 1 : 0.55,
                  rotate: playing ? 0 : -20,
                }
          }
          transition={{ duration: reducedMotion ? 0.12 : 0.22 }}
        >
          <Pause className="h-[24px] w-[24px] fill-white" strokeWidth={0} />
        </motion.span>
        <motion.span
          className="absolute"
          animate={
            reducedMotion
              ? { opacity: playing ? 0 : 1, scale: 1, rotate: 0 }
              : {
                  opacity: playing ? 0 : 1,
                  scale: playing ? 0.55 : 1,
                  rotate: playing ? 20 : 0,
                }
          }
          transition={{ duration: reducedMotion ? 0.12 : 0.22 }}
        >
          <Play className="ml-0.5 h-[24px] w-[24px] fill-white" strokeWidth={0} />
        </motion.span>
      </PressButton>
      <PressButton
        className="grid h-[24px] w-[24px] place-items-center rounded-full hover:bg-white/[0.06]"
        aria-label="Next track"
        onClick={(event) => {
          event.stopPropagation();
          onSkip(1);
        }}
      >
        <SkipForward className="h-[18px] w-[18px] fill-current text-white" strokeWidth={1.2} />
      </PressButton>
    </>
  );
}

export function MusicCard({
  track,
  playing,
  progress,
  volume,
  onPlayingChange,
  onSkip,
  onScrub,
  onScrubCommit,
  onVolumeChange,
}: {
  track: Track;
  playing: boolean;
  progress: number;
  volume: number;
  onPlayingChange: (playing: boolean) => void;
  onSkip: (direction: number) => void;
  onScrub: (progress: number) => void;
  onScrubCommit: (progress: number) => void;
  onVolumeChange: (volume: number) => void;
}) {
  const reducedMotion = Boolean(useReducedMotion());
  const [menuOpen, setMenuOpen] = useState(false);
  const [glowColor, setGlowColor] = useState<string | null>(null);
  const [artFailed, setArtFailed] = useState(false);

  // A new art URL gets a fresh chance to load; a failure keeps the placeholder
  // until then.
  useEffect(() => {
    setArtFailed(false);
  }, [track.artDataUrl]);
  const duration =
    track.durationMs !== undefined
      ? track.durationMs === null
        ? null
        : track.durationMs / 1000
      : track.duration;
  const totalSeconds = duration ?? 0;
  const hasDuration = Number.isFinite(totalSeconds) && totalSeconds > 0;
  const safeProgress = hasDuration
    ? Math.max(0, Math.min(Number.isFinite(progress) ? progress : 0, totalSeconds))
    : 0;
  const percent = hasDuration ? (safeProgress / totalSeconds) * 100 : 0;
  const remainingSeconds = hasDuration
    ? Math.max(0, Math.floor(totalSeconds) - Math.floor(safeProgress))
    : 0;

  // Glow colour: 8x8 downscale of the album art, averaged (design note says
  // "real: sample colors from album art").
  useEffect(() => {
    if (!track.artDataUrl) {
      setGlowColor(null);
      return;
    }
    let cancelled = false;
    const image = new Image();
    image.onload = () => {
      if (cancelled) return;
      const canvas = document.createElement("canvas");
      canvas.width = 8;
      canvas.height = 8;
      const context = canvas.getContext("2d", { willReadFrequently: true });
      if (!context) return;
      context.drawImage(image, 0, 0, 8, 8);
      const { data } = context.getImageData(0, 0, 8, 8);
      let red = 0;
      let green = 0;
      let blue = 0;
      let count = 0;
      for (let index = 0; index < data.length; index += 4) {
        if (data[index + 3] === 0) continue;
        red += data[index];
        green += data[index + 1];
        blue += data[index + 2];
        count += 1;
      }
      if (!count) return;
      setGlowColor(
        `rgb(${Math.round(red / count)}, ${Math.round(green / count)}, ${Math.round(blue / count)})`,
      );
    };
    image.onerror = () => {
      if (!cancelled) setGlowColor(null);
    };
    image.src = track.artDataUrl;
    return () => {
      cancelled = true;
    };
  }, [track.artDataUrl]);

  return (
    <motion.div
      layout={!reducedMotion}
      transition={
        reducedMotion
          ? { duration: 0.12 }
          : { type: "spring", stiffness: 380, damping: 30, mass: 0.9 }
      }
      className="relative flex h-full min-w-0 flex-1 flex-col overflow-hidden rounded-[14px] border border-[#1f1f1f] bg-[#121212] p-2.5"
    >
      <AnimatePresence mode="popLayout">
        <motion.div
          key={`glow-${track.id}`}
          className="pointer-events-none absolute -left-5 -top-7 h-32 w-44 opacity-[0.12] blur-[60px]"
          style={{
            background: glowColor ?? `linear-gradient(135deg, ${track.colors.join(", ")})`,
          }}
          initial={{ opacity: 0 }}
          animate={{ opacity: 0.12 }}
          exit={{ opacity: 0 }}
          transition={{ duration: reducedMotion ? 0.12 : 0.5 }}
        />
      </AnimatePresence>

      <div className="relative flex min-w-0 items-start gap-3">
        <AnimatePresence mode="wait">
          <motion.div
            key={track.id}
            className="h-[72px] w-[72px] shrink-0 overflow-hidden rounded-[12px] shadow-[0_6px_18px_rgba(0,0,0,.34)]"
            style={{ backgroundColor: "#1c1c1c" }}
            initial={reducedMotion ? false : { opacity: 0, scale: 0.97 }}
            animate={{ opacity: 1, scale: 1 }}
            exit={{ opacity: 0, scale: reducedMotion ? 1 : 0.97 }}
            transition={{ duration: reducedMotion ? 0.12 : 0.26 }}
          >
            {track.artDataUrl && !artFailed ? (
              <img
                src={track.artDataUrl}
                alt=""
                draggable={false}
                className="h-full w-full object-cover"
                onError={() => {
                  const url = track.artDataUrl ?? "";
                  const mime = /^data:([^;,]+)/.exec(url)?.[1] ?? "unknown";
                  logWebview(`album art <img> failed: mime=${mime} dataUrlLength=${url.length}`);
                  setArtFailed(true);
                }}
              />
            ) : (
              <div
                className="grid h-full place-items-center text-white/45"
                aria-hidden="true"
                data-artwork-fallback
              >
                <AudioLines className="h-5 w-5" strokeWidth={1.5} />
              </div>
            )}
          </motion.div>
        </AnimatePresence>
        <AnimatePresence mode="wait">
          <motion.div
            key={`copy-${track.id}`}
            className="min-w-0 flex-1 pt-0.5 pr-7"
            initial={reducedMotion ? false : { opacity: 0, y: 4 }}
            animate={{ opacity: 1, y: 0 }}
            exit={reducedMotion ? { opacity: 0 } : { opacity: 0, y: -4 }}
            transition={{ duration: reducedMotion ? 0.12 : 0.26 }}
          >
            <p className="truncate text-[13px] font-semibold leading-[18px] text-white">
              {track.title}
            </p>
            <p className="mt-1 truncate text-[11px] leading-[15px] text-white/60">{track.artist}</p>
            <p className="mt-1 truncate text-[10px] leading-[13px] text-white/42">{track.source}</p>
          </motion.div>
        </AnimatePresence>
        <div className="absolute right-0 top-0.5">
          <Equalizer playing={playing} />
        </div>
      </div>

      <div className="mt-auto pt-2">
        {hasDuration ? (
          <div className="flex items-center gap-2">
            <span className="w-7 text-[11px] tabular-nums text-white/50">
              {formatTime(safeProgress)}
            </span>
            <div className="group relative flex h-3 flex-1 items-center">
              <input
                aria-label="Track progress"
                type="range"
                min="0"
                max={totalSeconds}
                step="0.1"
                value={safeProgress}
                onChange={(event) => onScrub(Number(event.target.value))}
                onPointerUp={(event) => onScrubCommit(Number(event.currentTarget.value))}
                onKeyUp={(event) => onScrubCommit(Number(event.currentTarget.value))}
                onClick={(event) => event.stopPropagation()}
                className="media-range absolute inset-0 z-10 w-full cursor-pointer opacity-0"
              />
              <div className="h-1 w-full overflow-hidden rounded-full bg-white/15 transition-[height] duration-150 group-hover:h-1.5">
                <div className="h-full rounded-full bg-white" style={{ width: `${percent}%` }} />
              </div>
              <div
                className="pointer-events-none absolute h-2.5 w-2.5 -translate-x-1/2 scale-0 rounded-full bg-white opacity-0 transition group-hover:scale-100 group-hover:opacity-100"
                style={{ left: `${percent}%` }}
              />
            </div>
            <span className="w-8 text-right text-[11px] tabular-nums text-white/50">
              {remainingSeconds > 0 ? `-${formatTime(remainingSeconds)}` : "0:00"}
            </span>
          </div>
        ) : (
          // Unknown duration (radio/live): keep the card height, hide the bar.
          <div className="h-3" />
        )}

        {isMockMode ? (
          <div className="mt-1.5 flex h-[28px] items-center justify-between text-white/75">
            <PressButton
              className="grid h-[22px] w-[22px] place-items-center rounded-full hover:bg-white/[0.06]"
              aria-label="Lyrics"
            >
              <Captions className="h-4 w-4" strokeWidth={1.7} />
            </PressButton>
            <div className="ml-auto flex items-center gap-1">
              <TransportControls
                playing={playing}
                onPlayingChange={onPlayingChange}
                onSkip={onSkip}
              />
            </div>
            <div className="relative">
              <PressButton
                className="grid h-[22px] w-[22px] place-items-center rounded-full hover:bg-white/[0.06]"
                aria-label="More media controls"
                onClick={(event) => {
                  event.stopPropagation();
                  setMenuOpen((open) => !open);
                }}
              >
                <Ellipsis className="h-4 w-4" />
              </PressButton>
              <AnimatePresence>
                {menuOpen && (
                  <motion.div
                    initial={{ opacity: 0, y: 5, scale: 0.97 }}
                    animate={{ opacity: 1, y: 0, scale: 1 }}
                    exit={{ opacity: 0, y: 4, scale: 0.97 }}
                    className="absolute bottom-8 right-0 z-20 w-40 rounded-xl border border-white/10 bg-[#202020] p-3 shadow-xl"
                    onClick={(event) => event.stopPropagation()}
                  >
                    <div className="mb-3 flex items-center gap-2">
                      <Speaker className="h-3.5 w-3.5 text-white/60" />
                      <input
                        aria-label="Volume"
                        className="volume-range w-full"
                        type="range"
                        min="0"
                        max="100"
                        value={volume}
                        onChange={(event) => onVolumeChange(Number(event.target.value))}
                      />
                    </div>
                    <button className="w-full rounded-md py-1 text-left text-[11px] text-white/70 hover:text-white">
                      Output device
                    </button>
                  </motion.div>
                )}
              </AnimatePresence>
            </div>
          </div>
        ) : (
          // Real mode: only SMTC transport is wired; lyrics/volume stay mock-only.
          <div className="mt-1.5 flex h-[28px] items-center justify-center text-white/75">
            <div className="flex items-center gap-1">
              <TransportControls
                playing={playing}
                onPlayingChange={onPlayingChange}
                onSkip={onSkip}
              />
            </div>
          </div>
        )}
      </div>
    </motion.div>
  );
}
