//! Dynamic client for the official Intel PresentMon Service (`PresentMonAPI2.dll`).
//!
//! Loads `PresentMonAPI2.dll` at runtime without static linking or elevation.
//! If the service is not installed or not running, `try_start` returns `None`
//! so the caller can fall back to the bundled PresentMon CLI.

use super::fps::{FpsReading, FpsStatus};

#[cfg(target_os = "windows")]
mod imp {
  use super::*;
  use std::ffi::c_void;
  use std::path::PathBuf;
  use std::time::Instant;
  use windows::Win32::Foundation::{FreeLibrary, HMODULE};
  use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
  use windows::core::{PCSTR, PCWSTR};

  const PM_STATUS_SUCCESS: i32 = 0;
  // PM_METRIC_PRESENTED_FPS = 11, PM_METRIC_DISPLAYED_FPS = 12
  const PM_METRIC_DISPLAYED_FPS: u32 = 12;
  // PM_STAT_AVG = 1
  const PM_STAT_AVG: u32 = 1;

  type PmSessionHandle = *mut c_void;
  type PmQueryHandle = *mut c_void;

  #[repr(C)]
  #[derive(Clone, Copy)]
  struct PmQueryElement {
    metric: u32,
    stat: u32,
    device_id: u32,
    array_index: u32,
    data_offset: u64,
    data_size: u64,
  }

  type FnOpenSession = unsafe extern "C" fn(*mut PmSessionHandle) -> i32;
  type FnCloseSession = unsafe extern "C" fn(PmSessionHandle) -> i32;
  type FnStartTrackingProcess = unsafe extern "C" fn(PmSessionHandle, u32) -> i32;
  type FnStopTrackingProcess = unsafe extern "C" fn(PmSessionHandle, u32) -> i32;
  type FnRegisterDynamicQuery = unsafe extern "C" fn(
    PmSessionHandle,
    *mut PmQueryHandle,
    *mut PmQueryElement,
    u64,
    f64,
    f64,
  ) -> i32;
  type FnFreeDynamicQuery = unsafe extern "C" fn(PmQueryHandle) -> i32;
  type FnPollDynamicQuery =
    unsafe extern "C" fn(PmQueryHandle, u32, *mut u8, *mut u32) -> i32;

  struct ApiTable {
    module: HMODULE,
    open_session: FnOpenSession,
    close_session: FnCloseSession,
    start_tracking: FnStartTrackingProcess,
    stop_tracking: FnStopTrackingProcess,
    register_query: FnRegisterDynamicQuery,
    free_query: FnFreeDynamicQuery,
    poll_query: FnPollDynamicQuery,
  }

  unsafe impl Send for ApiTable {}

  impl ApiTable {
    fn load() -> Option<Self> {
      let candidates = [
        PathBuf::from(r"C:\Program Files\Intel\PresentMon\PresentMonAPI2.dll"),
        PathBuf::from(r"C:\Program Files\Intel\PresentMon\SDK\PresentMonAPI2.dll"),
        PathBuf::from("PresentMonAPI2.dll"),
      ];

      let mut module = None;
      for path in &candidates {
        if path.is_absolute() && !path.is_file() {
          continue;
        }
        let wide: Vec<u16> = path
          .as_os_str()
          .to_string_lossy()
          .encode_utf16()
          .chain(std::iter::once(0))
          .collect();
        if let Ok(handle) = unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) } {
          if !handle.is_invalid() {
            module = Some(handle);
            break;
          }
        }
      }
      let module = module?;

      unsafe fn sym<T>(module: HMODULE, name: &[u8]) -> Option<T> {
        let addr = unsafe { GetProcAddress(module, PCSTR(name.as_ptr())) }?;
        Some(unsafe { std::mem::transmute_copy(&addr) })
      }

      let Some(open_session) = (unsafe { sym::<FnOpenSession>(module, b"pmOpenSession\0") }) else {
        let _ = unsafe { FreeLibrary(module) };
        return None;
      };
      let Some(close_session) = (unsafe { sym::<FnCloseSession>(module, b"pmCloseSession\0") }) else {
        let _ = unsafe { FreeLibrary(module) };
        return None;
      };
      let Some(start_tracking) =
        (unsafe { sym::<FnStartTrackingProcess>(module, b"pmStartTrackingProcess\0") })
      else {
        let _ = unsafe { FreeLibrary(module) };
        return None;
      };
      let Some(stop_tracking) =
        (unsafe { sym::<FnStopTrackingProcess>(module, b"pmStopTrackingProcess\0") })
      else {
        let _ = unsafe { FreeLibrary(module) };
        return None;
      };
      let Some(register_query) =
        (unsafe { sym::<FnRegisterDynamicQuery>(module, b"pmRegisterDynamicQuery\0") })
      else {
        let _ = unsafe { FreeLibrary(module) };
        return None;
      };
      let Some(free_query) = (unsafe { sym::<FnFreeDynamicQuery>(module, b"pmFreeDynamicQuery\0") })
      else {
        let _ = unsafe { FreeLibrary(module) };
        return None;
      };
      let Some(poll_query) = (unsafe { sym::<FnPollDynamicQuery>(module, b"pmPollDynamicQuery\0") })
      else {
        let _ = unsafe { FreeLibrary(module) };
        return None;
      };

