use windows::core::Result as WinResult;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS,
    HBITMAP, HDC, ROP_CODE, SRCCOPY,
};

/// A GDI bitmap compatible with the screen.
pub struct ScreenBitmap {
    pub handle: HBITMAP,
    pub width: i32,
    pub height: i32,
}

impl Drop for ScreenBitmap {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.handle);
        }
    }
}

impl ScreenBitmap {
    /// Creates a bitmap and draws it with `draw(bitmap DC, screen DC)`.
    pub fn draw(
        width: i32,
        height: i32,
        draw: impl FnOnce(HDC, HDC) -> WinResult<()>,
    ) -> Result<Self, String> {
        unsafe {
            let screen = GetDC(HWND::default());
            let dc = CreateCompatibleDC(screen);
            let bitmap = Self {
                handle: CreateCompatibleBitmap(screen, width, height),
                width,
                height,
            };
            let result = if dc.is_invalid() || bitmap.handle.is_invalid() {
                Err("Failed to create the screen bitmap".to_string())
            } else {
                let old = SelectObject(dc, bitmap.handle);
                let drawn = draw(dc, screen);
                SelectObject(dc, old);
                drawn.map_err(|e| format!("BitBlt screen capture failed: {e}"))
            };
            let _ = DeleteDC(dc);
            ReleaseDC(HWND::default(), screen);
            result.map(|()| bitmap)
        }
    }

    /// Copies the area of `source` that starts at (`x`, `y`).
    unsafe fn copy_from(
        source: HDC,
        (x, y): (i32, i32),
        (width, height): (i32, i32),
        rop: ROP_CODE,
    ) -> Result<Self, String> {
        Self::draw(width, height, |dc, _| {
            BitBlt(dc, 0, 0, width, height, source, x, y, rop)
        })
    }

    fn pixels(&self) -> Result<CapturedRegion, String> {
        let (width, height) = (self.width as u32, self.height as u32);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: self.width,
                biHeight: -self.height, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra_data = vec![0u8; width as usize * height as usize * 4];
        let lines = unsafe {
            let screen = GetDC(HWND::default());
            let lines = GetDIBits(
                screen,
                self.handle,
                0,
                height,
                Some(bgra_data.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            );
            ReleaseDC(HWND::default(), screen);
            lines
        };
        if lines == 0 {
            return Err("GetDIBits failed to extract pixel buffer".to_string());
        }
        Ok(CapturedRegion {
            width,
            height,
            bgra_data,
        })
    }
}

/// Top-down 32-bit BGRA pixels.
#[derive(Clone, Debug)]
pub struct CapturedRegion {
    pub width: u32,
    pub height: u32,
    pub bgra_data: Vec<u8>,
}

/// Takes a freeze-frame snapshot of a screen area.
pub fn capture_screen(area: &RECT) -> Result<ScreenBitmap, String> {
    let size = (area.right - area.left, area.bottom - area.top);
    unsafe {
        let screen = GetDC(HWND::default());
        let origin = (area.left, area.top);
        let snapshot = ScreenBitmap::copy_from(screen, origin, size, SRCCOPY | CAPTUREBLT);
        ReleaseDC(HWND::default(), screen);
        snapshot
    }
}

/// Reads the pixels of `area` (in bitmap coordinates, clamped to the bitmap).
/// `Ok(None)` when the area is empty.
pub fn crop_region(bitmap: &ScreenBitmap, area: &RECT) -> Result<Option<CapturedRegion>, String> {
    let (x1, x2) = (area.left.max(0), area.right.min(bitmap.width));
    let (y1, y2) = (area.top.max(0), area.bottom.min(bitmap.height));
    if x2 <= x1 || y2 <= y1 {
        return Ok(None);
    }
    unsafe {
        let source = CreateCompatibleDC(None);
        let old = SelectObject(source, bitmap.handle);
        let crop = ScreenBitmap::copy_from(source, (x1, y1), (x2 - x1, y2 - y1), SRCCOPY);
        SelectObject(source, old);
        let _ = DeleteDC(source);
        crop?.pixels().map(Some)
    }
}

/// Converts a CapturedRegion into a WinRT SoftwareBitmap.
pub fn create_software_bitmap(region: &CapturedRegion) -> WinResult<SoftwareBitmap> {
    SoftwareBitmap::CreateCopyFromBuffer(
        &CryptographicBuffer::CreateFromByteArray(&region.bgra_data)?,
        BitmapPixelFormat::Bgra8,
        region.width as i32,
        region.height as i32,
    )
}
