import assert from "node:assert/strict";
import { test } from "node:test";
import type { PerformanceMetrics } from "../services/types.ts";
import {
  formatFps,
  formatLatency,
  formatPercent,
  formatRate,
  formatTemperature,
  formatUsedMemory,
  groupsFor,
} from "./format.ts";

function metrics(overrides: Partial<PerformanceMetrics> = {}): PerformanceMetrics {
  return {
    cpuPercent: 42,
    cpuTempC: null,
    gpuPercent: 18,
    gpuTempC: 58,
    ramPercent: 71,
    ramUsedBytes: 11.7e9,
    ramTotalBytes: 16.5e9,
    netDownBytesPerSec: 1.2e6,
    netUpBytesPerSec: 24e3,
    gatewayLatencyMs: 3,
    fps: null,
    fpsStatus: "disabled",
    capturedAtMs: 1,
    ...overrides,
  };
}

test("percent values are rounded, clamped and null-safe", () => {
  assert.equal(formatPercent(41.6), "42%");
  assert.equal(formatPercent(0), "0%");
  assert.equal(formatPercent(140), "100%");
  assert.equal(formatPercent(null), "—");
  assert.equal(formatPercent(Number.NaN), "—");
});

test("network rates use compact human units", () => {
  assert.equal(formatRate(0), "0 B/s");
  assert.equal(formatRate(520), "520 B/s");
  assert.equal(formatRate(1_250), "1.3 KB/s");
  assert.equal(formatRate(24_000), "24 KB/s");
  assert.equal(formatRate(1_250_000), "1.3 MB/s");
  assert.equal(formatRate(1.25e9), "1.25 GB/s");
  assert.equal(formatRate(null), "—");
  assert.equal(formatRate(-1), "—");
});

test("used memory keeps one decimal and rejects missing totals", () => {
  assert.equal(formatUsedMemory(11.7e9, 16.5e9), "11.7/16.5 GB");
  assert.equal(formatUsedMemory(null, 16.5e9), null);
  assert.equal(formatUsedMemory(1, 0), null);
});

test("latency and temperature never invent values", () => {
  assert.equal(formatLatency(2.6), "3 ms");
  assert.equal(formatLatency(null), "—");
  assert.equal(formatTemperature(58.4), "58°");
  assert.equal(formatTemperature(null), "—");
});

test("FPS is rounded and null-safe", () => {
  assert.equal(formatFps(59.4), "59");
  assert.equal(formatFps(59.5), "60");
  assert.equal(formatFps(0), "0");
  assert.equal(formatFps(120.6), "121");
  assert.equal(formatFps(null), "—");
  assert.equal(formatFps(undefined), "—");
  assert.equal(formatFps(-1), "—");
  assert.equal(formatFps(Number.NaN), "—");
  assert.equal(formatFps(Number.POSITIVE_INFINITY), "—");
});

test("FPS group appears only when FPS is available or an active provider needs explanation", () => {
  assert.deepEqual(groupsFor(metrics({ fps: 59.4, fpsStatus: "running" })).at(-1), "fps");
  assert.deepEqual(groupsFor(metrics({ fps: 0, fpsStatus: "running" })).at(-1), "fps");
  assert.deepEqual(groupsFor(metrics({ fpsStatus: "starting" })).at(-1), "fps");
  assert.deepEqual(groupsFor(metrics({ fpsStatus: "noFrames" })).at(-1), "fps");
  assert.deepEqual(groupsFor(metrics({ fpsStatus: "permissionRequired" })).at(-1), "fps");
  assert.deepEqual(groupsFor(metrics({ fpsStatus: "notInstalled" })).at(-1), "fps");
  assert.deepEqual(groupsFor(metrics({ fpsStatus: "unavailable" })).at(-1), "fps");
  assert.ok(!groupsFor(metrics({ fpsStatus: "disabled" })).includes("fps"));
  assert.ok(!groupsFor(metrics()).includes("fps"));
});

test("groups adapt to available metrics and preserve display order", () => {
  assert.deepEqual(groupsFor(metrics()), ["cpu", "gpu", "ram", "net", "lan"]);
  assert.deepEqual(groupsFor(metrics({ cpuPercent: null })), ["gpu", "ram", "net", "lan"]);
  assert.deepEqual(
    groupsFor(
      metrics({
        gpuPercent: null,
        gpuTempC: null,
        gatewayLatencyMs: null,
      }),
    ),
    ["cpu", "ram", "net"],
  );
  assert.deepEqual(
    groupsFor(
      metrics({
        cpuPercent: null,
        gpuPercent: null,
        gpuTempC: null,
        ramPercent: null,
        ramUsedBytes: null,
        netDownBytesPerSec: null,
        netUpBytesPerSec: null,
        gatewayLatencyMs: null,
      }),
    ),
    [],
  );
});
