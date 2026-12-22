//! 图标提取：exe/文件/文件夹系统图标、UWP 图标、协议处理程序图标、外部图标文件。

use image::{DynamicImage, ImageFormat, RgbaImage};
use std::path::Path;
use windows::{
    Win32::{
        Graphics::Gdi::{
            BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
            DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, GetObjectW,
            HDC, HGDIOBJ, ReleaseDC, SelectObject,
        },
        Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES,
        UI::{
            Shell::{
                ASSOCF_NONE, ASSOCSTR_EXECUTABLE, AssocQueryStringW, IShellItemImageFactory,
                SHCreateItemFromParsingName, SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON,
                SHGFI_LARGEICON, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
            },
            WindowsAndMessaging::{DI_NORMAL, DrawIconEx},
        },
    },
    core::{HSTRING, PCWSTR, PWSTR},
};

use super::win::{from_wide, to_wide};

fn encode_png(img: RgbaImage) -> Option<Vec<u8>> {
    let mut buf = std::io::Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(img)
        .write_to(&mut buf, ImageFormat::Png)
        .ok()?;
    Some(buf.into_inner())
}

fn bgra_to_rgba(bits: &[u8], width: u32, height: u32, fix_zero_alpha: bool) -> RgbaImage {
    let mut img = RgbaImage::new(width, height);
    let all_alpha_zero = fix_zero_alpha
        || bits
            .chunks_exact(4)
            .all(|px| px.len() == 4 && px[3] == 0);
    for y in 0..height {
        for x in 0..width {
            let idx = ((y * width + x) * 4) as usize;
            if idx + 3 >= bits.len() {
                break;
            }
            let b = bits[idx];
            let g = bits[idx + 1];
            let r = bits[idx + 2];
            let a = if all_alpha_zero { 255 } else { bits[idx + 3] };
            img.put_pixel(x, y, image::Rgba([r, g, b, a]));
        }
    }
    img
}

fn hicon_to_png(hicon: windows::Win32::UI::WindowsAndMessaging::HICON, size: u32) -> Option<Vec<u8>> {
    if hicon.is_invalid() {
        return None;
    }
    let size = size.min(256).max(16);
    unsafe {
        let screen_dc = GetDC(None);
        let mem_dc: HDC = CreateCompatibleDC(Some(screen_dc));
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbitmap = match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) {
            Ok(hb) => hb,
            Err(_) => {
                let _ = DeleteDC(mem_dc);
                ReleaseDC(None, screen_dc);
                return None;
            }
        };
        let old = SelectObject(mem_dc, HGDIOBJ(hbitmap.0));
        // 清零确保透明背景
        let bits = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, (size * size * 4) as usize);
        bits.fill(0);
        let _ = DrawIconEx(mem_dc, 0, 0, hicon, size as i32, size as i32, 0, None, DI_NORMAL);
        SelectObject(mem_dc, old);
        let img = bgra_to_rgba(bits, size, size, false);
        let _ = DeleteObject(HGDIOBJ(hbitmap.0));
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
        encode_png(img)
    }
}

fn hbitmap_to_rgba(hbitmap: windows::Win32::Graphics::Gdi::HBITMAP) -> Option<RgbaImage> {
    unsafe {
        let mut bmp = BITMAP::default();
        let got = GetObjectW(
            HGDIOBJ(hbitmap.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bmp as *mut _ as *mut std::ffi::c_void),
        );
        if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight == 0 {
            return None;
        }
        let width = bmp.bmWidth as u32;
        let height = bmp.bmHeight.unsigned_abs();
        let screen_dc = GetDC(None);
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = vec![0u8; (width * height * 4) as usize];
        let lines = GetDIBits(
            screen_dc,
            hbitmap,
            0,
            height,
            Some(bits.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, screen_dc);
        if lines == 0 {
            return None;
        }
        Some(bgra_to_rgba(&bits, width, height, true))
    }
}

fn sh_get_file_info_icon(path: &str) -> Option<windows::Win32::UI::WindowsAndMessaging::HICON> {
    if !Path::new(path).exists() {
        return None;
    }
    let wide = to_wide(path);
    let mut info = SHFILEINFOW::default();
    let result = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if result == 0 || info.hIcon.is_invalid() {
        None
    } else {
        Some(info.hIcon)
    }
}

/// 提取文件/文件夹/快捷方式的系统图标为 PNG 字节。
pub fn extract_icon_png(path: &str) -> Option<Vec<u8>> {
    let hicon = sh_get_file_info_icon(path)?;
    let png = hicon_to_png(hicon, 64);
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::DestroyIcon(hicon);
    }
    png
}

