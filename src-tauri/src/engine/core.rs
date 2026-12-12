use crate::engine::models::*;
use crate::engine::platform::{
    atomic_write_json, disk_space, is_symlink_or_reparse, metadata_is_symlink_or_reparse,
    publish_without_overwrite,
};
use chrono::{DateTime, Local, NaiveDateTime, TimeZone};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Condvar, Mutex};
use std::time::{Instant, UNIX_EPOCH};
use uuid::Uuid;

const PHOTOS: &[&str] = &[
    "JPG", "JPEG", "PNG", "HEIC", "TIF", "TIFF", "ARW", "DNG", "CR2", "CR3", "NEF", "RAF", "RW2",
    "ORF",
];
const VIDEOS: &[&str] = &["MP4", "MOV", "MTS", "M2TS", "MXF", "AVI", "INSV"];
const SIDECARS: &[&str] = &["XML", "SRT", "XMP", "THM"];
const MAX_SCAN_FILES: usize = 150_000;
const PHOTO_HEADER_READ_BYTES: usize = 32 * 1024;
const MOOV_INLINE_READ_BYTES: usize = 64 * 1024;

#[inline]
fn matches_any_ext(ext: &str, list: &[&str]) -> bool {
    list.iter().any(|candidate| ext.eq_ignore_ascii_case(candidate))
}

#[inline]
fn classify_file_name(name: &str, in_proxy_dir: bool) -> Option<&'static str> {
    let dot = name.rfind('.')?;
    let ext = &name[dot + 1..];
    if ext.is_empty() {
        return None;
    }
    if ext.eq_ignore_ascii_case("LRF") {
        return Some("proxy");
    }
    if matches_any_ext(ext, VIDEOS) {
        return Some(if in_proxy_dir { "proxy" } else { "video" });
    }
    if matches_any_ext(ext, PHOTOS) {
        return Some("photo");
    }
    if matches_any_ext(ext, SIDECARS) {
        return Some("sidecar");
    }
    None
}

#[allow(dead_code)]
pub fn classify(relative: &Path) -> Option<&'static str> {
    let ext = relative.extension().and_then(|e| e.to_str())?;
    if ext.eq_ignore_ascii_case("LRF") {
        return Some("proxy");
    }
    if matches_any_ext(ext, VIDEOS) {
        for comp in relative.components() {
            if let Component::Normal(s) = comp {
                if let Some(seg) = s.to_str() {
                    if seg.eq_ignore_ascii_case("SUB") || seg.eq_ignore_ascii_case("PROXY") {
                        return Some("proxy");
                    }
                }
            }
        }
        return Some("video");
    }
    if matches_any_ext(ext, PHOTOS) {
        return Some("photo");
    }
    if matches_any_ext(ext, SIDECARS) {
        return Some("sidecar");
    }
    None
}

/// Matches full path segments PRIVATE/M4ROOT/THMBNL case-insensitively across both `/` and `\`.
pub fn is_ignored_thumbnail_dir(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    let mut state: u8 = 0;
    for seg in raw.split(|c| c == '/' || c == '\\') {
        if seg.is_empty() {
            continue;
        }
        state = match state {
            0 => {
                if seg.eq_ignore_ascii_case("PRIVATE") {
                    1
                } else {
                    0
                }
            }
            1 => {
                if seg.eq_ignore_ascii_case("M4ROOT") {
                    2
                } else if seg.eq_ignore_ascii_case("PRIVATE") {
                    1
                } else {
                    0
                }
            }
            2 => {
                if seg.eq_ignore_ascii_case("THMBNL") {
                    return true;
                } else if seg.eq_ignore_ascii_case("PRIVATE") {
                    1
                } else {
                    0
                }
            }
            _ => 0,
        };
    }
    false
}

pub fn safe_segment(value: &str) -> String {
    let mut clean: String = value
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) < 0x20 {
                '_'
            } else {
                c
            }
        })
        .collect();
    while clean.ends_with('.') || clean.ends_with(' ') {
        clean.pop();
    }
    if clean.chars().count() > 110 {
        clean = clean.chars().take(110).collect();
    }
    let upper = clean.to_ascii_uppercase();
    let stem = upper.split('.').next().unwrap_or("");
    let reserved = matches!(
        stem,
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if reserved {
        clean = format!("_{clean}");
    }
    if clean.is_empty() || clean == "." || clean == ".." {
        "_".to_string()
    } else {
        clean
    }
}

fn date_label(source: &str) -> String {
    match source {
        "exif" => "EXIF 拍摄时间".into(),
        "quicktime" => "QuickTime 创建时间".into(),
        "related" => "关联主素材拍摄时间".into(),
        _ => "文件修改时间（备用）".into(),
    }
}

fn format_date_ms(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "1970-01-01".into())
}

fn format_time_hms(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.format("%H%M%S").to_string())
        .unwrap_or_else(|| "000000".into())
}

fn format_clock(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.format("%H:%M").to_string())
        .unwrap_or_else(|| "00:00".into())
}

struct DateFormatCache {
    bucket: i64,
    formatted: String,
}

impl DateFormatCache {
    fn new() -> Self {
        Self {
            bucket: i64::MIN,
            formatted: String::new(),
        }
    }

    /// All timezone offsets and DST transitions align to 15-minute boundaries,
    /// so every timestamp within the same 15-minute bucket shares the same local date.
    fn format_date_ms(&mut self, ms: i64) -> String {
        let bucket = ms.div_euclid(900_000);
        if bucket == self.bucket {
            return self.formatted.clone();
        }
        let formatted = format_date_ms(ms);
        self.bucket = bucket;
        self.formatted = formatted.clone();
        formatted
    }
}

fn parse_exif_datetime(raw: &str) -> Option<i64> {
    let trimmed = raw.trim().trim_matches('"');
    let slice = trimmed.get(..19)?;
    NaiveDateTime::parse_from_str(slice, "%Y:%m:%d %H:%M:%S")
        .or_else(|_| NaiveDateTime::parse_from_str(slice, "%Y-%m-%d %H:%M:%S"))
        .ok()
        .and_then(|ndt| Local.from_local_datetime(&ndt).single())
        .map(|dt| dt.timestamp_millis())
}

fn clean_exif_ascii(bytes: &[u8]) -> Option<String> {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let s = std::str::from_utf8(&bytes[..end]).ok()?.trim().trim_matches('"');
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

#[inline]
fn read_u16_endian(bytes: &[u8], offset: usize, le: bool) -> Option<u16> {
    let b = bytes.get(offset..offset + 2)?;
    Some(if le {
        u16::from_le_bytes([b[0], b[1]])
    } else {
        u16::from_be_bytes([b[0], b[1]])
    })
}

#[inline]
fn read_u32_endian(bytes: &[u8], offset: usize, le: bool) -> Option<u32> {
    let b = bytes.get(offset..offset + 4)?;
    Some(if le {
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    } else {
        u32::from_be_bytes([b[0], b[1], b[2], b[3]])
    })
}

fn read_prefix(file: &mut File, buf: &mut Vec<u8>, max_bytes: usize) -> io::Result<usize> {
    buf.clear();
    if buf.capacity() < max_bytes {
        buf.reserve(max_bytes - buf.capacity());
    }
    buf.resize(max_bytes, 0);
    let mut total = 0usize;
    while total < max_bytes {
        match file.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => {
                buf.truncate(total);
                return Err(e);
            }
        }
    }
    buf.truncate(total);
    Ok(total)
}

fn read_range_from_prefix_or_file(
    file: &mut File,
    prefix: &[u8],
    pos: u64,
    out: &mut [u8],
) -> bool {
    let end = match pos.checked_add(out.len() as u64) {
        Some(e) => e,
        None => return false,
    };
    if end <= prefix.len() as u64 {
        let start = pos as usize;
        out.copy_from_slice(&prefix[start..start + out.len()]);
        return true;
    }
    file.seek(SeekFrom::Start(pos)).is_ok() && file.read_exact(out).is_ok()
}

fn is_tiff_header(data: &[u8]) -> Option<bool> {
    if data.len() < 8 {
        return None;
    }
    match &data[..4] {
        // Standard TIFF (little-endian) & Panasonic RW2 (II 0x0055)
        [b'I', b'I', 0x2A, 0x00] | [b'I', b'I', 0x55, 0x00] => Some(true),
        // Standard TIFF (big-endian)
        [b'M', b'M', 0x00, 0x2A] => Some(false),
        _ => None,
    }
}

