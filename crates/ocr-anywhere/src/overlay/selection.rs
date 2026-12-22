use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AlphaBlend, BeginPaint, BitBlt, CreateCompatibleDC, CreateSolidBrush, DeleteDC, DeleteObject,
    EndPaint, FillRect, InvalidateRect, PatBlt, SelectObject, ValidateRect, AC_SRC_OVER, BLACKNESS,
    BLENDFUNCTION, HBITMAP, HBRUSH, HDC, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, SetFocus, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, LoadCursorW,
    PostQuitMessage, RegisterClassExW, SetCursor, SetForegroundWindow, SetWindowPos, ShowWindow,
    TranslateMessage, CREATESTRUCTW, HICON, HWND_TOPMOST, IDC_CROSS, MSG, SWP_SHOWWINDOW, SW_SHOW,
    WA_INACTIVE, WM_ACTIVATE, WM_CAPTURECHANGED, WM_CREATE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN, WM_SETCURSOR,
    WNDCLASSEXW, WNDCLASS_STYLES, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::capture::screen::ScreenBitmap;

const OVERLAY_CLASS_NAME: PCWSTR = w!("OCRAnywhere_OverlayClass");

/// Selections smaller than this (in pixels) are treated as accidental clicks.
const MIN_SELECTION: i32 = 4;

/// Darkening applied outside the selection (0-255).
const DIM_ALPHA: u8 = 110;

/// Selection border color (BGR).
const BORDER_COLOR: COLORREF = COLORREF(0x00EB_8000);

/// Thickness of the selection border, half of it outside the selection.
const BORDER: i32 = 2;

struct OverlayState<'a> {
    frame: &'a ScreenBitmap,
    /// `frame`, darkened once: painting only copies from one or the other.
    dimmed: ScreenBitmap,
    start_pt: Option<POINT>,
    current_pt: Option<POINT>,
    /// Selection on the screen since the last paint (`None` before the first).
    painted: Option<RECT>,
    is_dragging: bool,
    selection_result: Option<RECT>,
    /// Set once the window is being destroyed (destruction itself sends
    /// `WM_ACTIVATE`, which must not trigger a second `DestroyWindow`).
    closing: bool,
}

impl OverlayState<'_> {
    /// Closes the overlay exactly once.
    unsafe fn close(&mut self, hwnd: HWND) {
        if !self.closing {
            self.closing = true;
            let _ = DestroyWindow(hwnd);
        }
    }

    /// Current selection in window coordinates, clamped to the frame.
    fn selection(&self) -> Option<RECT> {
        let (s, c) = (self.start_pt?, self.current_pt?);
        let (w, h) = (self.frame.width, self.frame.height);
        Some(RECT {
            left: s.x.min(c.x).clamp(0, w),
            top: s.y.min(c.y).clamp(0, h),
            right: s.x.max(c.x).clamp(0, w),
            bottom: s.y.max(c.y).clamp(0, h),
        })
    }
}

/// `rect` grown (or shrunk, when negative) by `by` pixels.
fn inflate(rect: &RECT, by: i32) -> RECT {
    RECT {
        left: rect.left - by,
        top: rect.top - by,
        right: rect.right + by,
        bottom: rect.bottom + by,
    }
}

fn point_from_lparam(lparam: LPARAM) -> POINT {
    POINT {
        x: (lparam.0 & 0xFFFF) as i16 as i32,
        y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    }
}

/// Copies `frame` darkened.
fn dim(frame: &ScreenBitmap) -> Result<ScreenBitmap, String> {
    let (w, h) = (frame.width, frame.height);
    ScreenBitmap::draw(w, h, |dc, _| unsafe {
        // Black, then the frame blended with the rest of the opacity.
        let _ = PatBlt(dc, 0, 0, w, h, BLACKNESS);
        let source = CreateCompatibleDC(dc);
        let old = SelectObject(source, frame.handle);
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255 - DIM_ALPHA,
            AlphaFormat: 0,
        };
        let blended = AlphaBlend(dc, 0, 0, w, h, source, 0, 0, w, h, blend).ok();
        SelectObject(source, old);
        let _ = DeleteDC(source);
        blended
    })
}