      Some(Self {
        module,
        open_session,
        close_session,
        start_tracking,
        stop_tracking,
        register_query,
        free_query,
        poll_query,
      })
    }
  }

  impl Drop for ApiTable {
    fn drop(&mut self) {
      let _ = unsafe { FreeLibrary(self.module) };
    }
  }

  pub struct PresentMonServiceProvider {
    api: ApiTable,
    session: PmSessionHandle,
    query: PmQueryHandle,
    pid: u32,
    data_offset: usize,
    blob_size: usize,
    started_at: Instant,
    status: FpsStatus,
  }

  unsafe impl Send for PresentMonServiceProvider {}

  impl PresentMonServiceProvider {
    pub fn try_start(pid: u32) -> Option<Self> {
      let api = ApiTable::load()?;
      let mut session: PmSessionHandle = std::ptr::null_mut();
      let status = unsafe { (api.open_session)(&mut session) };
      if status != PM_STATUS_SUCCESS || session.is_null() {
        log::warn!("performance: PresentMon Service pmOpenSession failed ({status})");
        return None;
      }

      let track_status = unsafe { (api.start_tracking)(session, pid) };
      if track_status != PM_STATUS_SUCCESS {
        log::warn!("performance: PresentMon Service pmStartTrackingProcess({pid}) failed ({track_status})");
        let _ = unsafe { (api.close_session)(session) };
        return None;
      }

      let mut element = PmQueryElement {
        metric: PM_METRIC_DISPLAYED_FPS,
        stat: PM_STAT_AVG,
        device_id: 0,
        array_index: 0,
        data_offset: 0,
        data_size: 0,
      };
      let mut query: PmQueryHandle = std::ptr::null_mut();
      let reg_status =
        unsafe { (api.register_query)(session, &mut query, &mut element, 1, 1000.0, 0.0) };
      if reg_status != PM_STATUS_SUCCESS || query.is_null() {
        log::warn!("performance: PresentMon Service pmRegisterDynamicQuery failed ({reg_status})");
        let _ = unsafe { (api.stop_tracking)(session, pid) };
        let _ = unsafe { (api.close_session)(session) };
        return None;
      }

      let data_offset = element.data_offset as usize;
      let data_size = (element.data_size as usize).max(std::mem::size_of::<f64>());
      let blob_size = data_offset + data_size;

      log::info!("performance: PresentMon Service connected for pid={pid}");
      Some(Self {
        api,
        session,
        query,
        pid,
        data_offset,
        blob_size,
        started_at: Instant::now(),
        status: FpsStatus::Starting,
      })
    }

    pub fn sample(&mut self) -> FpsReading {
      let mut buffer = vec![0u8; self.blob_size.max(64)];
      let mut num_blobs: u32 = 1;
      let status = unsafe {
        (self.api.poll_query)(self.query, self.pid, buffer.as_mut_ptr(), &mut num_blobs)
      };
      if status != PM_STATUS_SUCCESS {
        self.status = FpsStatus::Unavailable;
        return FpsReading { fps: None, status: self.status };
      }
      if num_blobs == 0 || buffer.len() < self.data_offset + std::mem::size_of::<f64>() {
        self.status = if self.started_at.elapsed() < std::time::Duration::from_secs(1) {
          FpsStatus::Starting
        } else {
          FpsStatus::NoFrames
        };
        return FpsReading { fps: None, status: self.status };
      }

      let bytes: [u8; 8] = buffer[self.data_offset..self.data_offset + 8]
        .try_into()
        .unwrap_or([0; 8]);
      let fps = f64::from_ne_bytes(bytes);
      if fps.is_finite() && fps > 0.0 {
        self.status = FpsStatus::Running;
        FpsReading { fps: Some(fps), status: FpsStatus::Running }
      } else {
        self.status = if self.started_at.elapsed() < std::time::Duration::from_secs(1) {
          FpsStatus::Starting
        } else {
          FpsStatus::NoFrames
        };
        FpsReading { fps: None, status: self.status }
      }
    }

    pub fn stop(&mut self) {
      if !self.query.is_null() {
        let _ = unsafe { (self.api.free_query)(self.query) };
        self.query = std::ptr::null_mut();
      }
      if !self.session.is_null() {
        let _ = unsafe { (self.api.stop_tracking)(self.session, self.pid) };
        let _ = unsafe { (self.api.close_session)(self.session) };
        self.session = std::ptr::null_mut();
      }
      self.status = FpsStatus::Unavailable;
    }
  }

  impl Drop for PresentMonServiceProvider {
    fn drop(&mut self) {
      self.stop();
    }
  }
}

#[cfg(not(target_os = "windows"))]
mod imp {
  use super::*;

  pub struct PresentMonServiceProvider;

  impl PresentMonServiceProvider {
    pub fn try_start(_pid: u32) -> Option<Self> {
      None
    }

    pub fn sample(&mut self) -> FpsReading {
      FpsReading { fps: None, status: FpsStatus::Unavailable }
    }

    pub fn stop(&mut self) {}
  }
}

pub use imp::PresentMonServiceProvider;