/// Zero-copy TIFF IFD0 + ExifIFD parser operating directly on an in-memory TIFF payload
/// (e.g., JPEG APP1 Exif segment or PNG eXIf chunk).
fn parse_tiff_exif_slice(tiff: &[u8]) -> (Option<i64>, Option<String>) {
    let Some(le) = is_tiff_header(tiff) else {
        return (None, None);
    };
    let Some(ifd0_offset) = read_u32_endian(tiff, 4, le).map(|v| v as usize) else {
        return (None, None);
    };
    let read_ascii = |entry: &[u8]| -> Option<String> {
        let field_type = read_u16_endian(entry, 2, le)?;
        if field_type != 2 {
            return None;
        }
        let count = read_u32_endian(entry, 4, le)? as usize;
        if count == 0 {
            return None;
        }
        let capped = count.min(256);
        let bytes = if count <= 4 {
            entry.get(8..8 + count)?
        } else {
            let off = read_u32_endian(entry, 8, le)? as usize;
            tiff.get(off..off.checked_add(capped)?)?
        };
        clean_exif_ascii(bytes)
    };

    let mut model: Option<String> = None;
    let mut exif_ifd_offset: Option<usize> = None;
    let mut date_original: Option<String> = None;
    let mut date_digitized: Option<String> = None;

    if let Some(count) = read_u16_endian(tiff, ifd0_offset, le) {
        let entries = (count as usize).min(256);
        if let Some(base) = ifd0_offset.checked_add(2) {
            for i in 0..entries {
                let Some(start) = base.checked_add(i * 12) else {
                    break;
                };
                let Some(end) = start.checked_add(12) else {
                    break;
                };
                let Some(entry) = tiff.get(start..end) else {
                    break;
                };
                let Some(tag) = read_u16_endian(entry, 0, le) else {
                    break;
                };
                match tag {
                    0x0110 => model = read_ascii(entry),
                    0x8769 => {
                        let field_type = read_u16_endian(entry, 2, le).unwrap_or(0);
                        let cnt = read_u32_endian(entry, 4, le).unwrap_or(0);
                        if matches!(field_type, 4 | 13) && cnt == 1 {
                            exif_ifd_offset = read_u32_endian(entry, 8, le).map(|v| v as usize);
                        }
                    }
                    0x9003 if date_original.is_none() => date_original = read_ascii(entry),
                    0x9004 if date_digitized.is_none() => date_digitized = read_ascii(entry),
                    _ => {}
                }
            }
        }
    }

    if let Some(exif_off) = exif_ifd_offset {
        if let Some(count) = read_u16_endian(tiff, exif_off, le) {
            let entries = (count as usize).min(256);
            if let Some(base) = exif_off.checked_add(2) {
                for i in 0..entries {
                    let Some(start) = base.checked_add(i * 12) else {
                        break;
                    };
                    let Some(end) = start.checked_add(12) else {
                        break;
                    };
                    let Some(entry) = tiff.get(start..end) else {
                        break;
                    };
                    let Some(tag) = read_u16_endian(entry, 0, le) else {
                        break;
                    };
                    match tag {
                        0x9003 => {
                            date_original = read_ascii(entry);
                            if date_original.is_some() {
                                break;
                            }
                        }
                        0x9004 if date_digitized.is_none() => {
                            date_digitized = read_ascii(entry);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    let ms = date_original
        .as_deref()
        .and_then(parse_exif_datetime)
        .or_else(|| date_digitized.as_deref().and_then(parse_exif_datetime));
    (ms, model)
}

/// Low-I/O TIFF / RAW (ARW, DNG, CR2, NEF, RW2, ORF, TIF) parser.
/// Uses the already-buffered 32 KB header when possible and seeks directly to distant IFDs
/// instead of reading 2 MB+ of image data per file.
fn parse_tiff_exif_file(file: &mut File, prefix: &[u8]) -> (Option<i64>, Option<String>) {
    let Some(le) = is_tiff_header(prefix) else {
        return (None, None);
    };
    let Some(ifd0_offset) = read_u32_endian(prefix, 4, le).map(|v| v as u64) else {
        return (None, None);
    };

    let read_ifd_entries = |file: &mut File, ifd_offset: u64, out: &mut Vec<u8>| -> Option<usize> {
        let mut count_bytes = [0u8; 2];
        if !read_range_from_prefix_or_file(file, prefix, ifd_offset, &mut count_bytes) {
            return None;
        }
        let count = read_u16_endian(&count_bytes, 0, le)? as usize;
        let entries = count.min(256);
        let byte_len = entries * 12;
        out.resize(byte_len, 0);
        let entries_start = ifd_offset.checked_add(2)?;
        if !read_range_from_prefix_or_file(file, prefix, entries_start, out) {
            return None;
        }
        Some(entries)
    };

    let read_ascii = |file: &mut File, entry: &[u8]| -> Option<String> {
        let field_type = read_u16_endian(entry, 2, le)?;
        if field_type != 2 {
            return None;
        }
        let count = read_u32_endian(entry, 4, le)? as usize;
        if count == 0 {
            return None;
        }
        let capped = count.min(256);
        if count <= 4 {
            return clean_exif_ascii(&entry[8..8 + count]);
        }
        let off = read_u32_endian(entry, 8, le)? as u64;
        let mut scratch = [0u8; 256];
        if !read_range_from_prefix_or_file(file, prefix, off, &mut scratch[..capped]) {
            return None;
        }
        clean_exif_ascii(&scratch[..capped])
    };

    let mut ifd_buf = Vec::with_capacity(64 * 12);
    let mut model: Option<String> = None;
    let mut exif_ifd_offset: Option<u64> = None;
    let mut date_original: Option<String> = None;
    let mut date_digitized: Option<String> = None;

    if let Some(entries) = read_ifd_entries(file, ifd0_offset, &mut ifd_buf) {
        for i in 0..entries {
            let entry = &ifd_buf[i * 12..(i + 1) * 12];
            let Some(tag) = read_u16_endian(entry, 0, le) else {
                break;
            };
            match tag {
                0x0110 => model = read_ascii(file, entry),
                0x8769 => {
                    let field_type = read_u16_endian(entry, 2, le).unwrap_or(0);
                    let cnt = read_u32_endian(entry, 4, le).unwrap_or(0);
                    if matches!(field_type, 4 | 13) && cnt == 1 {
                        exif_ifd_offset = read_u32_endian(entry, 8, le).map(|v| v as u64);
                    }
                }
                0x9003 if date_original.is_none() => date_original = read_ascii(file, entry),
                0x9004 if date_digitized.is_none() => date_digitized = read_ascii(file, entry),
                _ => {}
            }
        }
    }

    if let Some(exif_off) = exif_ifd_offset {
        if let Some(entries) = read_ifd_entries(file, exif_off, &mut ifd_buf) {
            for i in 0..entries {
                let entry = &ifd_buf[i * 12..(i + 1) * 12];
                let Some(tag) = read_u16_endian(entry, 0, le) else {
                    break;
                };
                match tag {
                    0x9003 => {
                        date_original = read_ascii(file, entry);
                        if date_original.is_some() {
                            break;
                        }
                    }
                    0x9004 if date_digitized.is_none() => {
                        date_digitized = read_ascii(file, entry);
                    }
                    _ => {}
                }
            }
        }
    }

    let ms = date_original
        .as_deref()
        .and_then(parse_exif_datetime)
        .or_else(|| date_digitized.as_deref().and_then(parse_exif_datetime));
    (ms, model)
}

fn parse_jpeg_exif_file(file: &mut File, prefix: &[u8]) -> (Option<i64>, Option<String>) {
    let mut pos: u64 = 2;
    let mut seg_buf = Vec::new();
    for _ in 0..128 {
        let mut b = [0u8; 1];
        if !read_range_from_prefix_or_file(file, prefix, pos, &mut b) {
            break;
        }
        if b[0] != 0xFF {
            break;
        }
        // Skip fill 0xFF bytes.
        let mut marker = 0xFFu8;
        let mut fill_count = 0usize;
        while marker == 0xFF && fill_count < 32 {
            pos += 1;
            if !read_range_from_prefix_or_file(file, prefix, pos, &mut b) {
                return (None, None);
            }
            marker = b[0];
            fill_count += 1;
        }
        pos += 1;

        if marker == 0xD9 || marker == 0xDA || marker == 0x00 || marker == 0xFF {
            // EOI / SOS (image scan begins) / invalid marker: no EXIF ahead.
            break;
        }
        if matches!(marker, 0xD0..=0xD8 | 0x01) {
            continue;
        }

        let mut len_bytes = [0u8; 2];
        if !read_range_from_prefix_or_file(file, prefix, pos, &mut len_bytes) {
            break;
        }
        let seg_len = u16::from_be_bytes(len_bytes) as usize;
        if seg_len < 2 {
            break;
        }
        let payload_pos = pos + 2;
        let payload_len = seg_len - 2;

        if marker == 0xE1 && payload_len >= 14 {
            let mut hdr = [0u8; 6];
            if read_range_from_prefix_or_file(file, prefix, payload_pos, &mut hdr)
                && &hdr == b"Exif\0\0"
            {
                let tiff_pos = payload_pos + 6;
                let tiff_len = payload_len - 6;
                if tiff_pos.checked_add(tiff_len as u64).is_some_and(|e| e <= prefix.len() as u64) {
                    let start = tiff_pos as usize;
                    return parse_tiff_exif_slice(&prefix[start..start + tiff_len]);
                }
                seg_buf.resize(tiff_len, 0);
                if read_range_from_prefix_or_file(file, prefix, tiff_pos, &mut seg_buf) {
                    return parse_tiff_exif_slice(&seg_buf);
                }
                return (None, None);
            }
        }
        pos = payload_pos + payload_len as u64;
    }
    (None, None)
}

fn parse_png_exif_file(file: &mut File, prefix: &[u8]) -> (Option<i64>, Option<String>) {
    let mut pos: u64 = 8;
    for _ in 0..512 {
        let mut hdr = [0u8; 8];
        if !read_range_from_prefix_or_file(file, prefix, pos, &mut hdr) {
            break;
        }
        let chunk_len = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as u64;
        let kind = &hdr[4..8];
        let payload_pos = pos + 8;
        if kind == b"eXIf" && chunk_len >= 8 && chunk_len <= 2 * 1024 * 1024 {
            let len = chunk_len as usize;
            if payload_pos.checked_add(chunk_len).is_some_and(|e| e <= prefix.len() as u64) {
                let start = payload_pos as usize;
                return parse_tiff_exif_slice(&prefix[start..start + len]);
            }
            let mut tiff = vec![0u8; len];
            if read_range_from_prefix_or_file(file, prefix, payload_pos, &mut tiff) {
                return parse_tiff_exif_slice(&tiff);
            }
            return (None, None);
        }
        if kind == b"IEND" {
            break;
        }
        pos = match payload_pos.checked_add(chunk_len).and_then(|v| v.checked_add(4)) {
            Some(next) => next,
            None => break,
        };
    }
    (None, None)
}

fn read_exif_via_kamadak<R: io::BufRead + io::Seek>(reader: &mut R) -> (Option<i64>, Option<String>) {
    let Ok(exif) = exif::Reader::new().read_from_container(reader) else {
        return (None, None);
    };
    let date_field = exif
        .get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)
        .or_else(|| exif.get_field(exif::Tag::DateTimeDigitized, exif::In::PRIMARY));
    let ms = date_field.and_then(|f| {
        let s = f.display_value().to_string();
        parse_exif_datetime(&s)
    });
    let model = exif
        .get_field(exif::Tag::Model, exif::In::PRIMARY)
        .map(|f| f.display_value().to_string().trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty());
    (ms, model)
}

fn read_photo_metadata_with_buf(path: &Path, buf: &mut Vec<u8>) -> (Option<i64>, Option<String>) {
    let Ok(mut file) = File::open(path) else {
        return (None, None);
    };
    let Ok(read_len) = read_prefix(&mut file, buf, PHOTO_HEADER_READ_BYTES) else {
        return (None, None);
    };
    if read_len < 8 {
        return (None, None);
    }

    // 1. JPEG: fast marker scan (typically 1 single 32 KB read, zero heap allocs).
    if buf[0] == 0xFF && buf[1] == 0xD8 {
        return parse_jpeg_exif_file(&mut file, buf);
    }

    // 2. TIFF / TIFF-based RAW (ARW, DNG, CR2, NEF, RW2, ORF, TIF): direct IFD seek.
    if is_tiff_header(buf).is_some() {
        return parse_tiff_exif_file(&mut file, buf);
    }

    // 3. PNG: chunk-skip directly to eXIf without reading IDAT image payload.
    if buf.starts_with(b"\x89PNG\r\n\x1a\n") {
        return parse_png_exif_file(&mut file, buf);
    }

    // 4. HEIF/HEIC/AVIF/CR3 (ISOBMFF) or WebP: kamadak-exif seeks past mdat/image payloads.
    let is_isobmff = read_len >= 12 && &buf[4..8] == b"ftyp";
    let is_webp = read_len >= 12 && &buf[0..4] == b"RIFF" && &buf[8..12] == b"WEBP";
    if is_isobmff || is_webp {
        if file.seek(SeekFrom::Start(0)).is_ok() {
            let mut reader = BufReader::with_capacity(16 * 1024, file);
            return read_exif_via_kamadak(&mut reader);
        }
    }

    (None, None)
}

#[inline]
fn parse_mvhd_creation_ms(payload: &[u8], max_ms: i64) -> Option<i64> {
    if payload.len() < 12 {
        return None;
    }
    let version = payload[0];
    let secs = match version {
        0 => u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]) as i64,
        1 if payload.len() >= 12 => i64::from_be_bytes([
            payload[4], payload[5], payload[6], payload[7], payload[8], payload[9], payload[10],
            payload[11],
        ]),
        _ => return None,
    };
    if secs > 0 {
        let ms = secs.checked_sub(2_082_844_800i64)?.checked_mul(1000)?;
        if ms >= 0 && ms < max_ms {
            return Some(ms);
        }
    }
    None
}

fn search_quicktime_slice(data: &[u8], max_ms: i64, depth: u8) -> Option<i64> {
    if depth > 3 {
        return None;
    }
    let end = data.len();
    let mut offset = 0usize;
    for _ in 0..5000 {
        if offset + 8 > end {
            break;
        }
        let raw_len = u32::from_be_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
        ]) as u64;
        let atom_type = &data[offset + 4..offset + 8];
        let (length, header) = if raw_len == 1 {
            if offset + 16 > end {
                break;
            }
            let ext_len = u64::from_be_bytes([
                data[offset + 8],
                data[offset + 9],
                data[offset + 10],
                data[offset + 11],
                data[offset + 12],
                data[offset + 13],
                data[offset + 14],
                data[offset + 15],
            ]);
            (ext_len, 16usize)
        } else if raw_len == 0 {
            ((end - offset) as u64, 8usize)
        } else {
            (raw_len, 8usize)
        };
        if length < header as u64 {
            break;
        }
        let Some(next) = (offset as u64).checked_add(length) else {
            break;
        };
        if next > end as u64 {
            // Even if atom extends beyond buffered prefix, mvhd header only needs 12 bytes.
            if atom_type == b"mvhd" && offset + header + 12 <= end {
                if let Some(found) =
                    parse_mvhd_creation_ms(&data[offset + header..offset + header + 12], max_ms)
                {
                    return Some(found);
                }
            }
            break;
        }
        let next = next as usize;
        if atom_type == b"moov" {
            if let Some(found) = search_quicktime_slice(&data[offset + header..next], max_ms, depth + 1)
            {
                return Some(found);
            }
        }
        if atom_type == b"mvhd" && offset + header + 12 <= next {
            if let Some(found) = parse_mvhd_creation_ms(&data[offset + header..next], max_ms) {
                return Some(found);
            }
        }
        offset = next;
    }
    None
}

fn read_quicktime_date_with_buf(
    path: &Path,
    size: u64,
    max_ms: i64,
    buf: &mut Vec<u8>,
) -> Option<i64> {
    let mut file = File::open(path).ok()?;
    fn search(
        file: &mut File,
        start: u64,
        end: u64,
        depth: u8,
        max_ms: i64,
        buf: &mut Vec<u8>,
    ) -> Option<i64> {
        if depth > 3 {
            return None;
        }
        let mut offset = start;
        let mut file_pos = u64::MAX;
        for _ in 0..5000 {
            if offset + 8 > end {
                break;
            }
            if file_pos != offset {
                file.seek(SeekFrom::Start(offset)).ok()?;
                file_pos = offset;
            }
            let mut hdr = [0u8; 32];
            let to_read = (end - offset).min(32) as usize;
            file.read_exact(&mut hdr[..to_read]).ok()?;
            file_pos += to_read as u64;
            let raw_len = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as u64;
            let atom_type = &hdr[4..8];
            let (length, header) = if raw_len == 1 {
                if to_read < 16 {
                    break;
                }
                let ext_len = u64::from_be_bytes([
                    hdr[8], hdr[9], hdr[10], hdr[11], hdr[12], hdr[13], hdr[14], hdr[15],
                ]);
                (ext_len, 16u64)
            } else if raw_len == 0 {
                (end - offset, 8u64)
            } else {
                (raw_len, 8u64)
            };
            let Some(atom_end) = offset.checked_add(length) else {
                break;
            };
            if length < header || atom_end > end {
                break;
            }
            if atom_type == b"moov" {
                let body_start = offset + header;
                let body_len = length - header;
                let inline_len = body_len.min(MOOV_INLINE_READ_BYTES as u64) as usize;
                if inline_len >= 8 {
                    if file_pos != body_start {
                        file.seek(SeekFrom::Start(body_start)).ok()?;
                    }
                    buf.resize(inline_len, 0);
                    if file.read_exact(buf).is_ok() {
                        file_pos = body_start + inline_len as u64;
                        if let Some(found) = search_quicktime_slice(buf, max_ms, depth + 1) {
                            return Some(found);
                        }
                        if (inline_len as u64) == body_len {
                            offset = atom_end;
                            continue;
                        }
                    }
                }
                if let Some(found) =
                    search(file, body_start, atom_end, depth + 1, max_ms, buf)
                {
                    return Some(found);
                }
                file_pos = u64::MAX;
            }
            if atom_type == b"mvhd" && to_read >= (header as usize) + 12 {
                let h = header as usize;
                if let Some(found) = parse_mvhd_creation_ms(&hdr[h..to_read], max_ms) {
                    return Some(found);
                }
            }
            offset = atom_end;
        }
        None
    }
    search(&mut file, 0, size, 0, max_ms, buf)
}

pub struct ScanOutput {
    pub root: String,
    pub files: Vec<MediaFile>,
    pub warnings: Vec<String>,
}

struct DiscoveredFile {
    path: PathBuf,
    relative: String,
    name: String,
    size: u64,
    modified_ms: i64,
    category: &'static str,
}

#[inline]
fn is_quicktime_ext(name: &str) -> bool {
    let Some(dot) = name.rfind('.') else {
        return false;
    };
    let ext = &name[dot + 1..];
    ext.eq_ignore_ascii_case("mp4")
        || ext.eq_ignore_ascii_case("mov")
        || ext.eq_ignore_ascii_case("lrf")
}

#[inline]
fn metadata_modified_ms(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[inline]
fn join_relative(parent_rel: &str, name: &str) -> String {
    if parent_rel.is_empty() {
        name.to_string()
    } else {
        let mut s = String::with_capacity(parent_rel.len() + 1 + name.len());
        s.push_str(parent_rel);
        s.push(std::path::MAIN_SEPARATOR);
        s.push_str(name);
        s
    }
}

struct DirTask {
    dir: PathBuf,
    rel: String,
    in_proxy_dir: bool,
}

fn scan_directory_entries(
    task: &DirTask,
    is_root: bool,
    cancel: &AtomicBool,
    limit_exceeded: &AtomicBool,
    discovered_count: &AtomicUsize,
    subdirs: &mut Vec<DirTask>,
    found: &mut Vec<DiscoveredFile>,
    warnings: &mut Vec<String>,
    last_emit: &Mutex<Instant>,
    tx: Option<&mpsc::SyncSender<TransferActivity>>,
) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("任务已取消".into());
    }
    if limit_exceeded.load(Ordering::Relaxed) {
        return Err("单次最多扫描 150,000 个素材，请缩小来源目录".into());
    }
    if is_ignored_thumbnail_dir(&task.dir) {
        return Ok(());
    }
    let entries = match fs::read_dir(&task.dir) {
        Ok(rd) => rd,
        Err(e) => {
            if is_root {
                return Err(format!("无法扫描素材来源：{}", e));
            }
            warnings.push(format!("无法读取目录 {}：{}", task.dir.display(), e));
            return Ok(());
        }
    };

    for item in entries.flatten() {
        if cancel.load(Ordering::Relaxed) {
            return Err("任务已取消".into());
        }
        if limit_exceeded.load(Ordering::Relaxed) {
            return Err("单次最多扫描 150,000 个素材，请缩小来源目录".into());
        }
        let name_os = item.file_name();
        let name = name_os.to_string_lossy();
        if name.starts_with('.')
            || name.eq_ignore_ascii_case("System Volume Information")
            || name.eq_ignore_ascii_case("$RECYCLE.BIN")
        {
            continue;
        }

        // On Windows, DirEntry::metadata() reads cached WIN32_FIND_DATAW (zero extra syscalls)
        // and does not traverse symlinks/reparse points.
        // On Unix, DirEntry::file_type() avoids stat() for non-media files entirely.
        #[cfg(windows)]
        let (is_dir, is_file, meta_opt) = {
            let Ok(meta) = item.metadata() else {
                continue;
            };
            if metadata_is_symlink_or_reparse(&meta) {
                continue;
            }
            (meta.is_dir(), meta.is_file(), Some(meta))
        };

        #[cfg(not(windows))]
        let (is_dir, is_file, meta_opt) = {
            let Ok(ft) = item.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            (ft.is_dir(), ft.is_file(), None::<fs::Metadata>)
        };

        if is_dir {
            let path = item.path();
            if is_ignored_thumbnail_dir(&path) {
                continue;
            }
            let next_proxy = task.in_proxy_dir
                || name.eq_ignore_ascii_case("SUB")
                || name.eq_ignore_ascii_case("PROXY");
            subdirs.push(DirTask {
                dir: path,
                rel: join_relative(&task.rel, &name),
                in_proxy_dir: next_proxy,
            });
            continue;
        }

        if !is_file {
            continue;
        }

        let Some(category) = classify_file_name(&name, task.in_proxy_dir) else {
            continue;
        };

        let path = item.path();
        let meta = match meta_opt {
            Some(m) => m,
            None => {
                let Ok(m) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if metadata_is_symlink_or_reparse(&m) || !m.is_file() {
                    continue;
                }
                m
            }
        };

        let count = discovered_count.fetch_add(1, Ordering::Relaxed) + 1;
        if count > MAX_SCAN_FILES {
            limit_exceeded.store(true, Ordering::Relaxed);
            return Err("单次最多扫描 150,000 个素材，请缩小来源目录".into());
        }

        let relative = join_relative(&task.rel, &name);
        let name_owned = name.into_owned();
        if let Some(sender) = tx {
            if let Ok(mut guard) = last_emit.try_lock() {
                if guard.elapsed().as_millis() > 120 {
                    *guard = Instant::now();
                    let _ = sender.try_send(TransferActivity {
                        kind: "scan".into(),
                        label: "正在扫描素材".into(),
                        current: strip_verbatim(&path),
                        count,
                        ..Default::default()
                    });
                }
            }
        }

        found.push(DiscoveredFile {
            path,
            relative,
            name: name_owned,
            size: meta.len(),
            modified_ms: metadata_modified_ms(&meta),
            category,
        });
    }
    Ok(())
}

