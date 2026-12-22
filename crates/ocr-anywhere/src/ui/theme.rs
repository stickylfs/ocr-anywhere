use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, HBRUSH};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

use crate::settings::storage::ThemeMode;

const DWMWA_USE_IMMERSIVE_DARK_MODE: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(20);

#[derive(Debug, Clone, Copy)]
pub struct ThemeColors {
    pub is_dark: bool,
    pub bg_color: COLORREF,
    pub text_color: COLORREF,
    pub card_bg: COLORREF,
    pub input_bg: COLORREF,
}

impl ThemeColors {
    pub fn light() -> Self {
        Self {
            is_dark: false,
            bg_color: COLORREF(0x00F3F3F3),
            text_color: COLORREF(0x001A1A1A),
            card_bg: COLORREF(0x00FFFFFF),
            input_bg: COLORREF(0x00FFFFFF),
        }
    }

    pub fn dark() -> Self {
        Self {
            is_dark: true,
            bg_color: COLORREF(0x00202020),
            text_color: COLORREF(0x00F0F0F0),
            card_bg: COLORREF(0x002C2C2C),
            input_bg: COLORREF(0x00333333),
        }
    }

    pub fn create_bg_brush(&self) -> HBRUSH {
        unsafe { CreateSolidBrush(self.bg_color) }
    }

    pub fn create_card_brush(&self) -> HBRUSH {
        unsafe { CreateSolidBrush(self.card_bg) }
    }
}

/// Whether Windows is set to the dark app theme.
fn is_system_dark_mode() -> bool {
    let mut light: u32 = 1;
    let mut size = std::mem::size_of::<u32>() as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut light as *mut u32).cast()),
            Some(&mut size),
        )
    };
    read.is_ok() && light == 0
}

pub fn get_effective_theme(mode: ThemeMode) -> ThemeColors {
    let dark = match mode {
        ThemeMode::System => is_system_dark_mode(),
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
    };
    if dark {
        ThemeColors::dark()
    } else {
        ThemeColors::light()
    }
}

pub fn apply_theme_to_window(hwnd: HWND, is_dark: bool) {
    unsafe {
        let val = i32::from(is_dark);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &val as *const _ as *const std::ffi::c_void,
            4,
        );
    }
}
