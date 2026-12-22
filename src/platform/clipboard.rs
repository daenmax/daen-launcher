//! Win32 剪贴板读写：文本、图片（DIB/PNG）、文件列表。

use image::RgbaImage;
use sha1::{Digest as _, Sha1};
use windows::{
    Win32::{
        Foundation::HANDLE,
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
                OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
        },
        UI::Shell::{DROPFILES, DragQueryFileW, HDROP},
    },
    core::PCWSTR,
};

use super::win::{from_wide, to_wide};

const CF_UNICODETEXT: u32 = 13;
const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;
const CF_HDROP: u32 = 15;
const MAX_TEXT_LENGTH: usize = 1_000_000;

#[derive(Debug, Clone)]
pub enum ClipboardCapture {
    Text(String),
    Image {
        rgba: RgbaImage,
        png_bytes: Vec<u8>,
    },
    Files(Vec<String>),
}

pub fn sequence_number() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

struct ClipboardGuard;

impl ClipboardGuard {
    fn open() -> Option<Self> {
        for _ in 0..5 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Self);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        None
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

fn read_unicode_text() -> Option<String> {
    unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
        let hglobal = windows::Win32::Foundation::HGLOBAL(handle.0);
        let ptr = GlobalLock(hglobal) as *const u16;
        if ptr.is_null() {
            return None;
        }
        let size = GlobalSize(hglobal) / 2;
        let slice = std::slice::from_raw_parts(ptr, size);
        let text = from_wide(slice);
        let _ = GlobalUnlock(hglobal);
        Some(text)
    }
}

fn dib_to_rgba(data: &[u8]) -> Option<RgbaImage> {
    if data.len() < 40 {
        return None;
    }
    let bi_size = u32::from_le_bytes(data[0..4].try_into().ok()?) as usize;
    if data.len() < bi_size.max(40) {
        return None;
    }
    let width = i32::from_le_bytes(data[4..8].try_into().ok()?);
    let height_raw = i32::from_le_bytes(data[8..12].try_into().ok()?);
    let bit_count = u16::from_le_bytes(data[14..16].try_into().ok()?);
    let compression = u32::from_le_bytes(data[16..20].try_into().ok()?);
    if width == 0 || height_raw == 0 {
        return None;
    }
    let top_down = height_raw < 0;
    let w = width.unsigned_abs();
    let h = height_raw.unsigned_abs();
    if !matches!(bit_count, 24 | 32) || !matches!(compression, 0 | 3) {
        return None;
    }
    let mut offset = bi_size;
    if compression == 3 && bi_size == 40 {
        if bit_count == 32 {
            offset += 12;
        } else if bit_count == 24 {
            offset += 12;
        }
    }
    let bytes_per_px = (bit_count / 8) as usize;
    let stride = ((w as usize * bit_count as usize + 31) / 32) * 4;
    if data.len() < offset + stride * h as usize {
        return None;
    }
    let pixels = &data[offset..];
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        let src_y = if top_down { y } else { h - 1 - y };
        let row = &pixels[src_y as usize * stride..src_y as usize * stride + w as usize * bytes_per_px];
        for x in 0..w {
            let px = &row[x as usize * bytes_per_px..];
            let (b, g, r, a) = if bytes_per_px == 4 {
                (px[0], px[1], px[2], px[3])
            } else {
                (px[0], px[1], px[2], 255)
            };
            img.put_pixel(x, y, image::Rgba([r, g, b, a]));
        }
        let _ = src_y;
    }
    // 某些 32 位 DIB 的 alpha 全 0：按不透明处理
    if bit_count == 32 && img.pixels().all(|p| p.0[3] == 0) {
        for p in img.pixels_mut() {
            p.0[3] = 255;
        }
    }
    Some(img)
}

fn read_image() -> Option<(RgbaImage, Vec<u8>)> {
    unsafe {
        // 1) DIB / DIBV5
        for format in [CF_DIBV5, CF_DIB] {
            if let Ok(handle) = GetClipboardData(format) {
                let hglobal = windows::Win32::Foundation::HGLOBAL(handle.0);
                let ptr = GlobalLock(hglobal) as *const u8;
                if ptr.is_null() {
                    continue;
                }
                let size = GlobalSize(hglobal);
                let data = std::slice::from_raw_parts(ptr, size).to_vec();
                let _ = GlobalUnlock(hglobal);
                if let Some(img) = dib_to_rgba(&data) {
                    let png = crate::platform::icon::encode_rgba_png(img.clone())?;
                    return Some((img, png));
                }
            }
        }
        // 2) 注册的 "PNG" 格式
        let png_fmt = RegisterClipboardFormatW(&windows::core::HSTRING::from("PNG"));
        if png_fmt != 0
            && let Ok(handle) = GetClipboardData(png_fmt)
        {
            let hglobal = windows::Win32::Foundation::HGLOBAL(handle.0);
            let ptr = GlobalLock(hglobal) as *const u8;
            if !ptr.is_null() {
                let size = GlobalSize(hglobal);
                let data = std::slice::from_raw_parts(ptr, size).to_vec();
                let _ = GlobalUnlock(hglobal);
                if let Ok(img) = image::load_from_memory(&data) {
                    let rgba = img.to_rgba8();
                    let png = crate::platform::icon::encode_rgba_png(rgba.clone())?;
                    return Some((rgba, png));
                }
            }
        }
        None
    }
}