fn build_media_file(
    entry: DiscoveredFile,
    max_qt_ms: i64,
    io_buf: &mut Vec<u8>,
    date_cache: &mut DateFormatCache,
) -> MediaFile {
    let mut captured_ms = entry.modified_ms;
    let mut date_source = "modified";
    let mut model: Option<String> = None;

    if entry.category == "photo" {
        let (exif_ms, exif_model) = read_photo_metadata_with_buf(&entry.path, io_buf);
        model = exif_model;
        if let Some(ms) = exif_ms {
            captured_ms = ms;
            date_source = "exif";
        }
    } else if is_quicktime_ext(&entry.name) {
        if let Some(ms) = read_quicktime_date_with_buf(&entry.path, entry.size, max_qt_ms, io_buf) {
            captured_ms = ms;
            date_source = "quicktime";
        }
    }

    let src_str = strip_verbatim(&entry.path);
    let mut hasher = Sha256::new();
    hasher.update(src_str.as_bytes());
    let digest = hasher.finalize();
    let id = hex::encode(&digest[..12]);

    MediaFile {
        id,
        source: src_str,
        relative: entry.relative,
        name: entry.name,
        size: entry.size,
        captured_ms,
        date: date_cache.format_date_ms(captured_ms),
        date_label: date_label(date_source),
        date_source: date_source.into(),
        category: entry.category.into(),
        model,
    }
}

