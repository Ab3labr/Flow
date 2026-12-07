//! Metric model and production collectors for the Performance Bar.
//!
//! Calculation is pure and unit-tested; the Windows collectors only translate
//! OS counters into the model. Missing sensors are represented as `None` (the
//! frontend hides that group), never as fabricated values.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CpuTimes {
  pub idle: u64,
  /// Kernel time includes idle time (Windows `GetSystemTimes` semantics).
  pub kernel: u64,
  pub user: u64,
}

/// System-wide CPU utilization from two `GetSystemTimes` samples.
pub fn cpu_usage_percent(previous: CpuTimes, current: CpuTimes) -> Option<f64> {
  let idle = current.idle.checked_sub(previous.idle)?;
  let kernel = current.kernel.checked_sub(previous.kernel)?;
  let user = current.user.checked_sub(previous.user)?;
  let total = kernel.checked_add(user)?;
  if total == 0 {
    return None;
  }
  let busy = total.saturating_sub(idle);
  Some((busy as f64 / total as f64 * 100.0).clamp(0.0, 100.0))
}

pub fn memory_usage_percent(total_bytes: u64, available_bytes: u64) -> Option<f64> {
  if total_bytes == 0 || available_bytes > total_bytes {
    return None;
  }
  Some(
    ((total_bytes - available_bytes) as f64 / total_bytes as f64 * 100.0).clamp(0.0, 100.0),
  )
}

