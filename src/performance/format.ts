import type { PerformanceMetrics } from "../services/types";

export type PerformanceGroup = "cpu" | "gpu" | "ram" | "net" | "lan" | "fps";

export function formatPercent(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(value)) return "—";
  return `${Math.round(Math.min(100, Math.max(0, value)))}%`;
}

export function formatRate(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(value) || value < 0) return "—";
  if (value >= 1e9) return `${(value / 1e9).toFixed(2)} GB/s`;
  if (value >= 1e6) return `${(value / 1e6).toFixed(1)} MB/s`;
  if (value >= 1e3) return `${(value / 1e3).toFixed(value < 1e4 ? 1 : 0)} KB/s`;
  return `${Math.round(value)} B/s`;
}

export function formatUsedMemory(
  usedBytes: number | null | undefined,
  totalBytes: number | null | undefined,
): string | null {
  if (usedBytes == null || totalBytes == null || totalBytes <= 0) return null;
  if (!Number.isFinite(usedBytes) || !Number.isFinite(totalBytes)) return null;
  return `${(usedBytes / 1e9).toFixed(1)}/${(totalBytes / 1e9).toFixed(1)} GB`;
}

export function formatLatency(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(value) || value < 0) return "—";
  return `${Math.round(value)} ms`;
}

export function formatFps(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(value) || value < 0) return "—";
  return `${Math.round(value)}`;
}

export function formatTemperature(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(value)) return "—";
  return `${Math.round(value)}°`;
}

/**
 * Groups the bar should show. Entirely unavailable metrics are omitted so the
 * strip adapts to the hardware instead of reserving dead space.
 */
export function groupsFor(metrics: PerformanceMetrics): PerformanceGroup[] {
  const groups: PerformanceGroup[] = [];
  if (metrics.cpuPercent != null) groups.push("cpu");
  if (metrics.gpuPercent != null || metrics.gpuTempC != null) groups.push("gpu");
  if (metrics.ramPercent != null || metrics.ramUsedBytes != null) groups.push("ram");
  if (metrics.netDownBytesPerSec != null || metrics.netUpBytesPerSec != null) groups.push("net");
  if (metrics.gatewayLatencyMs != null) groups.push("lan");
  const fpsStatus = metrics.fpsStatus ?? "disabled";
  if (metrics.fps != null || fpsStatus !== "disabled") groups.push("fps");
  return groups;
}
