import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isMockMode } from "./env";
import { registerTauriListener } from "./listenerRegistry";
import type { PerformanceMetrics, PerformanceSnapshot } from "./types";

export type PerformanceVisibility = {
  visible: boolean;
  position: PerformanceSnapshot["position"];
};

export type PerformanceService = {
  /** Late-join snapshot; safe to call after `subscribe` has registered. */
  snapshot(): Promise<PerformanceSnapshot>;
  /** Tells Rust the overlay page has attached its listeners. */
  ready(): Promise<void>;
  subscribe(
    onMetrics: (metrics: PerformanceMetrics) => void,
    onVisibility: (update: PerformanceVisibility) => void,
  ): Promise<() => void>;
};

const realService: PerformanceService = {
  snapshot: () => invoke<PerformanceSnapshot>("performance_snapshot"),
  ready: () => invoke<void>("performance_ready"),
  subscribe: async (onMetrics, onVisibility) => {
    const [stopMetrics, stopVisibility] = await Promise.all([
      registerTauriListener(
        listen<PerformanceMetrics>("performance-metrics", (event) => onMetrics(event.payload)),
      ),
      registerTauriListener(
        listen<PerformanceVisibility>("performance-visibility", (event) =>
          onVisibility(event.payload),
        ),
      ),
    ]);
    return () => {
      stopMetrics();
      stopVisibility();
    };
  },
};

/** Browser prototype: plausible changing readings for the bar preview. */
let mockTick = 0;

function mockMetrics(): PerformanceMetrics {
  mockTick += 1;
  const wave = Math.sin(mockTick / 3);
  return {
    cpuPercent: Math.round((31 + wave * 14) * 10) / 10,
    cpuTempC: null,
    gpuPercent: Math.round((46 + Math.cos(mockTick / 4) * 22) * 10) / 10,
    gpuTempC: 58,
    ramPercent: Math.round((64 + wave * 4) * 10) / 10,
    ramUsedBytes: 10.6e9,
    ramTotalBytes: 16.5e9,
    netDownBytesPerSec: 1.8e6 + wave * 0.9e6,
    netUpBytesPerSec: 190e3 + wave * 80e3,
    gatewayLatencyMs: 3,
    fps: null,
    fpsStatus: "disabled",
    capturedAtMs: Date.now(),
  };
}

const mockSnapshot: PerformanceSnapshot = {
  visible: true,
  position: "topRight",
  metrics: mockMetrics(),
};

const mockService: PerformanceService = {
  snapshot: async () => mockSnapshot,
  ready: async () => undefined,
  subscribe: async (onMetrics, onVisibility) => {
    onVisibility({ visible: true, position: mockSnapshot.position });
    onMetrics(mockSnapshot.metrics!);
    const timer = window.setInterval(() => {
      mockSnapshot.metrics = mockMetrics();
      onMetrics(mockSnapshot.metrics);
    }, 1000);
    return () => window.clearInterval(timer);
  },
};

export const performanceService: PerformanceService = isMockMode
  ? mockService
  : realService;