pub fn scan_media<F>(
    source: &str,
    cancel: &AtomicBool,
    mut on_activity: F,
) -> Result<ScanOutput, String>
where
    F: FnMut(TransferActivity),
{
    let source_path = Path::new(source.trim());
    if !source_path.exists() || !source_path.is_dir() {
        return Err(format!("无法读取素材来源：目录不存在或不可访问（{}）", source));
    }
    if is_symlink_or_reparse(source_path) {
        return Err("来源路径包含符号链接或目录联接，请选择真实目录".into());
    }
    let root_path = fs::canonicalize(source_path).unwrap_or_else(|_| source_path.to_path_buf());
    let root_str = strip_verbatim(&root_path);
    let root_clean = PathBuf::from(&root_str);

    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let discovered_count = AtomicUsize::new(0);
    let limit_exceeded = AtomicBool::new(false);
    let last_emit = Mutex::new(Instant::now());

    // Phase 1: Fast directory discovery (zero redundant stat calls; parallelized across subdirectories).
    let mut root_subdirs: Vec<DirTask> = Vec::new();
    let mut discovered: Vec<DiscoveredFile> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    let root_task = DirTask {
        dir: root_clean.clone(),
        rel: String::new(),
        in_proxy_dir: false,
    };
    scan_directory_entries(
        &root_task,
        true,
        cancel,
        &limit_exceeded,
        &discovered_count,
        &mut root_subdirs,
        &mut discovered,
        &mut warnings,
        &last_emit,
        None,
    )?;

    if !root_subdirs.is_empty() {
        let dir_workers = if root_subdirs.len() >= 2 {
            cores.clamp(2, 4).min(root_subdirs.len())
        } else {
            1
        };

        if dir_workers == 1 {
            let mut stack = root_subdirs;
            let (tx, rx) = mpsc::sync_channel::<TransferActivity>(8);
            while let Some(task) = stack.pop() {
                scan_directory_entries(
                    &task,
                    false,
                    cancel,
                    &limit_exceeded,
                    &discovered_count,
                    &mut stack,
                    &mut discovered,
                    &mut warnings,
                    &last_emit,
                    Some(&tx),
                )?;
                while let Ok(act) = rx.try_recv() {
                    on_activity(act);
                }
            }
        } else {
            let queue_state = (
                Mutex::new((VecDeque::from(root_subdirs), 0usize)),
                Condvar::new(),
            );
            let merged_files = Mutex::new(discovered);
            let merged_warnings = Mutex::new(warnings);
            let first_err: Mutex<Option<String>> = Mutex::new(None);
            let (tx, rx) = mpsc::sync_channel::<TransferActivity>(16);

            std::thread::scope(|s| {
                for _ in 0..dir_workers {
                    let tx_clone = tx.clone();
                    let queue_ref = &queue_state;
                    let files_ref = &merged_files;
                    let warnings_ref = &merged_warnings;
                    let err_ref = &first_err;
                    let count_ref = &discovered_count;
                    let limit_ref = &limit_exceeded;
                    let emit_ref = &last_emit;
                    s.spawn(move || {
                        let mut local_files = Vec::new();
                        let mut local_warnings = Vec::new();
                        let mut local_subdirs = Vec::new();

                        loop {
                            let task = {
                                let (lock, cvar) = queue_ref;
                                let mut guard = lock.lock().unwrap();
                                loop {
                                    if cancel.load(Ordering::Relaxed)
                                        || limit_ref.load(Ordering::Relaxed)
                                    {
                                        cvar.notify_all();
                                        break None;
                                    }
                                    if let Some(t) = guard.0.pop_front() {
                                        guard.1 += 1;
                                        break Some(t);
                                    }
                                    if guard.1 == 0 {
                                        cvar.notify_all();
                                        break None;
                                    }
                                    guard = cvar.wait(guard).unwrap();
                                }
                            };

                            let Some(task) = task else {
                                break;
                            };

                            local_subdirs.clear();
                            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                scan_directory_entries(
                                    &task,
                                    false,
                                    cancel,
                                    limit_ref,
                                    count_ref,
                                    &mut local_subdirs,
                                    &mut local_files,
                                    &mut local_warnings,
                                    emit_ref,
                                    Some(&tx_clone),
                                )
                            }));

                            {
                                let (lock, cvar) = queue_ref;
                                let mut guard = lock.lock().unwrap();
                                if matches!(res, Ok(Ok(()))) {
                                    for sub in local_subdirs.drain(..) {
                                        guard.0.push_back(sub);
                                    }
                                }
                                guard.1 -= 1;
                                if !guard.0.is_empty() || guard.1 == 0 || !matches!(res, Ok(Ok(()))) {
                                    cvar.notify_all();
                                }
                            }

                            if let Err(e) = res.unwrap_or_else(|panic| std::panic::resume_unwind(panic)) {
                                let mut eg = err_ref.lock().unwrap();
                                if eg.is_none() {
                                    *eg = Some(e);
                                }
                                break;
                            }
                        }

                        if !local_files.is_empty() {
                            files_ref.lock().unwrap().append(&mut local_files);
                        }
                        if !local_warnings.is_empty() {
                            warnings_ref.lock().unwrap().append(&mut local_warnings);
                        }
                    });
                }
                drop(tx);
                while let Ok(act) = rx.recv() {
                    on_activity(act);
                }
            });

            if let Some(err) = first_err.into_inner().unwrap() {
                return Err(err);
            }
            discovered = merged_files.into_inner().unwrap();
            warnings = merged_warnings.into_inner().unwrap();
        }
    }

    if cancel.load(Ordering::Relaxed) {
        return Err("任务已取消".into());
    }
    if limit_exceeded.load(Ordering::Relaxed) || discovered.len() > MAX_SCAN_FILES {
        return Err("单次最多扫描 150,000 个素材，请缩小来源目录".into());
    }

    // Phase 2: Parallel metadata extraction (EXIF / QuickTime / SHA-256 ID) with reused buffers.
    let total = discovered.len();
    let max_qt_ms = Local::now().timestamp_millis() + 366 * 86_400_000;
    let mut files: Vec<MediaFile> = Vec::with_capacity(total);

    if total <= 16 {
        let mut io_buf = Vec::with_capacity(PHOTO_HEADER_READ_BYTES);
        let mut date_cache = DateFormatCache::new();
        for entry in discovered {
            if cancel.load(Ordering::Relaxed) {
                return Err("任务已取消".into());
            }
            files.push(build_media_file(entry, max_qt_ms, &mut io_buf, &mut date_cache));
        }
    } else {
        let meta_workers = cores.clamp(2, 8).min((total + 15) / 16).max(1);
        let slots: Vec<Mutex<Option<DiscoveredFile>>> =
            discovered.into_iter().map(|d| Mutex::new(Some(d))).collect();
        let next_idx = AtomicUsize::new(0);
        let processed = AtomicUsize::new(0);
        let collected = Mutex::new(Vec::<MediaFile>::with_capacity(total));
        let (tx, rx) = mpsc::sync_channel::<TransferActivity>(16);

        std::thread::scope(|s| {
            for _ in 0..meta_workers {
                let tx_clone = tx.clone();
                let slots_ref = &slots;
                let next_ref = &next_idx;
                let done_ref = &processed;
                let collected_ref = &collected;
                let emit_ref = &last_emit;
                s.spawn(move || {
                    let mut io_buf = Vec::with_capacity(PHOTO_HEADER_READ_BYTES);
                    let mut date_cache = DateFormatCache::new();
                    let mut local_out = Vec::with_capacity(total / meta_workers + 16);
                    const CHUNK: usize = 16;

                    loop {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        let start = next_ref.fetch_add(CHUNK, Ordering::Relaxed);
                        if start >= total {
                            break;
                        }
                        let end = (start + CHUNK).min(total);
                        for idx in start..end {
                            if cancel.load(Ordering::Relaxed) {
                                break;
                            }
                            let Some(entry) = slots_ref[idx].lock().unwrap().take() else {
                                continue;
                            };
                            let mf = build_media_file(entry, max_qt_ms, &mut io_buf, &mut date_cache);
                            let done = done_ref.fetch_add(1, Ordering::Relaxed) + 1;
                            if let Ok(mut guard) = emit_ref.try_lock() {
                                if guard.elapsed().as_millis() > 120 {
                                    *guard = Instant::now();
                                    let _ = tx_clone.try_send(TransferActivity {
                                        kind: "scan".into(),
                                        label: "正在扫描素材".into(),
                                        current: mf.source.clone(),
                                        index: done,
                                        count: total,
                                        progress: ratio(done as u64, total as u64),
                                        ..Default::default()
                                    });
                                }
                            }
                            local_out.push(mf);
                        }
                    }

                    if !local_out.is_empty() {
                        collected_ref.lock().unwrap().append(&mut local_out);
                    }
                });
            }
            drop(tx);
            while let Ok(act) = rx.recv() {
                on_activity(act);
            }
        });

        if cancel.load(Ordering::Relaxed) {
            return Err("任务已取消".into());
        }
        files = collected.into_inner().unwrap();
    }

    // Propagate primary media timestamp to related proxy/sidecar files only if needed.
    let has_secondary_fallback = files
        .iter()
        .any(|f| f.date_source == "modified" && (f.category == "proxy" || f.category == "sidecar"));
    if has_secondary_fallback {
        let mut primary_map: HashMap<String, i64> = HashMap::new();
        for f in &files {
            if f.date_source != "modified" && (f.category == "photo" || f.category == "video") {
                primary_map.insert(related_key(&f.source), f.captured_ms);
            }
        }
        if !primary_map.is_empty() {
            let mut date_cache = DateFormatCache::new();
            for f in &mut files {
                if f.date_source == "modified" && (f.category == "proxy" || f.category == "sidecar")
                {
                    if let Some(&ms) = primary_map.get(&related_key(&f.source)) {
                        f.captured_ms = ms;
                        f.date = date_cache.format_date_ms(ms);
                        f.date_source = "related".into();
                        f.date_label = date_label("related");
                    }
                }
            }
        }
    }

    files.sort_unstable_by(|a, b| {
        a.captured_ms
            .cmp(&b.captured_ms)
            .then_with(|| a.relative.cmp(&b.relative))
    });

    Ok(ScanOutput {
        root: root_str,
        files,
        warnings,
    })
}