/// Shows a full-screen selection overlay over the frozen `frame` and runs a
/// modal message loop until the user drags a rectangle or cancels (Esc,
/// right-click, switching windows).
///
/// `monitor` is the screen area `frame` was taken from. Returns the selected
/// region in monitor-relative coordinates.
pub fn run_selection_overlay(frame: &ScreenBitmap, monitor: &RECT) -> Option<RECT> {
    let dimmed = dim(frame).ok()?;
    unsafe {
        let hinstance = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();

        let wnd_class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: WNDCLASS_STYLES(0),
            lpfnWndProc: Some(overlay_wnd_proc),
            hInstance: hinstance.into(),
            hIcon: HICON::default(),
            hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
            hbrBackground: HBRUSH::default(),
            lpszClassName: OVERLAY_CLASS_NAME,
            ..Default::default()
        };
        // Fails harmlessly with ERROR_CLASS_ALREADY_EXISTS after the first capture.
        let _ = RegisterClassExW(&wnd_class);

        let state_ptr = Box::into_raw(Box::new(OverlayState {
            frame,
            dimmed,
            start_pt: None,
            current_pt: None,
            painted: None,
            is_dragging: false,
            selection_result: None,
            closing: false,
        }));

        let hwnd = match CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            OVERLAY_CLASS_NAME,
            w!("OCR Anywhere Selection"),
            WS_POPUP,
            monitor.left,
            monitor.top,
            frame.width,
            frame.height,
            HWND::default(),
            None,
            hinstance,
            Some(state_ptr as *const _),
        ) {
            Ok(h) => h,
            Err(_) => {
                drop(Box::from_raw(state_ptr));
                return None;
            }
        };

        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            monitor.left,
            monitor.top,
            frame.width,
            frame.height,
            SWP_SHOWWINDOW,
        );
        let _ = ShowWindow(hwnd, SW_SHOW);
        // Take keyboard focus so Esc reaches the overlay instead of the app below.
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let state = Box::from_raw(state_ptr);
        state.selection_result
    }
}

/// Repaints what changed since the last paint: the border of both selections
/// and the area only one of them covers.
unsafe fn invalidate_selection(hwnd: HWND, state: &OverlayState) {
    let (Some(old), Some(new)) = (state.painted, state.selection()) else {
        let _ = InvalidateRect(hwnd, None, false);
        return;
    };
    let changed = RECT {
        left: old.left.min(new.left),
        top: old.top.min(new.top),
        right: old.right.max(new.right),
        bottom: old.bottom.max(new.bottom),
    };
    let unchanged = RECT {
        left: old.left.max(new.left),
        top: old.top.max(new.top),
        right: old.right.min(new.right),
        bottom: old.bottom.min(new.bottom),
    };
    let _ = InvalidateRect(hwnd, Some(&inflate(&changed, BORDER)), false);
    let unchanged = inflate(&unchanged, -BORDER);
    if unchanged.left < unchanged.right && unchanged.top < unchanged.bottom {
        let _ = ValidateRect(hwnd, Some(&unchanged));
    }
}

/// Draws the overlay. Every pixel is drawn once, so no back buffer is needed
/// to avoid flicker; Windows clips the copies to the invalidated area.
unsafe fn paint(hwnd: HWND, state: &mut OverlayState) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    draw(hdc, state.frame, &state.dimmed, state.selection());
    let _ = EndPaint(hwnd, &ps);
    // Nothing selected yet is an empty selection.
    state.painted = Some(state.selection().unwrap_or_default());
}

