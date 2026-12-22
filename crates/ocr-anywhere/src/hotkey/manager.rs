use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT,
};

use crate::settings::storage::HotkeyConfig;

pub const OCR_HOTKEY_ID: i32 = 1001;

pub struct HotkeyManager {
    hwnd: HWND,
    is_registered: bool,
}

impl HotkeyManager {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            is_registered: false,
        }
    }

    /// Replaces the registered hotkey. Returns `false` when another application
    /// already uses it.
    pub fn register(&mut self, config: &HotkeyConfig) -> bool {
        self.unregister();
        let modifiers = HOT_KEY_MODIFIERS(config.modifiers | MOD_NOREPEAT.0);
        self.is_registered =
            unsafe { RegisterHotKey(self.hwnd, OCR_HOTKEY_ID, modifiers, config.vk_code) }.is_ok();
        self.is_registered
    }

    pub fn unregister(&mut self) {
        if self.is_registered {
            unsafe {
                let _ = UnregisterHotKey(self.hwnd, OCR_HOTKEY_ID);
            }
            self.is_registered = false;
        }
    }
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        self.unregister();
    }
}