fn related_key(source: &str) -> String {
    let p = Path::new(source);
    let parent = p.parent().map(|d| d.to_string_lossy()).unwrap_or_default();
    let stem = p.file_stem().map(|s| s.to_string_lossy()).unwrap_or_default();
    let mut out = String::with_capacity(parent.len() + 1 + stem.len());
    out.push_str(&parent);
    out.push('/');
    out.push_str(&stem);
    out.make_ascii_lowercase();
    out
}

pub fn strip_verbatim(path: &Path) -> String {
    let s = path.to_string_lossy();
    #[cfg(windows)]
    {
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{rest}");
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return rest.to_string();
        }
    }
    s.into_owned()
}

pub fn build_batches(files: &[MediaFile], gap_minutes: i32) -> Vec<MediaBatch> {
    let gap_ms = (gap_minutes.max(1) as i64) * 60_000;
    let mut batches: Vec<MediaBatch> = Vec::new();
    let mut current: Vec<&MediaFile> = Vec::new();

    let flush = |group: &mut Vec<&MediaFile>, out: &mut Vec<MediaBatch>| {
        if group.is_empty() {
            return;
        }
        let first = group.first().unwrap();
        let last = group.last().unwrap();
        let total: u64 = group.iter().map(|f| f.size).sum();
        out.push(MediaBatch {
            id: format!("{}-{}-{}", first.date, out.len(), first.id),
            date: first.date.clone(),
            start: format_clock(first.captured_ms),
            end: format_clock(last.captured_ms),
            bytes: total,
            ids: group.iter().map(|f| f.id.clone()).collect(),
        });
        group.clear();
    };

    for file in files {
        if let Some(prev) = current.last() {
            if prev.date != file.date || (file.captured_ms - prev.captured_ms).abs() > gap_ms {
                flush(&mut current, &mut batches);
            }
        }
        current.push(file);
    }
    flush(&mut current, &mut batches);
    batches
}

fn output_relative(
    file: &MediaFile,
    settings: &AppSettings,
    safe_project: &str,
    safe_device: &str,
    has_format_layer: bool,
) -> Result<PathBuf, String> {
    let rules = &settings.rules;
    let file_path = Path::new(&file.name);
    let ext_upper = file_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_uppercase();
    let rename_lrf = rules.rename_lrf && ext_upper == "LRF";
    let extension = if rename_lrf {
        ".mp4".to_string()
    } else {
        file_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{e}"))
            .unwrap_or_default()
    };
    let stem = file_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&file.name);
    let original = if rename_lrf {
        format!("{stem}_LRF")
    } else {
        stem.to_string()
    };

    let tmpl = rules.filename.trim();
    let raw_name = if tmpl.is_empty() {
        original
    } else {
        let model = file.model.as_deref().unwrap_or(settings.device.as_str());
        let replaced = tmpl
            .replace("{date}", &file.date)
            .replace("{time}", &format_time_hms(file.captured_ms))
            .replace("{model}", model)
            .replace("{device}", &settings.device)
            .replace("{original}", &original);
        if replaced.contains('{') || replaced.contains('}') {
            return Err("文件名模板仅支持 {date}、{time}、{model}、{device}、{original}".into());
        }
        replaced
    };
    let filename = format!("{}{}", safe_segment(&raw_name), extension);

    let format_dir = match file.category.as_str() {
        "photo" => if rules.separate_photos { ext_upper } else { "PHOTO".into() },
        "video" => "VIDEO".into(),
        "proxy" => if rules.separate_sidecars {
            if ext_upper == "LRF" { "LRF".into() } else { "PROXY".into() }
        } else {
            "VIDEO".into()
        },
        _ => if rules.separate_sidecars { ext_upper } else { "OTHER".into() },
    };

    let needs_original_parts = rules.mode == "original" || rules.layers.iter().any(|l| l == "original");
    let original_parts: Vec<String> = if needs_original_parts {
        let rel_parent = Path::new(&file.relative).parent().unwrap_or(Path::new(""));
        rel_parent
            .components()
            .filter_map(|c| match c {
                Component::Normal(s) => Some(safe_segment(&s.to_string_lossy())),
                _ => None,
            })
            .collect()
    } else {
        Vec::new()
    };

    let mut out = PathBuf::new();
    if rules.mode == "original" {
        out.push(safe_project);
        out.push(safe_device);
        for p in &original_parts {
            out.push(p);
        }
        out.push(&filename);
        return Ok(out);
    }

    for layer in &rules.layers {
        match layer.as_str() {
            "project" => out.push(safe_project),
            "device" => out.push(safe_device),
            "date" => out.push(&file.date),
            "original" => {
                for p in &original_parts {
                    out.push(p);
                }
            }
            "format" => out.push(&format_dir),
            _ => {}
        }
    }
    if !has_format_layer {
        out.push(&format_dir);
    }
    out.push(&filename);
    Ok(out)
}

fn nearest_existing_dir(target: &Path) -> Result<PathBuf, String> {
    let mut cur = target.to_path_buf();
    while !cur.exists() {
        match cur.parent() {
            Some(p) if p != cur => cur = p.to_path_buf(),
            _ => return Err(format!("找不到目标磁盘或网络共享：{}", target.display())),
        }
    }
    if !cur.is_dir() {
        return Err(format!("目标路径的已有部分不是文件夹：{}", cur.display()));
    }
    Ok(cur)
}

pub(super) fn comparison_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(strip_verbatim(path).to_lowercase())
    }
    #[cfg(unix)]
    {
        path.to_path_buf()
    }
}

fn is_overlapping(a: &Path, b: &Path) -> bool {
    let a = comparison_path(a);
    let b = comparison_path(b);
    a.starts_with(&b) || b.starts_with(&a)
}

fn suffixed_path(path: &Path, number: usize) -> PathBuf {
    let parent = path.parent().unwrap_or(Path::new(""));
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    parent.join(format!("{stem}_{number}{ext}"))
}

#[allow(dead_code)]
pub fn build_plan(
    source: &str,
    files: &[MediaFile],
    settings: &AppSettings,
) -> Result<ArchivePlan, String> {
    let refs: Vec<&MediaFile> = files.iter().collect();
    build_plan_refs(source, &refs, settings)
}