unsafe fn draw(hdc: HDC, frame: &ScreenBitmap, dimmed: &ScreenBitmap, selection: Option<RECT>) {
    let (w, h) = (frame.width, frame.height);
    let source = CreateCompatibleDC(hdc);
    let copy = |bitmap: HBITMAP, left: i32, top: i32, right: i32, bottom: i32| {
        if left < right && top < bottom {
            let old = SelectObject(source, bitmap);
            let _ = BitBlt(
                hdc,
                left,
                top,
                right - left,
                bottom - top,
                source,
                left,
                top,
                SRCCOPY,
            );
            SelectObject(source, old);
        }
    };

    if let Some(r) = selection {
        let outer = RECT {
            left: r.left - BORDER / 2,
            top: r.top - BORDER / 2,
            right: r.right,
            bottom: r.bottom,
        };
        copy(dimmed.handle, 0, 0, w, outer.top);
        copy(dimmed.handle, 0, outer.bottom, w, h);
        copy(dimmed.handle, 0, outer.top, outer.left, outer.bottom);
        copy(dimmed.handle, outer.right, outer.top, w, outer.bottom);

        let brush = CreateSolidBrush(BORDER_COLOR);
        let inner = inflate(&outer, -BORDER);
        if inner.left < inner.right && inner.top < inner.bottom {
            let (o, i) = (outer, inner);
            for edge in [
                RECT { bottom: i.top, ..o },
                RECT { top: i.bottom, ..o },
                RECT {
                    top: i.top,
                    bottom: i.bottom,
                    right: i.left,
                    ..o
                },
                RECT {
                    top: i.top,
                    bottom: i.bottom,
                    left: i.right,
                    ..o
                },
            ] {
                FillRect(hdc, &edge, brush);
            }
            copy(frame.handle, i.left, i.top, i.right, i.bottom);
        } else {
            FillRect(hdc, &outer, brush);
        }
        let _ = DeleteObject(brush);
    } else {
        copy(dimmed.handle, 0, 0, w, h);
    }
    let _ = DeleteDC(source);
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_ptr: *mut OverlayState = crate::get_window_userdata(hwnd);

    match msg {
        WM_CREATE => {
            let create_struct = lparam.0 as *const CREATESTRUCTW;
            if let Some(cs) = create_struct.as_ref() {
                crate::set_window_userdata(hwnd, cs.lpCreateParams as *mut OverlayState);
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let _ = SetCursor(LoadCursorW(None, IDC_CROSS).unwrap_or_default());
            LRESULT(1)
        }
        // The whole client area is painted in WM_PAINT.
        WM_ERASEBKGND => LRESULT(1),
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE.0 as usize {
                if let Some(state) = state_ptr.as_mut() {
                    state.close(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            if let Some(state) = state_ptr.as_mut() {
                state.close(hwnd);
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            // Cancel when the user switches to another window (Alt+Tab, Win key...).
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                if let Some(state) = state_ptr.as_mut() {
                    state.close(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if let Some(state) = state_ptr.as_mut() {
                let pt = point_from_lparam(lparam);
                state.start_pt = Some(pt);
                state.current_pt = Some(pt);
                state.is_dragging = true;
                SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if let Some(state) = state_ptr.as_mut() {
                if state.is_dragging {
                    state.current_pt = Some(point_from_lparam(lparam));
                    invalidate_selection(hwnd, state);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if let Some(state) = state_ptr.as_mut() {
                if state.is_dragging {
                    state.is_dragging = false;
                    state.current_pt = Some(point_from_lparam(lparam));
                    state.selection_result = state.selection().filter(|r| {
                        r.right - r.left >= MIN_SELECTION && r.bottom - r.top >= MIN_SELECTION
                    });
                    if GetCapture() == hwnd {
                        let _ = ReleaseCapture();
                    }
                    state.close(hwnd);
                }
                // A button release without a press on the overlay (mouse already
                // down when it appeared) is ignored.
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            // Mouse capture stolen mid-drag (e.g. by a system dialog): cancel.
            if let Some(state) = state_ptr.as_mut() {
                if state.is_dragging && HWND(lparam.0 as *mut _) != hwnd {
                    state.is_dragging = false;
                    state.close(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            if let Some(state) = state_ptr.as_mut() {
                paint(hwnd, state);
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_DESTROY => {
            crate::clear_window_userdata(hwnd);
            // Ends the modal loop in `run_selection_overlay`.
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
