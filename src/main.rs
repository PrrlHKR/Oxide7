#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(dead_code)]
mod accent; mod app; mod config; mod demo; mod dialog; mod flip; mod gfx; mod jump; mod keys; mod popup; mod preview; mod shell; mod skin; mod startdata; mod startmenu; mod sys; mod tasks; mod theme; mod tray; mod util;
use windows::core::*;
use windows::Win32::Foundation::*;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let has = |n: &str| args.iter().any(|a| a == n);
    let val = |n: &str| args.iter().skip_while(|a| *a != n).nth(1).cloned();
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if let Some(p) = val("--watchdog").and_then(|p| p.parse().ok()) { return shell::watchdog(p); }
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        if has("--restore") { return shell::restore_explorer(); }
        if let Some(d) = val("--preview") { return preview::run(&d); }
        if let Some(f) = val("--icon") { return preview::icon(&f); }
        if let Some(d) = val("--demo") { return demo::run(&d); }
        // A second copy would fight the first over the tray.
        let m = windows::Win32::System::Threading::CreateMutexW(None, true, w!("Local\\Oxide7SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS || m.is_err() { return; }
        app::run(has("--test"), val("--timeout").and_then(|v| v.parse().ok()), true);
    }
}