pub fn memory_used_bytes(total_bytes: u64, available_bytes: u64) -> Option<u64> {
  if total_bytes == 0 || available_bytes > total_bytes {
    return None;
  }
  Some(total_bytes - available_bytes)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkCounters {
  pub in_octets: u64,
  pub out_octets: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NetworkRates {
  pub down_bytes_per_sec: f64,
  pub up_bytes_per_sec: f64,
}

/// Octet-counter deltas. A decrease means the interface counter reset (adapter
/// reconnect, VPN switch); return `None` for that tick instead of a huge spike.
pub fn network_rates(
  previous: NetworkCounters,
  current: NetworkCounters,
  elapsed: Duration,
) -> Option<NetworkRates> {
  let seconds = elapsed.as_secs_f64();
  if seconds <= 0.0 {
    return None;
  }
  let down = current.in_octets.checked_sub(previous.in_octets)? as f64 / seconds;
  let up = current.out_octets.checked_sub(previous.out_octets)? as f64 / seconds;
  if !down.is_finite() || !up.is_finite() {
    return None;
  }
  Some(NetworkRates {
    down_bytes_per_sec: down.max(0.0),
    up_bytes_per_sec: up.max(0.0),
  })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuSummary {
  /// Busiest engine; this is the Task Manager-style headline.
  pub max_percent: f64,
  /// Sum of all engines, diagnostics only (can exceed 100% on some drivers).
  pub total_percent: f64,
  pub engines: usize,
}

/// Aggregate PDH GPU engine samples. Invalid/disconnected instances are
/// ignored; an empty set means the counters are unavailable.
pub fn summarize_gpu_utilization(values: impl IntoIterator<Item = f64>) -> Option<GpuSummary> {
  let mut count = 0usize;
  let mut max = 0.0f64;
  let mut total = 0.0f64;
  for value in values {
    if !value.is_finite() || value < 0.0 {
      continue;
    }
    let value = value.min(100.0);
    count += 1;
    max = max.max(value);
    total += value;
  }
  (count > 0).then_some(GpuSummary {
    max_percent: max,
    total_percent: total,
    engines: count,
  })
}

/// Payload emitted to the bar. `None` means "unavailable on this PC"; the UI
/// hides that group rather than showing a fake zero.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerformanceMetrics {
  pub cpu_percent: Option<f64>,
  /// Reserved for the future provider; always `None` in Phase B.
  pub cpu_temp_c: Option<f64>,
  pub gpu_percent: Option<f64>,
  pub gpu_temp_c: Option<f64>,
  pub ram_percent: Option<f64>,
  pub ram_used_bytes: Option<u64>,
  pub ram_total_bytes: Option<u64>,
  pub net_down_bytes_per_sec: Option<f64>,
  pub net_up_bytes_per_sec: Option<f64>,
  /// Local default-gateway ICMP round trip, never an internet/game ping.
  pub gateway_latency_ms: Option<u32>,
  /// Actual FPS for supported foreground games when the optional PresentMon
  /// provider is active; `None` means unavailable, never a fabricated value.
  pub fps: Option<f64>,
  /// Clear unavailable/permission/starting/running status; no frame content.
  pub fps_status: super::fps::FpsStatus,
  pub captured_at_ms: u64,
}

impl PerformanceMetrics {
  fn empty(captured_at_ms: u64) -> Self {
    Self {
      cpu_percent: None,
      cpu_temp_c: None,
      gpu_percent: None,
      gpu_temp_c: None,
      ram_percent: None,
      ram_used_bytes: None,
      ram_total_bytes: None,
      net_down_bytes_per_sec: None,
      net_up_bytes_per_sec: None,
      gateway_latency_ms: None,
      fps: None,
      fps_status: super::fps::FpsStatus::Disabled,
      captured_at_ms,
    }
  }
}

pub fn now_ms() -> u64 {
  std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .map(|duration| duration.as_millis() as u64)
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn cpu_usage_subtracts_idle_from_kernel_plus_user() {
    let previous = CpuTimes {
      idle: 100,
      kernel: 300,
      user: 200,
    };
    let current = CpuTimes {
      idle: 150,
      kernel: 390,
      user: 260,
    };
    // total delta 150, idle delta 50 -> 100/150 busy.
    let value = cpu_usage_percent(previous, current).unwrap();
    assert!((value - 66.666_666).abs() < 0.001);
  }

  #[test]
  fn cpu_usage_rejects_the_first_or_backwards_sample() {
    let sample = CpuTimes {
      idle: 10,
      kernel: 20,
      user: 30,
    };
    assert_eq!(cpu_usage_percent(sample, sample), None);
    assert_eq!(
      cpu_usage_percent(
        CpuTimes {
          idle: 20,
          kernel: 40,
          user: 60
        },
        sample
      ),
      None
    );
  }

  #[test]
  fn all_idle_is_zero_percent() {
    let previous = CpuTimes {
      idle: 100,
      kernel: 100,
      user: 100,
    };
    let current = CpuTimes {
      idle: 200,
      kernel: 200,
      user: 100,
    };
    assert_eq!(cpu_usage_percent(previous, current), Some(0.0));
  }

  #[test]
  fn memory_uses_used_over_total_and_rejects_bad_input() {
    assert_eq!(memory_usage_percent(16_000, 4_000), Some(75.0));
    assert_eq!(memory_used_bytes(16_000, 4_000), Some(12_000));
    assert_eq!(memory_usage_percent(0, 0), None);
    assert_eq!(memory_usage_percent(100, 200), None);
  }

  #[test]
  fn network_rates_are_octet_deltas_per_second() {
    let previous = NetworkCounters {
      in_octets: 1_000,
      out_octets: 500,
    };
    let current = NetworkCounters {
      in_octets: 3_000,
      out_octets: 1_500,
    };
    let rates = network_rates(previous, current, Duration::from_secs(2)).unwrap();
    assert_eq!(rates.down_bytes_per_sec, 1_000.0);
    assert_eq!(rates.up_bytes_per_sec, 500.0);
  }

  #[test]
  fn network_counter_reset_is_unavailable_not_a_spike() {
    let previous = NetworkCounters {
      in_octets: 10_000,
      out_octets: 5_000,
    };
    let current = NetworkCounters {
      in_octets: 100,
      out_octets: 50,
    };
    assert_eq!(network_rates(previous, current, Duration::from_secs(1)), None);
    assert_eq!(
      network_rates(previous, current, Duration::from_secs(0)),
      None
    );
  }

  #[test]
  fn gpu_aggregation_uses_the_busiest_engine_as_headline() {
    let summary = summarize_gpu_utilization([12.0, 48.0, 0.0, 3.5]).unwrap();
    assert_eq!(summary.max_percent, 48.0);
    assert_eq!(summary.total_percent, 63.5);
    assert_eq!(summary.engines, 4);
  }

  #[test]
  fn gpu_aggregation_ignores_invalid_values_and_missing_counters() {
    assert_eq!(
      summarize_gpu_utilization([f64::NAN, -1.0, f64::INFINITY]),
      None
    );
    let mixed = summarize_gpu_utilization([f64::NAN, 20.0]).unwrap();
    assert_eq!(mixed.engines, 1);
    assert_eq!(mixed.max_percent, 20.0);
    assert_eq!(summarize_gpu_utilization(std::iter::empty()), None);
  }

  #[test]
  fn gpu_values_are_clamped_to_a_percentage() {
    let summary = summarize_gpu_utilization([140.0]).unwrap();
    assert_eq!(summary.max_percent, 100.0);
    assert_eq!(summary.total_percent, 100.0);
  }
}

#[cfg(target_os = "windows")]
pub use imp::Collector;

#[cfg(not(target_os = "windows"))]
pub use stub::Collector;

#[cfg(not(target_os = "windows"))]
mod stub {
  use super::PerformanceMetrics;

  pub struct Collector;

  impl Collector {
    pub fn new() -> Self {
      Self
    }

    pub fn prime(&mut self) {}

    pub fn sample(&mut self) -> PerformanceMetrics {
      PerformanceMetrics::empty(super::now_ms())
    }
  }
}

#[cfg(target_os = "windows")]
mod imp {
  use super::*;
  use std::ffi::c_void;
  use std::mem::size_of;
  use std::ptr::null_mut;
  use std::time::Instant;
  use windows::core::{PCSTR, PCWSTR};
  use windows::Win32::Foundation::{FreeLibrary, ERROR_SUCCESS, FILETIME, HMODULE};
  use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, GetIpForwardTable2, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho,
    ICMP_ECHO_REPLY, IP_SUCCESS, MIB_IF_TABLE2, MIB_IPFORWARD_TABLE2,
  };
  use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
  use windows::Win32::Networking::WinSock::AF_INET;
  use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
  use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
  };
  use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
  use windows::Win32::System::Threading::GetSystemTimes;

  /// Refresh the default route periodically so VPNs and adapter changes are
  /// picked up without restarting the bar.
  const ROUTE_REFRESH: Duration = Duration::from_secs(30);
  /// Gateway latency is deliberately slower than the main metrics.
  const LATENCY_INTERVAL: Duration = Duration::from_secs(5);
  const LATENCY_TIMEOUT_MS: u32 = 600;
  const PDH_COUNTER: &str = "\\GPU Engine(*)\\Utilization Percentage";

  fn filetime_ticks(value: FILETIME) -> u64 {
    ((value.dwHighDateTime as u64) << 32) | value.dwLowDateTime as u64
  }

  fn read_cpu_times() -> Option<CpuTimes> {
    unsafe {
      let mut idle = FILETIME::default();
      let mut kernel = FILETIME::default();
      let mut user = FILETIME::default();
      GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()?;
      Some(CpuTimes {
        idle: filetime_ticks(idle),
        kernel: filetime_ticks(kernel),
        user: filetime_ticks(user),
      })
    }
  }

  fn read_memory() -> (Option<f64>, Option<u64>, Option<u64>) {
    unsafe {
      let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
      };
      if GlobalMemoryStatusEx(&mut status).is_err() {
        return (None, None, None);
      }
      (
        memory_usage_percent(status.ullTotalPhys, status.ullAvailPhys),
        memory_used_bytes(status.ullTotalPhys, status.ullAvailPhys),
        Some(status.ullTotalPhys),
      )
    }
  }

  #[derive(Debug, Clone, Copy)]
  struct RouteInfo {
    if_index: u32,
    gateway: u32,
  }

  fn read_default_route() -> Option<RouteInfo> {
    unsafe {
      let mut table: *mut MIB_IPFORWARD_TABLE2 = null_mut();
      if GetIpForwardTable2(AF_INET, &mut table) != ERROR_SUCCESS || table.is_null() {
        return None;
      }
      let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
      let best = rows
        .iter()
        .filter(|row| {
          row.DestinationPrefix.PrefixLength == 0
            && !row.Loopback
            && row.ValidLifetime > 0
            && row.NextHop.si_family == AF_INET
        })
        .min_by_key(|row| row.Metric);
      let route = best.map(|row| RouteInfo {
        if_index: row.InterfaceIndex,
        gateway: row.NextHop.Ipv4.sin_addr.S_un.S_addr,
      });
      FreeMibTable(table as *const c_void);
      route
    }
  }

  fn read_network_counters(if_index: u32) -> Option<NetworkCounters> {
    unsafe {
      let mut table: *mut MIB_IF_TABLE2 = null_mut();
      if GetIfTable2(&mut table) != ERROR_SUCCESS || table.is_null() {
        return None;
      }
      let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
      let counters = rows
        .iter()
        .find(|row| row.InterfaceIndex == if_index && row.OperStatus == IfOperStatusUp)
        .map(|row| NetworkCounters {
          in_octets: row.InOctets,
          out_octets: row.OutOctets,
        });
      FreeMibTable(table as *const c_void);
      counters
    }
  }

  #[repr(C, align(16))]
  struct AlignedReply([u8; 128]);

  fn ping_gateway(gateway: u32) -> Option<u32> {
    unsafe {
      let handle = IcmpCreateFile().ok()?;
      let mut reply = AlignedReply([0u8; 128]);
      let count = IcmpSendEcho(
        handle,
        gateway,
        std::ptr::null(),
        0,
        None,
        reply.0.as_mut_ptr() as *mut c_void,
        reply.0.len() as u32,
        LATENCY_TIMEOUT_MS,
      );
      let result = if count > 0 {
        let reply = &*(reply.0.as_ptr() as *const ICMP_ECHO_REPLY);
        (reply.Status == IP_SUCCESS).then_some(reply.RoundTripTime)
      } else {
        None
      };
      let _ = IcmpCloseHandle(handle);
      result
    }
  }

  struct GpuQuery {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
  }

  impl GpuQuery {
    fn open() -> Option<Self> {
      unsafe {
        let mut query = PDH_HQUERY::default();
        if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
          return None;
        }
        let path: Vec<u16> = PDH_COUNTER.encode_utf16().chain(std::iter::once(0)).collect();
        let mut counter = PDH_HCOUNTER::default();
        if PdhAddEnglishCounterW(query, PCWSTR(path.as_ptr()), 0, &mut counter) != 0 {
          let _ = PdhCloseQuery(query);
          return None;
        }
        // Rate counters need a previous sample before the first value exists.
        let _ = PdhCollectQueryData(query);
        Some(Self { query, counter })
      }
    }

    fn sample(&self) -> Option<GpuSummary> {
      unsafe {
        if PdhCollectQueryData(self.query) != 0 {
          return None;
        }
        let mut size = 0u32;
        let mut count = 0u32;
        let status =
          PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
        if status != PDH_MORE_DATA {
          return None;
        }
        let capacity = (size as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()).max(1);
        let mut items = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); capacity];
        if PdhGetFormattedCounterArrayW(
          self.counter,
          PDH_FMT_DOUBLE,
          &mut size,
          &mut count,
          Some(items.as_mut_ptr()),
        ) != 0
        {
          return None;
        }
        let values = items[..count as usize].iter().filter_map(|item| {
          let status = item.FmtValue.CStatus;
          if status != PDH_CSTATUS_VALID_DATA && status != PDH_CSTATUS_NEW_DATA {
            return None;
          }
          let value = item.FmtValue.Anonymous.doubleValue;
          value.is_finite().then_some(value)
        });
        summarize_gpu_utilization(values)
      }
    }
  }

  impl Drop for GpuQuery {
    fn drop(&mut self) {
      unsafe {
        let _ = PdhCloseQuery(self.query);
      }
    }
  }

  type FnStatus = unsafe extern "system" fn() -> i32;
  type FnCount = unsafe extern "system" fn(*mut u32) -> i32;
  type FnHandle = unsafe extern "system" fn(u32, *mut *mut c_void) -> i32;
  type FnTemperature = unsafe extern "system" fn(*mut c_void, u32, *mut u32) -> i32;

  /// NVIDIA NVML loaded from the system directory at runtime. No driver is
  /// bundled; absence is a normal unavailable state.
  struct Nvml {
    module: HMODULE,
    shutdown: FnStatus,
    devices: Vec<*mut c_void>,
    temperature: FnTemperature,
    initialised: bool,
  }

  impl Nvml {
    fn load() -> Option<Self> {
      unsafe {
        let name: Vec<u16> = "nvml.dll\0".encode_utf16().collect();
        let module = LoadLibraryW(PCWSTR(name.as_ptr())).ok()?;
        let get = |name: &[u8]| -> Option<unsafe extern "system" fn() -> isize> {
          GetProcAddress(module, PCSTR(name.as_ptr()))
        };

        let init: FnStatus = std::mem::transmute(get(b"nvmlInit_v2\0")?);
        let shutdown: FnStatus = std::mem::transmute(get(b"nvmlShutdown\0")?);
        let count: FnCount = std::mem::transmute(get(b"nvmlDeviceGetCount_v2\0")?);
        let handle: FnHandle = std::mem::transmute(get(b"nvmlDeviceGetHandleByIndex_v2\0")?);
        let temperature: FnTemperature =
          std::mem::transmute(get(b"nvmlDeviceGetTemperature\0")?);

        if init() != 0 {
          let _ = FreeLibrary(module);
          return None;
        }

        let mut device_count = 0u32;
        let mut devices = Vec::new();
        if count(&mut device_count) == 0 {
          for index in 0..device_count.min(8) {
            let mut device: *mut c_void = null_mut();
            if handle(index, &mut device) == 0 && !device.is_null() {
              devices.push(device);
            }
          }
        }

        Some(Self {
          module,
          shutdown,
          devices,
          temperature,
          initialised: true,
        })
      }
    }

    fn temperature_c(&self) -> Option<u32> {
      for device in &self.devices {
        let mut temperature = 0u32;
        // 0 = NVML_TEMPERATURE_GPU. A sensor not exposed by the SKU returns
        // NOT_SUPPORTED, which simply leaves the group unavailable.
        let status = unsafe { (self.temperature)(*device, 0, &mut temperature) };
        if status == 0 && (1..=120).contains(&temperature) {
          return Some(temperature);
        }
      }
      None
    }
  }

  impl Drop for Nvml {
    fn drop(&mut self) {
      unsafe {
        if self.initialised {
          let _ = (self.shutdown)();
        }
        let _ = FreeLibrary(self.module);
      }
    }
  }

  pub struct Collector {
    previous_cpu: Option<CpuTimes>,
    previous_network: Option<(NetworkCounters, Instant)>,
    route: Option<RouteInfo>,
    route_at: Option<Instant>,
    gpu: Option<GpuQuery>,
    gpu_attempt_at: Option<Instant>,
    nvml: Option<Nvml>,
    latency: Option<u32>,
    latency_at: Option<Instant>,
  }

  impl Collector {
    pub fn new() -> Self {
      Self {
        previous_cpu: None,
        previous_network: None,
        route: None,
        route_at: None,
        gpu: None,
        gpu_attempt_at: None,
        nvml: None,
        latency: None,
        latency_at: None,
      }
    }

    /// Establish CPU/network baselines, find the route and prime PDH before
    /// the first reading is displayed.
    pub fn prime(&mut self) {
      let now = Instant::now();
      self.previous_cpu = read_cpu_times();
      self.route = read_default_route();
      self.route_at = Some(now);
      self.previous_network = self
        .route
        .and_then(|route| read_network_counters(route.if_index))
        .map(|counters| (counters, now));
      self.gpu = GpuQuery::open();
      self.gpu_attempt_at = Some(now);
      self.nvml = Nvml::load();
      self.latency = None;
      self.latency_at = None;
    }

    pub fn sample(&mut self) -> PerformanceMetrics {
      let now = Instant::now();
      let mut metrics = PerformanceMetrics::empty(now_ms());

      if let Some(current) = read_cpu_times() {
        if let Some(previous) = self.previous_cpu.replace(current) {
          metrics.cpu_percent = cpu_usage_percent(previous, current);
        }
      }

      let (ram_percent, ram_used, ram_total) = read_memory();
      metrics.ram_percent = ram_percent;
      metrics.ram_used_bytes = ram_used;
      metrics.ram_total_bytes = ram_total;

      if self.route.is_none()
        || self
          .route_at
          .is_none_or(|at| now.saturating_duration_since(at) >= ROUTE_REFRESH)
      {
        self.route = read_default_route();
        self.route_at = Some(now);
      }

      if let Some(route) = self.route {
        if let Some(current) = read_network_counters(route.if_index) {
          if let Some((previous, at)) = self.previous_network {
            let elapsed = now.saturating_duration_since(at);
            if let Some(rates) = network_rates(previous, current, elapsed) {
              metrics.net_down_bytes_per_sec = Some(rates.down_bytes_per_sec);
              metrics.net_up_bytes_per_sec = Some(rates.up_bytes_per_sec);
            }
          }
          self.previous_network = Some((current, now));
        } else {
          self.previous_network = None;
          self.route = None;
        }
      }

      if self.gpu.is_none()
        && self
          .gpu_attempt_at
          .is_none_or(|at| now.saturating_duration_since(at) >= ROUTE_REFRESH)
      {
        self.gpu = GpuQuery::open();
        self.gpu_attempt_at = Some(now);
      }
      if let Some(gpu) = &self.gpu {
        match gpu.sample() {
          Some(summary) => metrics.gpu_percent = Some(summary.max_percent),
          None => {
            self.gpu = None;
            self.gpu_attempt_at = Some(now);
          }
        }
      }

      metrics.gpu_temp_c = self
        .nvml
        .as_ref()
        .and_then(|nvml| nvml.temperature_c())
        .map(f64::from);

      if self
        .latency_at
        .is_none_or(|at| now.saturating_duration_since(at) >= LATENCY_INTERVAL)
      {
        self.latency = self.route.and_then(|route| ping_gateway(route.gateway));
        self.latency_at = Some(now);
      }
      metrics.gateway_latency_ms = self.latency;

      metrics
    }
  }
}