pub fn build_plan_refs(
    source: &str,
    files: &[&MediaFile],
    settings: &AppSettings,
) -> Result<ArchivePlan, String> {
    let dest_trimmed = settings.destination.trim();
    let dest_path = PathBuf::from(dest_trimmed);
    if dest_trimmed.is_empty() || !dest_path.is_absolute() {
        return Err("请选择绝对路径作为目标素材库".into());
    }
    if settings.project.trim().is_empty() || settings.device.trim().is_empty() {
        return Err("请填写项目名称和设备名称".into());
    }
    if files.is_empty() {
        return Err("请至少选择一个素材".into());
    }
    let src_path = PathBuf::from(source);
    let existing_dest = nearest_existing_dir(&dest_path)?;
    let src_resolved = match fs::canonicalize(&src_path) {
        Ok(path) => path,
        Err(e) if e.kind() == io::ErrorKind::NotFound => src_path.clone(),
        Err(e) => return Err(format!("无法解析素材来源：{}", e)),
    };
    let mut dest_resolved = fs::canonicalize(&existing_dest)
        .map_err(|e| format!("无法解析目标素材库：{}", e))?;
    let dest_suffix = dest_path.strip_prefix(&existing_dest).unwrap_or(Path::new(""));
    for component in dest_suffix.components() {
        match component {
            Component::ParentDir => {
                dest_resolved.pop();
            }
            Component::Normal(part) => dest_resolved.push(part),
            _ => {}
        }
    }
    if is_overlapping(&src_path, &dest_path) || is_overlapping(&src_resolved, &dest_resolved) {
        return Err("素材来源与目标不能相同或互相包含".into());
    }

    let safe_project = safe_segment(&settings.project);
    let safe_device = safe_segment(&settings.device);
    let has_format_layer = settings.rules.layers.iter().any(|l| l == "format");

    let mut entries = Vec::with_capacity(files.len());
    let mut warnings = Vec::new();
    let mut seen: HashSet<String> = HashSet::with_capacity(files.len());
    let mut total_bytes: u64 = 0;

    if safe_project != settings.project.trim() || safe_device != settings.device.trim() {
        warnings.push("项目名或设备名中的无效路径字符已替换为下划线".into());
    }

    for file in files {
        let rel = output_relative(file, settings, &safe_project, &safe_device, has_format_layer)?;
        let preferred = dest_path.join(&rel);
        let mut candidate = preferred.clone();
        let mut suffix = 2usize;
        let mut candidate_str = candidate.to_string_lossy().into_owned();
        let mut key = candidate_str.to_ascii_lowercase();
        while !seen.insert(key) {
            candidate = suffixed_path(&preferred, suffix);
            suffix += 1;
            candidate_str = candidate.to_string_lossy().into_owned();
            key = candidate_str.to_ascii_lowercase();
        }
        if suffix > 2 {
            if let Some(name) = candidate.file_name().and_then(|n| n.to_str()) {
                warnings.push(format!("同批同名文件已分配序号：{name}"));
            }
        }
        let rel_out = candidate
            .strip_prefix(&dest_path)
            .unwrap_or(&rel)
            .to_string_lossy()
            .into_owned();
        total_bytes = total_bytes.saturating_add(file.size);
        entries.push(PlanEntry {
            id: file.id.clone(),
            source: file.source.clone(),
            destination: candidate_str,
            relative: rel_out,
            size: file.size,
        });
    }

    let free_bytes = disk_space(&existing_dest).map(|s| s.0);
    if let Some(free) = free_bytes {
        if total_bytes.saturating_add(1024 * 1024) > free {
            return Err("目标磁盘空间不足，请更换目标目录或减少素材".into());
        }
    } else {
        warnings.push("无法获取可用空间，写入时仍会检测空间不足".into());
    }

    Ok(ArchivePlan {
        id: Uuid::new_v4().simple().to_string(),
        root: dest_path.to_string_lossy().to_string(),
        free_bytes,
        total_bytes,
        warnings,
        entries,
    })
}

#[allow(dead_code)]
pub fn hash_file(path: &Path, cancel: &AtomicBool) -> Result<String, String> {
    hash_file_with_buf(path, cancel, &mut vec![0; 256 * 1024])
}

fn hash_file_with_buf(path: &Path, cancel: &AtomicBool, buf: &mut [u8]) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("无法打开文件校验：{}", e))?;
    let mut hasher = Sha256::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("任务已取消".into());
        }
        let n = file.read(buf).map_err(|e| format!("校验读取失败：{}", e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn duplicate_hash(entry: &PlanEntry, cancel: &AtomicBool, buf: &mut [u8]) -> Result<Option<String>, String> {
    let target = Path::new(&entry.destination);
    let metadata = match fs::metadata(target) {
        Ok(metadata) => metadata,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("无法读取目标文件属性：{}", e)),
    };
    if !metadata.is_file() || metadata.len() != entry.size {
        return Ok(None);
    }
    let src_hash = hash_file_with_buf(Path::new(&entry.source), cancel, buf)?;
    let dst_hash = hash_file_with_buf(target, cancel, buf)?;
    Ok((src_hash == dst_hash).then_some(src_hash))
}

struct StagedImport<'a> {
    path: &'a Path,
    pending: bool,
}

impl Drop for StagedImport<'_> {
    fn drop(&mut self) {
        if self.pending {
            let _ = fs::remove_file(self.path);
        }
    }
}

pub fn execute_import<F>(
    plan: &ArchivePlan,
    manifests_dir: &Path,
    cancel: &AtomicBool,
    mut on_activity: F,
) -> (ImportReport, io::Result<()>)
where
    F: FnMut(TransferActivity),
{
    let started: DateTime<Local> = Local::now();
    let report_id = Uuid::new_v4().simple().to_string();
    let count = plan.entries.len();
    let total_bytes = plan.total_bytes;
    let mut done_bytes: u64 = 0;
    let start_instant = Instant::now();
    let mut results: Vec<ReportEntry> = Vec::with_capacity(count);
    let mut copy_buf = vec![0; 512 * 1024];
    let mut hash_buf = vec![0; 256 * 1024];

    for (idx, entry) in plan.entries.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            results.push(ReportEntry {
                source: entry.source.clone(),
                destination: entry.destination.clone(),
                size: entry.size,
                status: "cancelled".into(),
                sha256: String::new(),
                error: "任务已取消".into(),
            });
            continue;
        }

        let src_path = Path::new(&entry.source);
        let preferred_target = Path::new(&entry.destination);
        let mut target_path = preferred_target.to_path_buf();

        if let Some(parent) = target_path.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                results.push(ReportEntry {
                    source: entry.source.clone(),
                    destination: entry.destination.clone(),
                    size: entry.size,
                    status: "failed".into(),
                    sha256: String::new(),
                    error: format!("创建目标目录失败：{}", e),
                });
                continue;
            }
        }

        let skipped_hash = match duplicate_hash(entry, cancel, &mut hash_buf) {
            Ok(hash) => hash,
            Err(e) => {
                let status = if cancel.load(Ordering::Relaxed) { "cancelled" } else { "failed" };
                results.push(ReportEntry {
                    source: entry.source.clone(),
                    destination: entry.destination.clone(),
                    size: entry.size,
                    status: status.into(),
                    sha256: String::new(),
                    error: e,
                });
                continue;
            }
        };

        if let Some(hash) = skipped_hash {
            done_bytes = done_bytes.saturating_add(entry.size);
            on_activity(TransferActivity {
                kind: "verify".into(),
                label: "正在校验重复文件".into(),
                current: entry.relative.clone(),
                index: idx + 1,
                count,
                file_bytes: entry.size,
                file_total: entry.size,
                done_bytes,
                total_bytes,
                speed: speed_bps(done_bytes, start_instant),
                progress: ratio(done_bytes, total_bytes),
                message: Some(format!("一致，已跳过：{}", entry.relative)),
            });
            results.push(ReportEntry {
                source: entry.source.clone(),
                destination: target_path.to_string_lossy().to_string(),
                size: entry.size,
                status: "skipped".into(),
                sha256: hash,
                error: String::new(),
            });
            continue;
        }

        let mut suffix = 2;
        while target_path.exists() {
            target_path = suffixed_path(preferred_target, suffix);
            suffix += 1;
        }

        // Stream copy to a unique temp file in the target folder, computing source SHA-256 on the fly.
        let parent = target_path.parent().unwrap_or(Path::new("."));
        let temp_path = parent.join(format!(".cam-tmp-{}", Uuid::new_v4().simple()));

        let copy_result = (|| -> Result<String, String> {
            let mut reader = File::open(src_path).map_err(|e| format!("无法打开源文件：{}", e))?;
            let mut staged = StagedImport { path: &temp_path, pending: false };
            let mut writer = File::options().write(true).create_new(true).open(&temp_path)
                .map_err(|e| format!("无法创建暂存文件：{}", e))?;
            staged.pending = true;
            let mut src_hasher = Sha256::new();
            let mut file_done: u64 = 0;
            let mut last_emit = Instant::now();

            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err("任务已取消".into());
                }
                let n = reader.read(&mut copy_buf).map_err(|e| format!("读取源文件失败：{}", e))?;
                if n == 0 {
                    break;
                }
                writer.write_all(&copy_buf[..n]).map_err(|e| format!("写入目标失败：{}", e))?;
                src_hasher.update(&copy_buf[..n]);
                file_done += n as u64;
                if last_emit.elapsed().as_millis() > 100 {
                    let overall = done_bytes.saturating_add(file_done);
                    on_activity(TransferActivity {
                        kind: "copy".into(),
                        label: "正在复制素材".into(),
                        current: entry.relative.clone(),
                        index: idx + 1,
                        count,
                        file_bytes: file_done,
                        file_total: entry.size,
                        done_bytes: overall,
                        total_bytes,
                        speed: speed_bps(overall, start_instant),
                        progress: ratio(overall, total_bytes),
                        message: None,
                    });
                    last_emit = Instant::now();
                }
            }
            if let Ok(modified) = reader.metadata().and_then(|metadata| metadata.modified()) {
                let _ = writer.set_modified(modified);
            }
            writer.sync_all().map_err(|e| format!("刷盘失败：{}", e))?;
            drop(writer);

            // Re-read the written temp file to verify byte-for-byte SHA-256 integrity.
            on_activity(TransferActivity {
                kind: "verify".into(),
                label: "正在校验 SHA-256".into(),
                current: entry.relative.clone(),
                index: idx + 1,
                count,
                file_bytes: entry.size,
                file_total: entry.size,
                done_bytes: done_bytes.saturating_add(entry.size),
                total_bytes,
                speed: speed_bps(done_bytes.saturating_add(entry.size), start_instant),
                progress: ratio(done_bytes.saturating_add(entry.size), total_bytes),
                message: None,
            });
            let expected_hash = hex::encode(src_hasher.finalize());
            let written_hash = hash_file_with_buf(&temp_path, cancel, &mut hash_buf)?;
            if written_hash != expected_hash {
                return Err("SHA-256 校验不一致，已清理暂存文件".into());
            }

            // Atomically commit without overwriting; retry with suffix on concurrent creation.
            loop {
                match publish_without_overwrite(&temp_path, &target_path) {
                    Ok(()) => {
                        staged.pending = false;
                        return Ok(written_hash);
                    }
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                        target_path = suffixed_path(preferred_target, suffix);
                        suffix += 1;
                    }
                    Err(e) => return Err(format!("安全提交目标文件失败：{}", e)),
                }
            }
        })();

        match copy_result {
            Ok(hash) => {
                done_bytes = done_bytes.saturating_add(entry.size);
                results.push(ReportEntry {
                    source: entry.source.clone(),
                    destination: target_path.to_string_lossy().to_string(),
                    size: entry.size,
                    status: "success".into(),
                    sha256: hash,
                    error: String::new(),
                });
            }
            Err(err) => {
                let status = if cancel.load(Ordering::Relaxed) { "cancelled" } else { "failed" };
                results.push(ReportEntry {
                    source: entry.source.clone(),
                    destination: target_path.to_string_lossy().to_string(),
                    size: entry.size,
                    status: status.into(),
                    sha256: String::new(),
                    error: err,
                });
            }
        }
    }

    let has_failed = results.iter().any(|r| r.status == "failed");
    let has_cancelled = results.iter().any(|r| r.status == "cancelled");
    let status = if has_cancelled {
        "cancelled"
    } else if has_failed {
        "partial"
    } else {
        "completed"
    };

    let manifest_path = manifests_dir.join(format!("{report_id}.json"));
    let report = ImportReport {
        id: report_id,
        status: status.into(),
        started: started.to_rfc3339(),
        finished: Local::now().to_rfc3339(),
        root: plan.root.clone(),
        engine: "dart".into(),
        manifest_path: manifest_path.to_string_lossy().to_string(),
        entries: results,
    };
    let manifest_result = atomic_write_json(&manifest_path, &report);
    (report, manifest_result)
}

