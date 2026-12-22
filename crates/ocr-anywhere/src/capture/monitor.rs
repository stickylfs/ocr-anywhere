use windows::Win32::Foundation::{BOOL, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, HDC, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, MONITORINFOF_PRIMARY};

use crate::settings::storage::MonitorTarget;

#[derive(Debug, Clone, Copy)]
pub struct MonitorInfo {
    pub handle: HMONITOR,
    pub rect: RECT,
    pub is_primary: bool,
}

pub fn get_all_monitors() -> Vec<MonitorInfo> {
    unsafe extern "system" fn enum_proc(
        handle: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let monitors = &mut *(lparam.0 as *mut Vec<MonitorInfo>);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(handle, &mut info).as_bool() {
            monitors.push(MonitorInfo {
                handle,
                rect: info.rcMonitor,
                is_primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
        BOOL(1)
    }

    let mut monitors = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_proc),
            LPARAM(&mut monitors as *mut Vec<MonitorInfo> as isize),
        );
    }
    monitors
}

/// The monitor to capture: the first one when `target` does not exist.
pub fn get_target_monitor(target: &MonitorTarget) -> Option<MonitorInfo> {
    let monitors = get_all_monitors();
    let selected = match target {
        MonitorTarget::Cursor => {
            let mut cursor = POINT::default();
            let under_cursor = unsafe {
                let _ = GetCursorPos(&mut cursor);
                MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
            };
            monitors.iter().find(|m| m.handle == under_cursor)
        }
        MonitorTarget::Primary => monitors.iter().find(|m| m.is_primary),
        MonitorTarget::Index(index) => monitors.get(*index),
    };
    selected.or(monitors.first()).copied()
}