fn read_files() -> Option<Vec<String>> {
    unsafe {
        let handle = GetClipboardData(CF_HDROP).ok()?;
        let hdrop = HDROP(handle.0);
        let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
        if count == 0 {
            return None;
        }
        let mut paths = Vec::new();
        for i in 0..count {
            let mut buf = vec![0u16; 32768];
            let len = DragQueryFileW(hdrop, i, Some(&mut buf));
            if len > 0 {
                let s = String::from_utf16_lossy(&buf[..len as usize]);
                if !s.trim().is_empty() {
                    paths.push(s);
                }
            }
        }
        // 去重（不区分大小写，保留顺序）
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for p in paths {
            if seen.insert(p.to_lowercase()) {
                out.push(p);
            }
        }
        if out.is_empty() { None } else { Some(out) }
    }
}

/// 读取剪贴板：优先级 文本 > 图片 > 文件。
pub fn capture() -> Option<ClipboardCapture> {
    let _guard = ClipboardGuard::open()?;
    if let Some(text) = read_unicode_text() {
        if !text.is_empty() && text.chars().count() <= MAX_TEXT_LENGTH {
            return Some(ClipboardCapture::Text(text));
        }
    }
    if let Some((rgba, png)) = read_image() {
        return Some(ClipboardCapture::Image {
            rgba,
            png_bytes: png,
        });
    }
    if let Some(files) = read_files() {
        return Some(ClipboardCapture::Files(files));
    }
    None
}

pub fn image_hash(rgba: &RgbaImage) -> String {
    let mut hasher = Sha1::new();
    hasher.update(rgba.as_raw());
    crate::tools::crypto::hex_encode(&hasher.finalize()).to_uppercase()
}

fn alloc_global(bytes: &[u8]) -> Option<windows::Win32::Foundation::HGLOBAL> {
    unsafe {
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(hmem);
        Some(hmem)
    }
}

pub fn set_text(text: &str) -> bool {
    let Some(_guard) = ClipboardGuard::open() else {
        return false;
    };
    unsafe {
        if EmptyClipboard().is_err() {
            return false;
        }
        let mut bytes: Vec<u8> = Vec::new();
        for unit in text.encode_utf16().chain(std::iter::once(0)) {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let Some(hmem) = alloc_global(&bytes) else {
            return false;
        };
        if SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hmem.0))).is_err() {
            let _ = windows::Win32::Foundation::CloseHandle(HANDLE(hmem.0));
            return false;
        }
        true
    }
}

fn rgba_to_dib(img: &RgbaImage) -> Vec<u8> {
    let w = img.width();
    let h = img.height();
    let mut out = Vec::with_capacity(40 + (w * h * 4) as usize);
    // BITMAPINFOHEADER (40 bytes), top-down 32bpp
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(-(h as i32)).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&((w * h * 4) as u32).to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for px in img.pixels() {
        out.push(px.0[2]); // B
        out.push(px.0[1]); // G
        out.push(px.0[0]); // R
        out.push(px.0[3]); // A
    }
    out
}

pub fn set_image_png(png_bytes: &[u8]) -> bool {
    let Ok(img) = image::load_from_memory(png_bytes) else {
        return false;
    };
    let rgba = img.to_rgba8();
    let dib = rgba_to_dib(&rgba);
    let Some(_guard) = ClipboardGuard::open() else {
        return false;
    };
    unsafe {
        if EmptyClipboard().is_err() {
            return false;
        }
        let Some(hmem) = alloc_global(&dib) else {
            return false;
        };
        if SetClipboardData(CF_DIB, Some(HANDLE(hmem.0))).is_err() {
            let _ = windows::Win32::Foundation::CloseHandle(HANDLE(hmem.0));
        }
        if let Some(hmem_png) = alloc_global(png_bytes) {
            let fmt = RegisterClipboardFormatW(&windows::core::HSTRING::from("PNG"));
            if fmt != 0 && SetClipboardData(fmt, Some(HANDLE(hmem_png.0))).is_err() {
                let _ = windows::Win32::Foundation::CloseHandle(HANDLE(hmem_png.0));
            }
        }
        true
    }
}

pub fn set_files(paths: &[String]) -> bool {
    let existing: Vec<&String> = paths
        .iter()
        .filter(|p| std::path::Path::new(p).exists())
        .collect();
    if existing.is_empty() {
        return false;
    }
    let mut wide: Vec<u16> = Vec::new();
    for p in existing {
        wide.extend(p.encode_utf16());
        wide.push(0);
    }
    wide.push(0);
    let header_size = std::mem::size_of::<DROPFILES>();
    let mut bytes = vec![0u8; header_size + wide.len() * 2];
    let dropfiles = DROPFILES {
        pFiles: header_size as u32,
        pt: Default::default(),
        fNC: Default::default(),
        fWide: true.into(),
    };
    unsafe {
        std::ptr::copy_nonoverlapping(
            &dropfiles as *const DROPFILES as *const u8,
            bytes.as_mut_ptr(),
            header_size,
        );
    }
    for (i, unit) in wide.iter().enumerate() {
        let b = unit.to_le_bytes();
        bytes[header_size + i * 2] = b[0];
        bytes[header_size + i * 2 + 1] = b[1];
    }
    let Some(_guard) = ClipboardGuard::open() else {
        return false;
    };
    unsafe {
        if EmptyClipboard().is_err() {
            return false;
        }
        let Some(hmem) = alloc_global(&bytes) else {
            return false;
        };
        if SetClipboardData(CF_HDROP, Some(HANDLE(hmem.0))).is_err() {
            let _ = windows::Win32::Foundation::CloseHandle(HANDLE(hmem.0));
            return false;
        }
        true
    }
}

/// 供其他模块在设置剪贴板后避免监听线程重复捕获。
pub fn current_sequence() -> u32 {
    sequence_number()
}

#[allow(dead_code)]
fn _use_to_wide() -> Vec<u16> {
    to_wide("")
}

#[allow(dead_code)]
fn _use_pcwstr(p: PCWSTR) -> PCWSTR {
    p
}