/// 提取 UWP 应用（或 shell:AppsFolder 路径）图标为 PNG 字节。
pub fn extract_uwp_icon_png(path: &str) -> Option<Vec<u8>> {
    let shell_path = if path.to_lowercase().starts_with("shell:appsfolder\\") {
        path.to_string()
    } else if path.contains('!') {
        format!("shell:AppsFolder\\{path}")
    } else {
        path.to_string()
    };
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(shell_path.as_str()), None).ok()?;
        let hbitmap = factory
            .GetImage(
                windows::Win32::Foundation::SIZE {
                    cx: 256,
                    cy: 256,
                },
                SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY,
            )
            .ok()?;
        let img = hbitmap_to_rgba(hbitmap);
        let _ = DeleteObject(HGDIOBJ(hbitmap.0));
        encode_png(img?)
    }
}

/// 提取协议（如 steam://、ms-settings:）默认处理程序 exe 的图标。
pub fn extract_protocol_icon_png(path: &str) -> Option<Vec<u8>> {
    let scheme = path.split(':').next().unwrap_or("").trim();
    if scheme.is_empty() {
        return None;
    }
    let scheme_w = to_wide(scheme);
    let open_w = to_wide("open");
    let mut buf = [0u16; 1040];
    let mut len = buf.len() as u32;
    let hr = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_EXECUTABLE,
            PCWSTR(scheme_w.as_ptr()),
            PCWSTR(open_w.as_ptr()),
            Some(PWSTR(buf.as_mut_ptr())),
            &mut len,
        )
    };
    if hr.is_err() {
        return None;
    }
    let exe = from_wide(&buf).trim().to_string();
    if exe.is_empty() || !Path::new(&exe).is_file() {
        return None;
    }
    extract_icon_png(&exe)
}

/// 外部图标文件（.url 的 IconFile 等）提取为 PNG。
pub fn extract_external_icon_png(icon_file: &str, _icon_index: i32) -> Option<Vec<u8>> {
    if !Path::new(icon_file).is_file() {
        return None;
    }
    let ext = Path::new(icon_file)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "gif") {
        if let Ok(img) = image::open(icon_file) {
            return encode_png(img.to_rgba8());
        }
    }
    extract_icon_png(icon_file)
}

/// 将解码后的图片缩放为合适的桌面图标（供 favicon 使用）。
pub fn encode_rgba_png(img: RgbaImage) -> Option<Vec<u8>> {
    encode_png(img)
}

/// 从字节解码图片并缩放到最大边 max_edge（favicon 处理用）。
pub fn decode_and_scale_png(bytes: &[u8], max_edge: u32) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return None;
    }
    let max_dim = w.max(h);
    let scale = (max_edge as f64 / max_dim as f64).min(1.0);
    let nw = ((w as f64 * scale).round() as u32).max(1);
    let nh = ((h as f64 * scale).round() as u32).max(1);
    let resized = if nw == w && nh == h {
        img.to_rgba8()
    } else {
        image::imageops::resize(
            &img.to_rgba8(),
            nw,
            nh,
            image::imageops::FilterType::CatmullRom,
        )
    };
    encode_png(resized)
}
