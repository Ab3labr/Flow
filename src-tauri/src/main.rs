// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
  if std::env::args().nth(1).as_deref() == Some("--fps-watchdog") {
    float_lib::performance::fps_watchdog_main();
    return;
  }
  float_lib::run();
}