fn speed_bps(done: u64, start: Instant) -> f64 {
    let secs = start.elapsed().as_secs_f64().max(0.001);
    (done as f64) / secs
}

fn ratio(done: u64, total: u64) -> f64 {
    if total == 0 {
        1.0
    } else {
        (done as f64 / total as f64).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_private_m4root_thmbnl_case_insensitively() {
        assert!(is_ignored_thumbnail_dir(Path::new("/card/PRIVATE/M4ROOT/THMBNL")));
        assert!(is_ignored_thumbnail_dir(Path::new("E:\\private\\m4root\\thmbnl\\sub")));
        assert!(!is_ignored_thumbnail_dir(Path::new("/card/PRIVATE/M4ROOT/CLIP")));
    }

    #[test]
    fn publish_without_overwrite_refuses_existing_target() {
        let dir = std::env::temp_dir().join(format!("cam-test-atomic-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("tmp.bin");
        let dst = dir.join("target.bin");
        fs::write(&src, b"new").unwrap();
        fs::write(&dst, b"existing").unwrap();

        let err = publish_without_overwrite(&src, &dst).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&dst).unwrap(), b"existing");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn end_to_end_scan_plan_import_verify_and_skip_duplicate() {
        let base = std::env::temp_dir().join(format!("cam-test-e2e-{}", Uuid::new_v4().simple()));
        let src = base.join("card");
        let dst = base.join("library");
        let manifests = base.join("manifests");
        fs::create_dir_all(src.join("DCIM")).unwrap();
        fs::create_dir_all(src.join("PRIVATE/M4ROOT/THMBNL")).unwrap();
        fs::write(src.join("DCIM/IMG_0001.JPG"), b"sample-jpg-bytes").unwrap();
        fs::write(src.join("PRIVATE/M4ROOT/THMBNL/T01.JPG"), b"ignored-thumb").unwrap();

        let cancel = AtomicBool::new(false);
        let scan = scan_media(src.to_str().unwrap(), &cancel, |_| {}).unwrap();
        assert_eq!(scan.files.len(), 1);
        assert_eq!(scan.files[0].name, "IMG_0001.JPG");

        let settings = AppSettings {
            destination: dst.to_string_lossy().to_string(),
            project: "Demo".into(),
            device: "A7M4".into(),
            ..Default::default()
        };
        let plan = build_plan(&scan.root, &scan.files, &settings).unwrap();
        assert_eq!(plan.entries.len(), 1);

        let (report1, manifest1) = execute_import(&plan, &manifests, &cancel, |_| {});
        manifest1.unwrap();
        assert_eq!(report1.status, "completed");
        assert_eq!(report1.entries[0].status, "success");
        assert!(!report1.entries[0].sha256.is_empty());

        // Second run with identical content must skip rather than overwrite.
        let (report2, manifest2) = execute_import(&plan, &manifests, &cancel, |_| {});
        manifest2.unwrap();
        assert_eq!(report2.status, "completed");
        assert_eq!(report2.entries[0].status, "skipped");
        assert_eq!(report2.entries[0].sha256, report1.entries[0].sha256);

        // Source file must always remain untouched.
        assert_eq!(fs::read(src.join("DCIM/IMG_0001.JPG")).unwrap(), b"sample-jpg-bytes");

        let _ = fs::remove_dir_all(&base);
    }

    fn single_file_plan(base: &Path) -> ArchivePlan {
        let source = base.join("source.JPG");
        let destination = base.join("target.JPG");
        fs::write(&source, b"photo").unwrap();
        ArchivePlan {
            id: Uuid::new_v4().simple().to_string(),
            root: base.to_string_lossy().into_owned(),
            free_bytes: None,
            total_bytes: 5,
            warnings: Vec::new(),
            entries: vec![PlanEntry {
                id: "photo".into(),
                source: source.to_string_lossy().into_owned(),
                destination: destination.to_string_lossy().into_owned(),
                relative: "target.JPG".into(),
                size: 5,
            }],
        }
    }

    #[test]
    fn different_size_duplicate_skips_hash_precheck_and_uses_suffix() {
        let base = std::env::temp_dir().join(format!("cam-test-suffix-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&base).unwrap();
        let plan = single_file_plan(&base);
        let entry = &plan.entries[0];
        let cancel = AtomicBool::new(false);
        fs::write(&entry.destination, b"existing").unwrap();

        let mut missing_source = entry.clone();
        missing_source.source = base.join("missing.JPG").to_string_lossy().into_owned();
        assert_eq!(duplicate_hash(&missing_source, &cancel, &mut [0; 32]).unwrap(), None);

        #[cfg(windows)]
        let locked_target = {
            use std::os::windows::fs::OpenOptionsExt;
            let file = File::options().read(true).share_mode(0).open(&entry.destination).unwrap();
            assert!(hash_file(Path::new(&entry.destination), &cancel).is_err());
            file
        };

        let (report, manifest) = execute_import(&plan, &base.join("manifests"), &cancel, |_| {});
        manifest.unwrap();
        #[cfg(windows)]
        drop(locked_target);
        let suffixed = base.join("target_2.JPG");
        assert_eq!(report.entries[0].status, "success");
        assert_eq!(Path::new(&report.entries[0].destination), suffixed);
        assert_eq!(fs::read(suffixed).unwrap(), b"photo");
        assert_eq!(fs::read(&entry.destination).unwrap(), b"existing");
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn import_preserves_source_modification_time() {
        use std::time::Duration;

        let base = std::env::temp_dir().join(format!("cam-test-mtime-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&base).unwrap();
        let plan = single_file_plan(&base);
        let entry = &plan.entries[0];
        File::options().write(true).open(&entry.source).unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(1_234_567_890)).unwrap();
        let source_mtime = fs::metadata(&entry.source).unwrap().modified().unwrap();

        let (report, manifest) = execute_import(&plan, &base.join("manifests"), &AtomicBool::new(false), |_| {});
        manifest.unwrap();
        assert_eq!(report.entries[0].status, "success");
        let target_mtime = fs::metadata(&entry.destination).unwrap().modified().unwrap();
        let delta = target_mtime.duration_since(source_mtime).unwrap_or_else(|e| e.duration());
        assert!(delta <= Duration::from_secs(2), "mtime delta: {delta:?}");
        fs::remove_dir_all(base).unwrap();
    }

    fn build_minimal_tiff(le: bool, model: &str, date_original: &str, exif_offset_pad: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let push_u16 = |buf: &mut Vec<u8>, v: u16| {
            buf.extend_from_slice(&if le { v.to_le_bytes() } else { v.to_be_bytes() });
        };
        let push_u32 = |buf: &mut Vec<u8>, v: u32| {
            buf.extend_from_slice(&if le { v.to_le_bytes() } else { v.to_be_bytes() });
        };

        // Header: byte order + 42 + IFD0 offset (8)
        if le {
            out.extend_from_slice(b"II");
        } else {
            out.extend_from_slice(b"MM");
        }
        push_u16(&mut out, 42);
        push_u32(&mut out, 8);

        let mut model_bytes = model.as_bytes().to_vec();
        model_bytes.push(0);
        let mut date_bytes = date_original.as_bytes().to_vec();
        date_bytes.push(0);

        // IFD0 at offset 8: 2 entries (Model 0x0110, ExifIFD 0x8769) + next IFD (4 bytes)
        // Size of IFD0 = 2 + 2*12 + 4 = 30 -> ends at 38
        let model_offset = 38u32;
        let exif_ifd_offset = 38u32 + model_bytes.len() as u32 + exif_offset_pad as u32;
        let date_offset = exif_ifd_offset + 2 + 12 + 4;

        push_u16(&mut out, 2);
        // Entry 1: Model (0x0110), ASCII (2)
        push_u16(&mut out, 0x0110);
        push_u16(&mut out, 2);
        push_u32(&mut out, model_bytes.len() as u32);
        if model_bytes.len() <= 4 {
            let mut inline = [0u8; 4];
            inline[..model_bytes.len()].copy_from_slice(&model_bytes);
            out.extend_from_slice(&inline);
        } else {
            push_u32(&mut out, model_offset);
        }
        // Entry 2: ExifIFD (0x8769), LONG (4)
        push_u16(&mut out, 0x8769);
        push_u16(&mut out, 4);
        push_u32(&mut out, 1);
        push_u32(&mut out, exif_ifd_offset);
        // Next IFD = 0
        push_u32(&mut out, 0);

        out.extend_from_slice(&model_bytes);
        if exif_offset_pad > 0 {
            out.resize(out.len() + exif_offset_pad, 0);
        }

        // ExifIFD: 1 entry (DateTimeOriginal 0x9003)
        push_u16(&mut out, 1);
        push_u16(&mut out, 0x9003);
        push_u16(&mut out, 2);
        push_u32(&mut out, date_bytes.len() as u32);
        push_u32(&mut out, date_offset);
        push_u32(&mut out, 0);
        out.extend_from_slice(&date_bytes);
        out
    }

    fn build_minimal_jpeg(tiff: &[u8], pre_app0_pad: usize) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8];
        if pre_app0_pad > 0 {
            let mut remaining = pre_app0_pad;
            while remaining > 0 {
                let chunk = remaining.min(60_000);
                out.extend_from_slice(&[0xFF, 0xE0]);
                out.extend_from_slice(&((chunk + 2) as u16).to_be_bytes());
                out.resize(out.len() + chunk, 0);
                remaining -= chunk;
            }
        }
        let app1_len = (2 + 6 + tiff.len()) as u16;
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&app1_len.to_be_bytes());
        out.extend_from_slice(b"Exif\0\0");
        out.extend_from_slice(tiff);
        out.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02, 0xFF, 0xD9]);
        out
    }

    fn build_minimal_mp4(creation_secs_1904: u32, mdat_bytes: usize) -> Vec<u8> {
        let mut out = Vec::new();
        // ftyp atom (16 bytes)
        out.extend_from_slice(&16u32.to_be_bytes());
        out.extend_from_slice(b"ftypisom");
        out.extend_from_slice(&0u32.to_be_bytes());
        // mdat atom
        let mdat_len = (8 + mdat_bytes) as u32;
        out.extend_from_slice(&mdat_len.to_be_bytes());
        out.extend_from_slice(b"mdat");
        out.resize(out.len() + mdat_bytes, 0xAA);
        // moov -> mvhd (version 0)
        let mut mvhd = Vec::new();
        mvhd.extend_from_slice(&28u32.to_be_bytes());
        mvhd.extend_from_slice(b"mvhd");
        mvhd.extend_from_slice(&[0u8; 4]); // version 0 + flags
        mvhd.extend_from_slice(&creation_secs_1904.to_be_bytes());
        mvhd.extend_from_slice(&[0u8; 12]);
        let moov_len = (8 + mvhd.len()) as u32;
        out.extend_from_slice(&moov_len.to_be_bytes());
        out.extend_from_slice(b"moov");
        out.extend_from_slice(&mvhd);
        out
    }

    #[test]
    fn fast_exif_matches_kamadak_on_jpeg_tiff_and_distant_ifd() {
        let base = std::env::temp_dir().join(format!("cam-test-exif-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&base).unwrap();

        let expected_ms = parse_exif_datetime("2025:06:15 14:30:45").unwrap();
        let mut buf = Vec::new();

        // 1. Little-endian JPEG (inline within 32 KB)
        let jpg_le = base.join("le.jpg");
        let tiff_le = build_minimal_tiff(true, "ILCE-7M4", "2025:06:15 14:30:45", 0);
        let jpg_bytes = build_minimal_jpeg(&tiff_le, 0);
        fs::write(&jpg_le, &jpg_bytes).unwrap();
        let fast_le = read_photo_metadata_with_buf(&jpg_le, &mut buf);
        let ref_le = read_exif_via_kamadak(&mut io::Cursor::new(&jpg_bytes));
        assert_eq!(fast_le, (Some(expected_ms), Some("ILCE-7M4".into())));
        assert_eq!(fast_le, ref_le);

        // 2. Big-endian JPEG with APP1 positioned past the 32 KB initial read window
        let jpg_be = base.join("be_far.jpg");
        let tiff_be = build_minimal_tiff(false, "GFX100 II", "2025:06:15 14:30:45", 0);
        let jpg_be_bytes = build_minimal_jpeg(&tiff_be, 48 * 1024);
        fs::write(&jpg_be, &jpg_be_bytes).unwrap();
        let fast_be = read_photo_metadata_with_buf(&jpg_be, &mut buf);
        let ref_be = read_exif_via_kamadak(&mut io::Cursor::new(&jpg_be_bytes));
        assert_eq!(fast_be, (Some(expected_ms), Some("GFX100 II".into())));
        assert_eq!(fast_be, ref_be);

        // 3. Large RAW/TIFF whose ExifIFD sits past 3 MB (beyond old 2 MB prefix cap)
        let raw_far = base.join("distant.arw");
        let tiff_far = build_minimal_tiff(true, "ILCE-1", "2025:06:15 14:30:45", 3 * 1024 * 1024);
        fs::write(&raw_far, &tiff_far).unwrap();
        let fast_raw = read_photo_metadata_with_buf(&raw_far, &mut buf);
        assert_eq!(fast_raw, (Some(expected_ms), Some("ILCE-1".into())));

        // 4. QuickTime / MP4 with mdat before moov
        let mp4 = base.join("clip.mp4");
        let unix_secs: i64 = 1_750_000_000;
        let qt_secs: u32 = (unix_secs + 2_082_844_800) as u32;
        let mp4_bytes = build_minimal_mp4(qt_secs, 256 * 1024);
        fs::write(&mp4, &mp4_bytes).unwrap();
        let max_ms = Local::now().timestamp_millis() + 366 * 86_400_000;
        let qt_ms = read_quicktime_date_with_buf(&mp4, mp4_bytes.len() as u64, max_ms, &mut buf);
        assert_eq!(qt_ms, Some(unix_secs * 1000));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn parallel_scan_classifies_proxies_propagates_sidecar_dates_and_cancels() {
        let base = std::env::temp_dir().join(format!("cam-test-par-{}", Uuid::new_v4().simple()));
        let tiff = build_minimal_tiff(true, "ILCE-7M4", "2025:07:20 09:15:00", 0);
        let jpg_bytes = build_minimal_jpeg(&tiff, 0);
        let expected_ms = parse_exif_datetime("2025:07:20 09:15:00").unwrap();
        let unix_secs: i64 = 1_753_000_000;
        let mp4_bytes = build_minimal_mp4((unix_secs + 2_082_844_800) as u32, 4096);

        // Create multiple directories so both parallel dir walk and parallel metadata extraction run.
        for d in 0..4 {
            let dir = base.join(format!("DCIM/10{d}MSDCF"));
            fs::create_dir_all(&dir).unwrap();
            for i in 0..10 {
                fs::write(dir.join(format!("DSC_{d}_{i:03}.JPG")), &jpg_bytes).unwrap();
            }
            // Non-media file should be skipped cleanly.
            fs::write(dir.join("notes.txt"), b"ignore me").unwrap();
        }
        // Video + sidecar + proxy directory + ignored thumbnail directory
        let clip_dir = base.join("PRIVATE/M4ROOT/CLIP");
        let sub_dir = base.join("PRIVATE/M4ROOT/SUB");
        let thumb_dir = base.join("PRIVATE/M4ROOT/THMBNL");
        fs::create_dir_all(&clip_dir).unwrap();
        fs::create_dir_all(&sub_dir).unwrap();
        fs::create_dir_all(&thumb_dir).unwrap();
        fs::write(clip_dir.join("C0001.MP4"), &mp4_bytes).unwrap();
        fs::write(clip_dir.join("C0001.XML"), b"<meta/>").unwrap();
        fs::write(sub_dir.join("C0001S03.MP4"), &mp4_bytes).unwrap();
        fs::write(thumb_dir.join("C0001T01.JPG"), &jpg_bytes).unwrap();

        let cancel = AtomicBool::new(false);
        let out = scan_media(base.to_str().unwrap(), &cancel, |_| {}).unwrap();
        // 40 JPG + 1 MP4 + 1 XML + 1 SUB/MP4 = 43 (notes.txt and THMBNL excluded)
        assert_eq!(out.files.len(), 43);
        assert!(out.files.iter().filter(|f| f.category == "photo").all(|f| {
            f.date_source == "exif"
                && f.captured_ms == expected_ms
                && f.model.as_deref() == Some("ILCE-7M4")
        }));
        let xml = out.files.iter().find(|f| f.name == "C0001.XML").unwrap();
        assert_eq!(xml.category, "sidecar");
        assert_eq!(xml.date_source, "related");
        assert_eq!(xml.captured_ms, unix_secs * 1000);
        let proxy = out.files.iter().find(|f| f.name == "C0001S03.MP4").unwrap();
        assert_eq!(proxy.category, "proxy");
        assert_eq!(proxy.date_source, "quicktime");

        // Verify deterministic sorting order.
        for w in out.files.windows(2) {
            assert!(
                (w[0].captured_ms, &w[0].relative) <= (w[1].captured_ms, &w[1].relative)
            );
        }

        // Verify cancellation aborts immediately.
        let cancelled = AtomicBool::new(true);
        let err = scan_media(base.to_str().unwrap(), &cancelled, |_| {}).err();
        assert_eq!(err.as_deref(), Some("任务已取消"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn handles_malformed_utf8_and_overflow_metadata_without_panic() {
        // Multi-byte UTF-8 string across byte index 19 must not panic.
        assert_eq!(parse_exif_datetime("2025年06月15日 14:30:45"), None);
        // Overflowing QuickTime version-1 mvhd timestamp must return None cleanly.
        let mut bad_mvhd = [0u8; 16];
        bad_mvhd[0] = 1;
        bad_mvhd[4..12].copy_from_slice(&i64::MAX.to_be_bytes());
        assert_eq!(parse_mvhd_creation_ms(&bad_mvhd, i64::MAX), None);
        // Out-of-bounds TIFF IFD0 offset must return (None, None).
        let bad_tiff = [b'I', b'I', 0x2A, 0x00, 0xFF, 0xFF, 0xFF, 0xFF];
        assert_eq!(parse_tiff_exif_slice(&bad_tiff), (None, None));
        // Non-Tokio thread calling tauri::async_runtime::spawn_blocking must succeed without panic.
        let val = std::thread::spawn(|| {
            tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(|| 42usize)).unwrap()
        })
        .join()
        .unwrap();
        assert_eq!(val, 42);
    }
}
