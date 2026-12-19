use super::image::{Image, LIMIT};
use std::{mem::size_of, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmFlush, Gdi::*},
    System::{DataExchange::*, Memory::*},
};

pub(crate) fn info(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    }
}

// All GDI objects are private to this call. Restore the surface before releasing it.
pub fn grab(r: RECT) -> Option<Image> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 || w as usize * h as usize > LIMIT {
        return None;
    }
    unsafe {
        DwmFlush();
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return None;
        }
        let mem = CreateCompatibleDC(screen);
        let mut bytes = null_mut();
        let bmp = CreateDIBSection(
            screen,
            &info(w, h),
            DIB_RGB_COLORS,
            &mut bytes,
            null_mut(),
            0,
        );
        let mut result = None;
        if !mem.is_null() && !bmp.is_null() && !bytes.is_null() {
            let old = SelectObject(mem, bmp);
            if !old.is_null()
                && BitBlt(mem, 0, 0, w, h, screen, r.left, r.top, SRCCOPY | CAPTUREBLT) != 0
                && GdiFlush() != 0
            {
                let mut pixels =
                    std::slice::from_raw_parts(bytes.cast::<u32>(), w as usize * h as usize)
                        .to_vec();
                for p in &mut pixels {
                    *p |= 0xff000000;
                }
                result = Some(Image {
                    w: w as usize,
                    pixels,
                });
            }
            SelectObject(mem, old);
        }
        if !bmp.is_null() {
            DeleteObject(bmp);
        }
        if !mem.is_null() {
            DeleteDC(mem);
        }
        ReleaseDC(null_mut(), screen);
        result
    }
}

pub fn draw(dc: HDC, image: &Image, r: RECT) {
    let (w, h) = (image.w as i32, image.h() as i32);
    unsafe {
        SetStretchBltMode(dc, COLORONCOLOR);
        StretchDIBits(
            dc,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            0,
            0,
            w,
            h,
            image.pixels.as_ptr().cast(),
            &info(w, h),
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }
}
pub fn fill(dc: HDC, r: RECT, color: u32) {
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(dc, &r, brush);
        DeleteObject(brush);
    }
}
pub fn label(dc: HDC, mut r: RECT, text: &str, fg: u32) {
    let chars: Vec<_> = text.encode_utf16().collect();
    unsafe {
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, fg);
        DrawTextW(
            dc,
            chars.as_ptr(),
            chars.len() as i32,
            &mut r,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    }
}
pub fn clipboard_header(image: &Image) -> BITMAPV5HEADER {
    BITMAPV5HEADER {
        bV5Size: size_of::<BITMAPV5HEADER>() as _,
        bV5Width: image.w as i32,
        bV5Height: -(image.h() as i32),
        bV5Planes: 1,
        bV5BitCount: 32,
        bV5Compression: BI_BITFIELDS,
        bV5SizeImage: (image.pixels.len() * 4) as u32,
        bV5RedMask: 0xff0000,
        bV5GreenMask: 0xff00,
        bV5BlueMask: 0xff,
        bV5AlphaMask: 0xff000000,
        bV5CSType: 0x73524742, // LCS_sRGB
        bV5Intent: 4,
        ..Default::default()
    }
}
pub fn transparent_png(image: &Image) -> Result<Vec<u8>, png::EncodingError> {
    use std::io::Write;
    let mut data = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut data, image.w as u32, image.h() as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header()?;
        let mut stream = writer.stream_writer()?;
        let mut bytes = Vec::with_capacity(image.w * 4);
        for row in image.pixels.chunks_exact(image.w) {
            bytes.clear();
            for pixel in row {
                bytes.extend_from_slice(&pixel.rotate_left(8).to_be_bytes());
            }
            stream.write_all(&bytes)?;
        }
        stream.finish()?;
        writer.finish()?;
    }
    Ok(data)
}

fn publish_png(bytes: &[u8]) {
    unsafe {
        let format = RegisterClipboardFormatW(windows_sys::core::w!("PNG"));
        if format == 0 {
            return;
        }
        let block = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if block.is_null() {
            return;
        }
        let p = GlobalLock(block);
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.cast(), bytes.len());
            GlobalUnlock(block);
            if !SetClipboardData(format, block).is_null() {
                return;
            }
        }
        GlobalFree(block);
    }
}

pub fn copy(owner: HWND, image: &Image, shaped: bool) -> bool {
    let png = if shaped {
        transparent_png(image).ok()
    } else {
        None
    };
    unsafe {
        let (format, header_size) = if shaped {
            (17, size_of::<BITMAPV5HEADER>())
        } else {
            (8, size_of::<BITMAPINFOHEADER>())
        };
        let block = GlobalAlloc(GMEM_MOVEABLE, header_size + image.pixels.len() * 4);
        if block.is_null() {
            return false;
        }
        let p = GlobalLock(block);
        if p.is_null() {
            GlobalFree(block);
            return false;
        }
        if shaped {
            p.cast::<BITMAPV5HEADER>().write(clipboard_header(image));
        } else {
            p.cast::<BITMAPINFOHEADER>()
                .write(info(image.w as i32, image.h() as i32).bmiHeader);
        }
        std::ptr::copy_nonoverlapping(
            image.pixels.as_ptr(),
            p.byte_add(header_size).cast(),
            image.pixels.len(),
        );
        GlobalUnlock(block);
        let mut transferred = false;
        if OpenClipboard(owner) != 0 {
            transferred = EmptyClipboard() != 0 && !SetClipboardData(format, block).is_null();
            if transferred && let Some(bytes) = png {
                publish_png(&bytes);
            }
            CloseClipboard();
        }
        if !transferred {
            GlobalFree(block);
        }
        transferred
    }
}

// PNG and DIBV5 use straight alpha. Windows layered windows require premultiplied BGRA.
pub fn premultiply(pixel: u32) -> u32 {
    let a = pixel >> 24;
    let channel = |shift: u32| ((((pixel >> shift) & 255) * a + 127) / 255) << shift;
    (a << 24) | channel(16) | channel(8) | channel(0)
}
pub fn install_layer(hwnd: HWND, bounds: RECT, image: &Image) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
    let size = SIZE {
        cx: image.w as i32,
        cy: image.h() as i32,
    };
    let point = POINT {
        x: bounds.left,
        y: bounds.top,
    };
    with_layer(image, |dc, blend| unsafe {
        UpdateLayeredWindow(
            hwnd,
            null_mut(),
            &point,
            &size,
            dc,
            &POINT::default(),
            0,
            &blend,
            ULW_ALPHA,
        ) != 0
    })
}

pub(super) fn with_layer(
    image: &Image,
    use_pixels: impl FnOnce(HDC, BLENDFUNCTION) -> bool,
) -> bool {
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as _,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as _,
    };
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return false;
        }
        let mut data = null_mut();
        let bitmap = CreateDIBSection(
            dc,
            &info(image.w as i32, image.h() as i32),
            DIB_RGB_COLORS,
            &mut data,
            null_mut(),
            0,
        );
        let mut ok = false;
        if !bitmap.is_null() && !data.is_null() {
            let old = SelectObject(dc, bitmap);
            if !old.is_null() {
                let dst = std::slice::from_raw_parts_mut(data.cast::<u32>(), image.pixels.len());
                for (pixel, &source) in dst.iter_mut().zip(&image.pixels) {
                    *pixel = premultiply(source);
                }
                ok = use_pixels(dc, blend);
                SelectObject(dc, old);
            }
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        ok
    }
}
