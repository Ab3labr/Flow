import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { Fragment, useEffect, useState } from "react";
import { performanceService } from "../services/performanceService";
import type { FpsStatus, OverlayPosition, PerformanceMetrics, PerformanceSnapshot } from "../services/types";
import {
  formatFps,
  formatLatency,
  formatPercent,
  formatRate,
  formatTemperature,
  formatUsedMemory,
  groupsFor,
  type PerformanceGroup,
} from "./format";

const INITIAL: PerformanceSnapshot = {
  visible: false,
  position: "topRight",
  metrics: null,
};

const ACCENTS: Record<PerformanceGroup, string> = {
  cpu: "#6ea8fe",
  gpu: "#7ee2b8",
  ram: "#f5c26b",
  net: "#7fd3e8",
  lan: "#a78bfa",
  fps: "#c4b5fd",
};

const LABELS: Record<PerformanceGroup, string> = {
  cpu: "CPU",
  gpu: "GPU",
  ram: "RAM",
  net: "NET",
  lan: "LAN",
  fps: "FPS",
};

const MIN_WIDTH: Record<PerformanceGroup, number> = {
  cpu: 56,
  gpu: 88,
  ram: 116,
  net: 176,
  lan: 58,
  fps: 54,
};

function GroupContent({
  group,
  metrics,
}: {
  group: PerformanceGroup;
  metrics: PerformanceMetrics;
}) {
  switch (group) {
    case "cpu":
      return <>{formatPercent(metrics.cpuPercent)}</>;
    case "gpu":
      return (
        <>
          {metrics.gpuPercent != null ? formatPercent(metrics.gpuPercent) : "—"}
          {metrics.gpuTempC != null && (
            <span className="ml-1.5 text-[9.5px] font-normal text-white/45">
              {formatTemperature(metrics.gpuTempC)}
            </span>
          )}
        </>
      );
    case "ram": {
      const used = formatUsedMemory(metrics.ramUsedBytes, metrics.ramTotalBytes);
      return (
        <>
          {metrics.ramPercent != null ? formatPercent(metrics.ramPercent) : "—"}
          {used && (
            <span className="ml-1.5 text-[9px] font-normal text-white/40">{used}</span>
          )}
        </>
      );
    }
    case "net":
      return (
        <>
          <span className="text-[9px] text-white/35">↓</span>
          <span className="ml-1 text-[11px]">{formatRate(metrics.netDownBytesPerSec)}</span>
          <span className="ml-2 text-[9px] text-white/35">↑</span>
          <span className="ml-1 text-[11px]">{formatRate(metrics.netUpBytesPerSec)}</span>
        </>
      );
    case "lan":
      return <>{formatLatency(metrics.gatewayLatencyMs)}</>;
    case "fps": {
      const statusMessage = fpsStatusMessage(metrics.fpsStatus);
      return (
        <span title={statusMessage || undefined} aria-label={statusMessage || `FPS ${formatFps(metrics.fps)}`}>
          {formatFps(metrics.fps)}
        </span>
      );
    }
  }
}

export const FPS_PERMISSION_MESSAGE =
  "FPS needs Performance Log Users permission. An administrator can add this Windows account to Performance Log Users, then you sign out and back in. No elevation is requested. See docs/FPS_SETUP.md. Other metrics still work; FPS can stay off.";

export function fpsStatusMessage(status: FpsStatus): string {
  switch (status) {
    case "permissionRequired":
      return FPS_PERMISSION_MESSAGE;
    case "notInstalled":
      return "FPS provider unavailable. Bundled PresentMon could not start; other metrics still work. FPS can stay off. See docs/FPS_SETUP.md.";
    case "starting":
      return "FPS is starting; waiting for real frame-presentation data.";
    case "noFrames":
      return "No frames are currently being presented in this sampling window.";
    case "unavailable":
      return "FPS is unavailable. No administrator or extra permission prompt was requested; other metrics still work.";
    case "disabled":
      return "FPS is inactive.";
    case "running":
      return "";
  }
}

function alignClass(position: OverlayPosition): string {
  const vertical = position.startsWith("top") ? "items-center" : "items-end";
  const horizontal =
    position === "topCenter"
      ? "justify-center"
      : position.endsWith("Left")
        ? "justify-start"
        : "justify-end";
  return `${vertical} ${horizontal}`;
}

export function PerformanceBar() {
  const [snapshot, setSnapshot] = useState<PerformanceSnapshot>(INITIAL);
  const reducedMotion = useReducedMotion();

  useEffect(() => {
    let disposed = false;
    let stop: (() => void) | undefined;

    void (async () => {
      const unsubscribe = await performanceService.subscribe(
        (metrics) => {
          if (!disposed) setSnapshot((current) => ({ ...current, metrics }));
        },
        (update) => {
          if (!disposed) {
            setSnapshot((current) => ({
              ...current,
              visible: update.visible,
              position: update.position,
              metrics: update.visible ? current.metrics : null,
            }));
          }
        },
      );
      if (disposed) {
        unsubscribe();
        return;
      }
      stop = unsubscribe;

      await performanceService.ready();
      const initial = await performanceService.snapshot();
      if (!disposed) setSnapshot(initial);
    })().catch((error) => {
      console.error("performance bar subscription failed", error);
    });

    return () => {
      disposed = true;
      stop?.();
    };
  }, []);

  const metrics = snapshot.metrics;
  const groups = metrics ? groupsFor(metrics) : [];
  const show = snapshot.visible && metrics != null && groups.length > 0;
  const fromTop = snapshot.position.startsWith("top");

  return (
    <div
      className={`flex h-full w-full p-0 ${alignClass(snapshot.position)}`}
      aria-label="Float performance bar"
    >
      <AnimatePresence initial={false}>
        {show && (
          <motion.div
            key="bar"
            initial={{
              opacity: 0,
              y: reducedMotion ? 0 : fromTop ? 4 : -4,
              scale: reducedMotion ? 1 : 0.985,
            }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{
              opacity: 0,
              y: reducedMotion ? 0 : fromTop ? -4 : 4,
              scale: reducedMotion ? 1 : 0.99,
            }}
            transition={{ duration: reducedMotion ? 0.01 : 0.16, ease: [0.22, 1, 0.36, 1] }}
            role="status"
            aria-label="System performance"
            className="pointer-events-none flex h-[34px] w-max items-center overflow-hidden rounded-[9px] border border-white/[0.08] bg-[#070d12]/92 shadow-[0_8px_22px_rgba(0,0,0,.45)]"
          >
            {groups.map((group, index) => (
              <Fragment key={group}>
                {index > 0 && <span className="h-3.5 w-px shrink-0 bg-white/[0.07]" />}
                <div
                  className="flex h-full shrink-0 items-center gap-1.5 px-2"
                  style={{ minWidth: MIN_WIDTH[group] }}
                >
                  <span
                    className="h-[3px] w-[3px] shrink-0 rounded-full"
                    style={{ backgroundColor: ACCENTS[group] }}
                  />
                  <span className="text-[8.5px] font-semibold uppercase leading-none tracking-[0.14em] text-white/40">
                    {LABELS[group]}
                  </span>
                  <span className="text-[12px] font-medium leading-none tabular-nums text-white/90">
                    <GroupContent group={group} metrics={metrics} />
                  </span>
                </div>
              </Fragment>
            ))}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
