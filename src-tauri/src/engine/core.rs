use crate::engine::models::*;
use crate::engine::platform::{
    advise_uncached_read, disk_space, is_symlink_or_reparse, metadata_is_symlink_or_reparse,
    write_new_json, Directory, FileIdentity, StagedFile,
};
use chrono::{Local, NaiveDateTime, TimeZone};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Condvar, Mutex};
use std::time::{Instant, UNIX_EPOCH};
use uuid::Uuid;

const PHOTOS: &[&str] = &[
    "JPG", "JPEG", "PNG", "HEIC", "HEIF", "TIF", "TIFF", "ARW", "DNG", "CR2", "CR3", "CRW",
    "NEF", "RAF", "RW2", "ORF", "GPR", "SRF", "SR2", "INSP", "3FR", "FFF",
];
const VIDEOS: &[&str] = &["MP4", "MOV", "MTS", "M2TS", "MXF", "AVI", "INSV", "360", "CRM"];
const SIDECARS: &[&str] = &["XML", "SRT", "XMP"];
const MAX_SCAN_FILES: usize = 150_000;
const PHOTO_HEADER_READ_BYTES: usize = 32 * 1024;
const MOOV_INLINE_READ_BYTES: usize = 64 * 1024;

#[inline]
fn matches_any_ext(ext: &str, list: &[&str]) -> bool {
    list.iter().any(|candidate| ext.eq_ignore_ascii_case(candidate))
}

#[inline]
fn is_proxy_extension(ext: &str) -> bool {
    ext.eq_ignore_ascii_case("LRF") || ext.eq_ignore_ascii_case("LRV")
}

#[inline]
fn classify_file_name(name: &str, in_proxy_dir: bool) -> Option<&'static str> {
    let dot = name.rfind('.')?;
    let ext = &name[dot + 1..];
    if ext.is_empty() {
        return None;
    }
    if is_proxy_extension(ext) {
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
    if is_proxy_extension(ext) {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CameraBrand {
    Sony,
    Canon,
    Dji,
    GoPro,
    Insta360,
    Hasselblad,
}

impl CameraBrand {
    fn label(self) -> &'static str {
        match self {
            Self::Sony => "Sony",
            Self::Canon => "Canon",
            Self::Dji => "DJI",
            Self::GoPro => "GoPro",
            Self::Insta360 => "Insta360",
            Self::Hasselblad => "Hasselblad",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum DjiCameraKind {
    Aircraft,
    Pocket,
    Action,
}

impl DjiCameraKind {
    fn label(self) -> &'static str {
        match self {
            Self::Aircraft => "飞行器",
            Self::Pocket => "Pocket",
            Self::Action => "Action",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CameraModelInfo {
    brand: CameraBrand,
    dji_kind: Option<DjiCameraKind>,
    label: String,
}

fn has_fc_model_code(upper: &str) -> bool {
    upper
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|token| {
            let Some(rest) = token.strip_prefix("FC") else {
                return false;
            };
            (3..=5).contains(&rest.len())
                && rest.chars().all(|c| c.is_ascii_alphanumeric())
                && rest.chars().filter(|c| c.is_ascii_digit()).count() >= 3
        })
}

fn is_sony_model(upper: &str) -> bool {
    if upper.contains("SONY") {
        return true;
    }
    let token = upper
        .split(|c: char| c == '-' || c == ' ' || c == '_')
        .next()
        .unwrap_or("");
    matches!(
        token,
        "ILCE" | "ILCA" | "DSLR" | "NEX" | "SLT" | "ZV" | "DSC" | "FDR" | "HDR" | "HXR" | "PXW"
            | "PMW" | "FX" | "FS"
    ) || ["FX", "FS"].iter().any(|prefix| {
        upper.starts_with(prefix)
            && upper[prefix.len()..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
    })
}

fn infer_dji_kind(model: &str, upper: &str) -> Option<DjiCameraKind> {
    let lower = model.to_ascii_lowercase();
    if lower.contains("pocket") {
        return Some(DjiCameraKind::Pocket);
    }
    if lower.contains("action") {
        return Some(DjiCameraKind::Action);
    }
    if [
        "mavic", "phantom", "inspire", "matrice", "avata", "spark", "mini", "air ", "flip",
        "neo",
    ]
    .iter()
    .any(|keyword| lower.contains(keyword))
        || has_fc_model_code(upper)
        || is_dji_l_model(upper)
    {
        return Some(DjiCameraKind::Aircraft);
    }
    None
}

/// DJI OEM model codes embedded in Hasselblad-branded DNGs: `L<digits>D-<digits>C`
/// (e.g. `L1D-20c` for Mavic 2 Pro, `L2D-20c` for Mavic 3).
fn is_dji_l_model(upper: &str) -> bool {
    let Some(rest) = upper.strip_prefix('L') else {
        return false;
    };
    let Some((lens, sensor)) = rest.split_once('D') else {
        return false;
    };
    let Some(sensor) = sensor.strip_prefix('-') else {
        return false;
    };
    let Some(sensor) = sensor.strip_suffix('C') else {
        return false;
    };
    !lens.is_empty()
        && lens.bytes().all(|b| b.is_ascii_digit())
        && !sensor.is_empty()
        && sensor.bytes().all(|b| b.is_ascii_digit())
}

/// Returns the display label for a Hasselblad model, or `None` when the model is not
/// Hasselblad. The model is truncated at the first `/` (e.g. `CFV 100C/Electronic Shutter`
/// -> `CFV 100C`; `/Flash Sync` -> empty -> `None`).
fn hasselblad_model_label(model: &str) -> Option<String> {
    let truncated = model.split('/').next().unwrap_or("").trim();
    if truncated.is_empty() {
        return None;
    }
    let upper = truncated.to_ascii_uppercase();
    let is_hasselblad = upper.contains("HASSELBLAD")
        || ["X1D", "X2D", "907X", "CFV", "H3D", "H4D", "H5D", "H6D"]
            .iter()
            .any(|prefix| upper.starts_with(prefix));
    if !is_hasselblad {
        return None;
    }
    if upper.contains("HASSELBLAD") {
        Some(truncated.to_string())
    } else {
        Some(format!("Hasselblad {truncated}"))
    }
}

fn classify_camera_model(raw: &str) -> Option<CameraModelInfo> {
    let model = raw.trim();
    if model.is_empty() {
        return None;
    }
    let upper = model.to_ascii_uppercase();
    let brand = if upper.contains("GOPRO") || upper.starts_with("HERO") {
        CameraBrand::GoPro
    } else if upper.contains("INSTA360")
        || upper.starts_with("INSTA ")
        || upper.starts_with("ONE X")
        || upper.starts_with("ONE R")
        || upper.starts_with("GO 2")
        || upper.starts_with("GO 3")
        || upper == "X3"
        || upper == "X4"
        || upper.starts_with("ACE PRO")
    {
        CameraBrand::Insta360
    } else if upper.contains("CANON")
        || upper.starts_with("EOS")
        || upper.starts_with("POWERSHOT")
        || upper.starts_with("IXUS")
    {
        CameraBrand::Canon
    } else if is_sony_model(&upper) {
        CameraBrand::Sony
    } else if upper.contains("DJI")
        || upper.starts_with("OSMO")
        || upper.starts_with("MAVIC")
        || upper.starts_with("PHANTOM")
        || upper.starts_with("INSPIRE")
        || upper.starts_with("MATRICE")
        || upper.starts_with("AVATA")
        || upper.starts_with("SPARK")
        || upper.starts_with("MINI ")
        || upper.starts_with("AIR ")
        || has_fc_model_code(&upper)
        || is_dji_l_model(&upper)
    {
        CameraBrand::Dji
    } else {
        // Last resort, so existing brands keep priority; the label below rejects non-Hasselblad models.
        CameraBrand::Hasselblad
    };
    let dji_kind = if brand == CameraBrand::Dji {
        infer_dji_kind(model, &upper)
    } else {
        None
    };
    let label = match brand {
        CameraBrand::Sony => {
            if upper.contains("SONY") {
                model.to_string()
            } else {
                format!("Sony {model}")
            }
        }
        CameraBrand::Canon => {
            if upper.contains("CANON") {
                model.to_string()
            } else {
                format!("Canon {model}")
            }
        }
        CameraBrand::GoPro => {
            if upper.contains("GOPRO") {
                model.to_string()
            } else {
                format!("GoPro {model}")
            }
        }
        CameraBrand::Insta360 => {
            if upper.contains("INSTA360") {
                model.to_string()
            } else {
                format!("Insta360 {model}")
            }
        }
        CameraBrand::Dji => match dji_kind {
            Some(kind) => format!("DJI {}", kind.label()),
            None => "DJI".to_string(),
        },
        CameraBrand::Hasselblad => hasselblad_model_label(model)?,
    };
    Some(CameraModelInfo {
        brand,
        dji_kind,
        label,
    })
}

fn is_numbered_camera_segment(segment: &str, suffix: &str) -> bool {
    segment.len() > suffix.len()
        && segment.ends_with(suffix)
        && segment[..segment.len() - suffix.len()]
            .bytes()
            .all(|b| b.is_ascii_digit())
}

fn is_prefixed_digits(value: &str, prefix: &str) -> bool {
    value.len() >= prefix.len() + 4
        && value.starts_with(prefix)
        && value[prefix.len()..].bytes().all(|b| b.is_ascii_digit())
}

fn path_camera_brands(file: &MediaFile) -> Vec<CameraBrand> {
    let mut brands = Vec::new();
    let mut add = |brand: CameraBrand| {
        if !brands.contains(&brand) {
            brands.push(brand);
        }
    };
    let relative = if file.relative.trim().is_empty() {
        file.name.as_str()
    } else {
        file.relative.as_str()
    };
    let segments = relative_segments(relative);
    let name = if file.name.trim().is_empty() {
        segments.last().copied().unwrap_or("")
    } else {
        file.name.as_str()
    };
    let upper_name = name.to_ascii_uppercase();
    let (stem, ext) = upper_name
        .rsplit_once('.')
        .map(|(stem, ext)| (stem, ext))
        .unwrap_or((upper_name.as_str(), ""));
    match ext {
        "INSV" | "INSP" => add(CameraBrand::Insta360),
        "GPR" | "360" => add(CameraBrand::GoPro),
        "CR2" | "CR3" | "CRW" | "CRM" => add(CameraBrand::Canon),
        "ARW" | "SR2" | "SRF" => add(CameraBrand::Sony),
        // Hasselblad 3FR/FFF files carry no camera-brand hints in path or name;
        // skip the heuristics so directory/name prefixes (e.g. 100MSDCF, DSC)
        // cannot contradict the extension.
        "3FR" | "FFF" => return vec![CameraBrand::Hasselblad],
        _ => {}
    }
    if let Some(dirs) = segments.get(..segments.len().saturating_sub(1)) {
        for dir in dirs {
            let upper = dir.to_ascii_uppercase();
            if upper == "GOPRO" || is_numbered_camera_segment(&upper, "GOPRO") {
                add(CameraBrand::GoPro);
            }
            if upper == "CANON" || is_numbered_camera_segment(&upper, "CANON") {
                add(CameraBrand::Canon);
            }
            if upper == "MSDCF" || is_numbered_camera_segment(&upper, "MSDCF") {
                add(CameraBrand::Sony);
            }
            if upper == "PANORAMA" || upper == "HYPERLAPSE" {
                add(CameraBrand::Dji);
            }
            if upper == "DJI"
                || upper.starts_with("DJI_")
                || is_numbered_camera_segment(&upper, "DJI")
            {
                add(CameraBrand::Dji);
            }
            if upper == "INSTA360"
                || upper.starts_with("INSTA_")
                || is_numbered_camera_segment(&upper, "INSTA")
            {
                add(CameraBrand::Insta360);
            }
        }
    }
    if stem.starts_with("DJI_") {
        add(CameraBrand::Dji);
    }
    if ["GOPR", "GX", "GH", "GP", "GS", "GL"]
        .iter()
        .any(|prefix| is_prefixed_digits(stem, prefix))
    {
        add(CameraBrand::GoPro);
    }
    if stem.starts_with("DSC") && stem.as_bytes().get(3).is_some_and(|b| b.is_ascii_digit()) {
        add(CameraBrand::Sony);
    }
    brands
}

pub(super) fn detected_camera(files: &[MediaFile]) -> Option<String> {
    let mut models: Vec<CameraModelInfo> = Vec::new();
    let mut unknown_models = 0usize;
    let mut path_brands: BTreeSet<CameraBrand> = BTreeSet::new();
    for file in files {
        if let Some(raw) = file
            .model
            .as_deref()
            .map(str::trim)
            .filter(|model| !model.is_empty())
        {
            match classify_camera_model(raw) {
                Some(info) => models.push(info),
                None => unknown_models += 1,
            }
        }
        for brand in path_camera_brands(file) {
            path_brands.insert(brand);
        }
    }
    if unknown_models > 0 {
        return None;
    }
    if !models.is_empty() {
        let model_brands: BTreeSet<CameraBrand> = models.iter().map(|info| info.brand).collect();
        if model_brands.len() != 1 {
            return None;
        }
        let brand = *model_brands.iter().next().unwrap();
        if !path_brands.is_empty() && (path_brands.len() != 1 || !path_brands.contains(&brand)) {
            return None;
        }
        let mut unique_models: BTreeSet<String> = BTreeSet::new();
        for info in &models {
            let kind_key = info
                .dji_kind
                .map(|kind| format!("{kind:?}"))
                .unwrap_or_default();
            unique_models.insert(format!(
                "{kind_key}|{}",
                info.label.to_ascii_lowercase()
            ));
        }
        if unique_models.len() == 1 {
            return models.first().map(|info| info.label.clone());
        }
        if brand == CameraBrand::Dji {
            let kinds: BTreeSet<Option<DjiCameraKind>> =
                models.iter().map(|info| info.dji_kind).collect();
            if kinds.len() == 1 {
                if let Some(Some(kind)) = kinds.into_iter().next() {
                    return Some(format!("DJI {}", kind.label()));
                }
            }
        }
        return Some(brand.label().to_string());
    }
    if path_brands.len() == 1 {
        return path_brands
            .into_iter()
            .next()
            .map(|brand| brand.label().to_string());
    }
    None
}

/// Matches thumbnail directories case-insensitively across both `/` and `\`.
pub fn is_ignored_thumbnail_dir(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    let mut state: u8 = 0;
    for seg in raw.split(|c| c == '/' || c == '\\') {
        if seg.is_empty() {
            continue;
        }
        if matches!(
            seg.to_ascii_uppercase().as_str(),
            "THMBNL" | "THMB" | "THUMB" | "THUMBS" | "THUMBNAIL" | "THUMBNAILS"
        ) {
            return true;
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
        .take(110)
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
        .or_else(|_| NaiveDateTime::parse_from_str(slice, "%Y-%m-%dT%H:%M:%S"))
        .ok()
        .and_then(|ndt| Local.from_local_datetime(&ndt).earliest())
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

/// Low-I/O TIFF / RAW (ARW, DNG, CR2, NEF, RW2, ORF, TIF, 3FR, FFF) parser.
/// Uses the already-buffered 32 KB header when possible and seeks directly to distant IFDs
/// instead of reading 2 MB+ of image data per file.
fn parse_tiff_exif_file(file: &mut File, prefix: &[u8]) -> (Option<i64>, Option<String>) {
    let Some(le) = is_tiff_header(prefix) else {
        return (None, None);
    };
    let Some(ifd0_offset) = read_u32_endian(prefix, 4, le).map(|v| v as u64) else {
        return (None, None);
    };

    let read_ifd_entries = |file: &mut File, ifd_offset: u64, out: &mut [u8]| -> Option<usize> {
        let mut count_bytes = [0u8; 2];
        if !read_range_from_prefix_or_file(file, prefix, ifd_offset, &mut count_bytes) {
            return None;
        }
        let count = read_u16_endian(&count_bytes, 0, le)? as usize;
        let entries = count.min(256);
        let byte_len = entries * 12;
        let entries_start = ifd_offset.checked_add(2)?;
        if !read_range_from_prefix_or_file(file, prefix, entries_start, &mut out[..byte_len]) {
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

    let mut ifd_buf = [0; 256 * 12];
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

    // 2. TIFF / TIFF-based RAW (ARW, DNG, CR2, NEF, RW2, ORF, TIF, 3FR, FFF): direct IFD seek.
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
        if (315_532_800_000..max_ms).contains(&ms) {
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
        || ext.eq_ignore_ascii_case("lrv")
        || ext.eq_ignore_ascii_case("insv")
        || ext.eq_ignore_ascii_case("insp")
        || ext.eq_ignore_ascii_case("360")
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
    tx: &mpsc::SyncSender<TransferActivity>,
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
        let Some(name) = name_os.to_str() else {
            warnings.push(format!("已跳过无法用 UTF-8 表示的路径：{}", item.path().display()));
            continue;
        };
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
                rel: join_relative(&task.rel, name),
                in_proxy_dir: next_proxy,
            });
            continue;
        }

        if !is_file {
            continue;
        }

        let Some(category) = classify_file_name(name, task.in_proxy_dir) else {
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

        let relative = join_relative(&task.rel, name);
        if let Ok(mut guard) = last_emit.try_lock() {
            if count == 1 || guard.elapsed().as_millis() >= 100 {
                let count = discovered_count.load(Ordering::Relaxed);
                *guard = Instant::now();
                let _ = tx.try_send(TransferActivity {
                    kind: "scan".into(), label: "正在扫描素材".into(),
                    current: strip_verbatim(&path), count, ..Default::default()
                });
            }
        }

        found.push(DiscoveredFile {
            path,
            relative,
            name: name.to_owned(),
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
    if root_path.to_str().is_none() {
        return Err("来源目录路径无法用 UTF-8 表示".into());
    }
    let root_str = strip_verbatim(&root_path);
    let root_clean = PathBuf::from(&root_str);

    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let discovered_count = AtomicUsize::new(0);
    let limit_exceeded = AtomicBool::new(false);
    let mut last_emit = Mutex::new(Instant::now());

    let queue_state = (Mutex::new((VecDeque::from([DirTask {
        dir: root_clean,
        rel: String::new(),
        in_proxy_dir: false,
    }]), 0usize)), Condvar::new());
    let discovered = Mutex::new(Vec::new());
    let warnings = Mutex::new(Vec::new());
    let first_error = Mutex::new(None);
    let (tx, rx) = mpsc::sync_channel::<TransferActivity>(4);
    std::thread::scope(|scope| {
        for _ in 0..cores.clamp(1, 4) {
            let tx = tx.clone();
            let queue_state = &queue_state;
            let discovered_count = &discovered_count;
            let limit_exceeded = &limit_exceeded;
            let last_emit = &last_emit;
            let discovered = &discovered;
            let warnings = &warnings;
            let first_error = &first_error;
            scope.spawn(move || {
                let mut files = Vec::new();
                let mut issues = Vec::new();
                let mut subdirs = Vec::new();
                let (queue, ready) = queue_state;
                loop {
                    let task = {
                        let mut state = queue.lock().unwrap();
                        while state.0.is_empty() && state.1 != 0 && !cancel.load(Ordering::Relaxed)
                            && !limit_exceeded.load(Ordering::Relaxed) {
                            state = ready.wait(state).unwrap();
                        }
                        if cancel.load(Ordering::Relaxed) || limit_exceeded.load(Ordering::Relaxed) {
                            break;
                        }
                        let Some(task) = state.0.pop_front() else { break; };
                        state.1 += 1;
                        task
                    };
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        scan_directory_entries(&task, task.rel.is_empty(), cancel, limit_exceeded,
                            discovered_count, &mut subdirs, &mut files, &mut issues, last_emit, &tx)
                    }));
                    {
                        let mut state = queue.lock().unwrap();
                        state.1 -= 1;
                        if matches!(result, Ok(Ok(()))) {
                            state.0.extend(subdirs.drain(..));
                        } else {
                            state.0.clear();
                        }
                        ready.notify_all();
                    }
                    if let Err(error) = result.unwrap_or_else(|panic| std::panic::resume_unwind(panic)) {
                        first_error.lock().unwrap().get_or_insert(error);
                        break;
                    }
                }
                discovered.lock().unwrap().append(&mut files);
                warnings.lock().unwrap().append(&mut issues);
            });
        }
        drop(tx);
        while let Ok(activity) = rx.recv() {
            on_activity(activity);
        }
    });
    if let Some(error) = first_error.into_inner().unwrap() {
        return Err(error);
    }
    let discovered = discovered.into_inner().unwrap();
    let warnings = warnings.into_inner().unwrap();
    if cancel.load(Ordering::Relaxed) {
        return Err("任务已取消".into());
    }
    if limit_exceeded.load(Ordering::Relaxed) || discovered.len() > MAX_SCAN_FILES {
        return Err("单次最多扫描 150,000 个素材，请缩小来源目录".into());
    }

    // Phase 2: Parallel metadata extraction (EXIF / QuickTime / SHA-256 ID) with reused buffers.
    let total = discovered.len();
    let max_qt_ms = Local::now().timestamp_millis() + 366 * 86_400_000;
    let mut files;
    if total <= 16 || cores == 1 {
        files = Vec::with_capacity(total);
        let mut io_buf = Vec::with_capacity(PHOTO_HEADER_READ_BYTES);
        let mut date_cache = DateFormatCache::new();
        for entry in discovered {
            if cancel.load(Ordering::Relaxed) {
                return Err("任务已取消".into());
            }
            let file = build_media_file(entry, max_qt_ms, &mut io_buf, &mut date_cache);
            let done = files.len() + 1;
            if done == total || last_emit.get_mut().unwrap().elapsed().as_millis() >= 100 {
                *last_emit.get_mut().unwrap() = Instant::now();
                on_activity(scan_progress(&file, done, total));
            }
            files.push(file);
        }
    } else {
        let meta_workers = cores.clamp(2, 8).min((total + 15) / 16).max(1);
        let queue = Mutex::new(discovered);
        let processed = AtomicUsize::new(0);
        let collected = Mutex::new(Vec::<MediaFile>::with_capacity(total));
        let (tx, rx) = mpsc::sync_channel::<TransferActivity>(16);

        std::thread::scope(|s| {
            for _ in 0..meta_workers {
                let tx_clone = tx.clone();
                let queue_ref = &queue;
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
                        let chunk = {
                            let mut queue = queue_ref.lock().unwrap();
                            let start = queue.len().saturating_sub(CHUNK);
                            queue.split_off(start)
                        };
                        if chunk.is_empty() {
                            break;
                        }
                        for entry in chunk {
                            if cancel.load(Ordering::Relaxed) {
                                break;
                            }
                            let file = build_media_file(entry, max_qt_ms, &mut io_buf, &mut date_cache);
                            done_ref.fetch_add(1, Ordering::Relaxed);
                            if let Ok(mut last) = emit_ref.try_lock() {
                                if last.elapsed().as_millis() >= 100 {
                                    let done = done_ref.load(Ordering::Relaxed);
                                    *last = Instant::now();
                                    let _ = tx_clone.try_send(scan_progress(&file, done, total));
                                }
                            }
                            local_out.push(file);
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
        if let Some(file) = files.last() {
            on_activity(scan_progress(file, total, total));
        }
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

fn scan_progress(file: &MediaFile, done: usize, total: usize) -> TransferActivity {
    TransferActivity {
        kind: "scan".into(), label: "正在扫描素材".into(), current: file.source.clone(),
        index: done, count: total, progress: ratio(done as u64, total as u64), ..Default::default()
    }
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

#[derive(Clone, Copy)]
enum FilenameToken<'a> {
    Text(&'a str),
    Date,
    Time,
    Model,
    Device,
    Original,
}

fn filename_tokens(template: &str) -> Result<Vec<FilenameToken<'_>>, String> {
    let mut rest = template.trim();
    let mut tokens = Vec::new();
    let invalid = || "文件名模板仅支持 {date}、{time}、{model}、{device}、{original}".to_owned();
    while !rest.is_empty() {
        let literal_end = rest.find(['{', '}']).unwrap_or(rest.len());
        let (literal, suffix) = rest.split_at(literal_end);
        if !literal.is_empty() {
            tokens.push(FilenameToken::Text(literal));
        }
        if suffix.is_empty() {
            break;
        }
        let after_open = suffix.strip_prefix('{').ok_or_else(invalid)?;
        let (field, remaining) = after_open.split_once('}').ok_or_else(invalid)?;
        tokens.push(match field {
            "date" => FilenameToken::Date,
            "time" => FilenameToken::Time,
            "model" => FilenameToken::Model,
            "device" => FilenameToken::Device,
            "original" => FilenameToken::Original,
            _ => return Err(invalid()),
        });
        rest = remaining;
    }
    Ok(tokens)
}

fn relative_segments(relative: &str) -> Vec<&str> {
    relative
        .split(|c| c == '/' || c == '\\')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect()
}

fn is_dji_sequence_relative(relative: &str) -> bool {
    let segments = relative_segments(relative);
    if segments.len() < 2 {
        return false;
    }
    segments[..segments.len() - 1].iter().any(|segment| {
        segment.eq_ignore_ascii_case("PANORAMA") || segment.eq_ignore_ascii_case("HYPERLAPSE")
    })
}

fn output_relative(
    file: &MediaFile,
    settings: &AppSettings,
    tokens: &[FilenameToken<'_>],
    safe_project: &str,
    safe_device: &str,
    has_format_layer: bool,
) -> PathBuf {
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

    let mut raw_name = String::new();
    if tokens.is_empty() {
        raw_name = original;
    } else {
        for token in tokens {
            match token {
                FilenameToken::Text(text) => raw_name.push_str(text),
                FilenameToken::Date => raw_name.push_str(&file.date),
                FilenameToken::Time => raw_name.push_str(&format_time_hms(file.captured_ms)),
                FilenameToken::Model => raw_name.push_str(file.model.as_deref().unwrap_or(&settings.device)),
                FilenameToken::Device => raw_name.push_str(&settings.device),
                FilenameToken::Original => raw_name.push_str(&original),
            }
        }
    }
    let filename = format!("{}{}", safe_segment(&raw_name), extension);

    if rules.preserve_sequences && is_dji_sequence_relative(&file.relative) {
        let segments = relative_segments(&file.relative);
        let mut out = PathBuf::new();
        out.push(safe_project);
        out.push(safe_device);
        for segment in &segments[..segments.len().saturating_sub(1)] {
            out.push(safe_segment(segment));
        }
        out.push(safe_segment(&file.name));
        return out;
    }

    if rules.mode != "original" && rules.flatten_proxies && file.category == "proxy" {
        let mut out = PathBuf::new();
        out.push(safe_project);
        out.push(safe_device);
        out.push("PROXY");
        out.push(&filename);
        return out;
    }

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
        return out;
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
    out
}

const EXAMPLE_DATE: &str = "2025-03-15";
const EXAMPLE_CAPTURED_MS: i64 = 1_742_034_600_000;

pub fn archive_examples(mut settings: AppSettings) -> Result<Vec<String>, String> {
    let tokens = filename_tokens(&settings.rules.filename)?;
    if settings.project.trim().is_empty() {
        settings.project = "示例项目".into();
    }
    if settings.device.trim().is_empty() {
        settings.device = "示例相机".into();
    }
    let safe_project = safe_segment(&settings.project);
    let safe_device = safe_segment(&settings.device);
    let has_format_layer = settings.rules.layers.iter().any(|layer| layer == "format");
    let files: Vec<MediaFile> = [
        ("example-arw", "DCIM/100MSDCF/DSC00001.ARW", "DSC00001.ARW", "exif", "photo"),
        ("example-mp4", "PRIVATE/M4ROOT/CLIP/C0001.MP4", "C0001.MP4", "quicktime", "video"),
        ("example-xml", "PRIVATE/M4ROOT/CLIP/C0001.XML", "C0001.XML", "quicktime", "sidecar"),
    ]
    .into_iter()
    .map(|(id, relative, name, date_source, category)| MediaFile {
        id: id.into(),
        source: relative.into(),
        relative: relative.into(),
        name: name.into(),
        size: 0,
        captured_ms: EXAMPLE_CAPTURED_MS,
        date: EXAMPLE_DATE.into(),
        date_source: date_source.into(),
        date_label: "示例拍摄时间".into(),
        category: category.into(),
        model: None,
    })
    .collect();
    Ok(files
        .iter()
        .map(|file| output_relative(file, &settings, &tokens, &safe_project, &safe_device, has_format_layer)
            .to_string_lossy()
            .into_owned())
        .collect())
}

pub fn destination_space(path: &str) -> Result<DestinationSpace, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("请选择目标素材库".into());
    }
    let path = Path::new(trimmed);
    if !path.is_absolute() {
        return Err("请选择绝对路径作为目标素材库".into());
    }
    validate_windows_probe_path(path)?;
    let existing = probe_existing_dir(path)?;
    Ok(DestinationSpace {
        free_bytes: disk_space(&existing).map(|space| space.0),
    })
}

fn probe_existing_dir(target: &Path) -> Result<PathBuf, String> {
    let mut cur = target.to_path_buf();
    loop {
        match cur.try_exists() {
            Ok(true) => break,
            Ok(false) => match cur.parent() {
                Some(parent) if parent != cur => cur = parent.to_path_buf(),
                _ => return Err(format!("找不到目标磁盘或网络共享：{}", target.display())),
            },
            Err(error) => return Err(format!("无法访问目标路径：{}（{error}）", cur.display())),
        }
    }
    let metadata = fs::metadata(&cur)
        .map_err(|error| format!("无法访问目标路径：{}（{error}）", cur.display()))?;
    if !metadata.is_dir() {
        return Err(format!("目标路径的已有部分不是文件夹：{}", cur.display()));
    }
    Ok(cur)
}

#[cfg(windows)]
fn validate_windows_probe_path(path: &Path) -> Result<(), String> {
    for component in path.components() {
        let Component::Normal(segment) = component else { continue; };
        let raw = segment.to_string_lossy();
        let invalid_char = raw.chars().any(|c| {
            matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') || (c as u32) < 0x20
        });
        let invalid_edge = raw.ends_with('.') || raw.ends_with(' ');
        if invalid_char || invalid_edge || is_reserved_windows_name(&raw) {
            return Err(format!("目标路径包含无效的文件夹名称：{}", path.display()));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn validate_windows_probe_path(_path: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
fn is_reserved_windows_name(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or(segment).trim_end_matches(' ');
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && matches!(upper.as_bytes()[3], b'1'..=b'9'))
}

pub(super) fn nearest_existing_dir(target: &Path) -> Result<PathBuf, String> {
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
    #[cfg(any(windows, target_os = "macos"))]
    {
        PathBuf::from(strip_verbatim(path).to_lowercase())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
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

#[cfg(test)]
fn build_plan(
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
        return Err("请填写项目名称和相机名称".into());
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
    let tokens = filename_tokens(&settings.rules.filename)?;

    let mut entries = Vec::with_capacity(files.len());
    let mut warnings = Vec::new();
    let mut seen: HashSet<String> = HashSet::with_capacity(files.len());
    let mut total_bytes: u64 = 0;

    if safe_project != settings.project.trim() || safe_device != settings.device.trim() {
        warnings.push("项目名或相机名中的无效路径字符已替换为下划线".into());
    }

    for file in files {
        let rel = output_relative(file, settings, &tokens, &safe_project, &safe_device, has_format_layer);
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

const IMPORT_BUFFER_BYTES: usize = 2 * 1024 * 1024;
const FLUSH_BATCH_BYTES: u64 = 64 * 1024 * 1024;
const COMPARE_EDGE_BYTES: usize = 64 * 1024;

fn read_retry(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    loop {
        match file.read(buf) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => return result,
        }
    }
}

fn check_cancel(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "任务已取消"));
    }
    Ok(())
}

fn is_storage_full(error: &io::Error) -> bool {
    if error.kind() == io::ErrorKind::StorageFull {
        return true;
    }
    #[cfg(windows)]
    { error.raw_os_error() == Some(112) }
    #[cfg(unix)]
    { error.raw_os_error() == Some(libc::ENOSPC) }
}

fn regular_file(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !metadata_is_symlink_or_reparse(&meta) => Ok(Some(meta)),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn duplicate_hash(
    source: &mut File,
    size: u64,
    root_path: &Path,
    parent: &Path,
    directory: &Directory,
    name: &std::ffi::OsStr,
    cancel: &AtomicBool,
    buffer: &mut [u8],
    mut progress: impl FnMut(u64),
) -> io::Result<Option<String>> {
    if directory.regular_size(name)? != Some(size) {
        return Ok(None);
    }
    let dir_identity = directory.identity()?;
    let mut target = match directory.read_regular(name) {
        Ok(file) => file,
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::InvalidData) => return Ok(None),
        #[cfg(unix)]
        Err(error) if error.raw_os_error() == Some(libc::ELOOP) => return Ok(None),
        Err(error) => return Err(error),
    };
    let target_identity = FileIdentity::read(&target)?;
    if target.metadata()?.len() != size || source.metadata()?.len() != size {
        return Ok(None);
    }
    let edge = size.min(COMPARE_EDGE_BYTES as u64) as usize;
    let tail = (size - edge as u64).min(COMPARE_EDGE_BYTES as u64) as usize;
    let (tail_buf, shared) = buffer.split_at_mut(tail);
    let (left, right) = shared.split_at_mut(shared.len() / 2);
    source.rewind()?;
    source.read_exact(&mut left[..edge])?;
    target.read_exact(&mut right[..edge])?;
    if left[..edge] != right[..edge] {
        return Ok(None);
    }
    let mut sha = Sha256::new();
    sha.update(&left[..edge]);
    let stop = size - tail as u64;
    if tail > 0 {
        source.seek(SeekFrom::Start(stop))?;
        target.seek(SeekFrom::Start(stop))?;
        source.read_exact(tail_buf)?;
        target.read_exact(&mut right[..tail])?;
        if tail_buf != &right[..tail] {
            return Ok(None);
        }
    }
    let mut done = edge as u64;
    if done < stop {
        source.seek(SeekFrom::Start(done))?;
        target.seek(SeekFrom::Start(done))?;
    }
    while done < stop {
        check_cancel(cancel)?;
        let n = (stop - done).min(left.len() as u64) as usize;
        source.read_exact(&mut left[..n])?;
        target.read_exact(&mut right[..n])?;
        if left[..n] != right[..n] {
            return Ok(None);
        }
        sha.update(&left[..n]);
        done += n as u64;
        progress(done);
    }
    sha.update(tail_buf);
    let hash = hex::encode(sha.finalize());
    progress(size);
    check_cancel(cancel)?;
    if source.metadata()?.len() != size || target.metadata()?.len() != size {
        return Ok(None);
    }
    let reopened_dir = Directory::open(root_path, false)
        .and_then(|dir| std::sync::Arc::new(dir).descend_existing(parent));
    let reopened_dir = match reopened_dir {
        Ok(dir) if dir.identity().is_ok_and(|identity| identity == dir_identity) => dir,
        _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, "目标目录在查重期间发生变化")),
    };
    let reopened = match reopened_dir.read_regular(name) {
        Ok(file) => file,
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::InvalidData) => return Ok(None),
        #[cfg(unix)]
        Err(error) if error.raw_os_error() == Some(libc::ELOOP) => return Ok(None),
        Err(error) => return Err(error),
    };
    if FileIdentity::read(&reopened)? != target_identity || reopened.metadata()?.len() != size {
        return Ok(None);
    }
    Ok(Some(hash))
}

type SuffixIndex = HashMap<String, BTreeSet<(usize, PathBuf)>>;

fn filename_key(name: &str) -> String {
    if cfg!(any(windows, target_os = "macos")) { name.to_lowercase() } else { name.to_owned() }
}

fn index_existing_suffixes(directory: &Directory, cancel: &AtomicBool) -> io::Result<SuffixIndex> {
    let mut index = SuffixIndex::new();
    directory.for_each_name(|name| {
        check_cancel(cancel)?;
        let path = Path::new(name);
        let Some((stem, suffix)) = path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.rsplit_once('_')) else { return Ok(()); };
        if suffix.is_empty() || suffix.starts_with('0') || !suffix.bytes().all(|byte| byte.is_ascii_digit()) {
            return Ok(());
        }
        let Ok(number) = suffix.parse::<usize>() else { return Ok(()); };
        if number < 2 { return Ok(()); }
        let mut base = stem.to_owned();
        if let Some(ext) = path.extension().and_then(|ext| ext.to_str()) {
            base.push('.');
            base.push_str(ext);
        }
        index.entry(filename_key(&base)).or_default().insert((number, path.to_path_buf()));
        Ok(())
    })?;
    check_cancel(cancel)?;
    Ok(index)
}

struct PendingCopy {
    staged: StagedFile,
    index: usize,
    size: u64,
    hash: Sha256,
}

struct ImportProgress<F> {
    send: F,
    last_emit: Option<Instant>,
    started: Instant,
    done: u64,
    total: u64,
    count: usize,
}

impl<F: FnMut(TransferActivity)> ImportProgress<F> {
    fn emit(&mut self, label: &str, entry: Option<&PlanEntry>, index: usize, file_bytes: u64,
        file_total: u64, done: u64, message: Option<String>, force: bool) {
        if !force && self.last_emit.is_some_and(|last| last.elapsed().as_millis() < 100) {
            return;
        }
        self.last_emit = Some(Instant::now());
        self.done = self.done.max(done);
        (self.send)(TransferActivity {
            kind: "import".into(), operation_id: 0, label: label.into(),
            current: entry.map(|e| e.relative.clone()).unwrap_or_default(), index,
            count: self.count, file_bytes, file_total, done_bytes: self.done,
            total_bytes: self.total, speed: speed_bps(self.done, self.started),
            progress: ratio(self.done, self.total), message,
        });
    }
}

fn stage_copy(
    mut reader: File, size: u64, directory: std::sync::Arc<Directory>, index: usize, cancel: &AtomicBool,
    buffer: &mut [u8], mut progress: impl FnMut(u64),
) -> io::Result<PendingCopy> {
    let mut staged = StagedFile::create(directory)?;
    let writer = staged.file_mut();
    let mut hash = Sha256::new();
    let mut file_done = 0u64;
    loop {
        check_cancel(cancel)?;
        let n = read_retry(&mut reader, buffer)?;
        if n == 0 { break; }
        file_done += n as u64;
        if file_done > size {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "源文件在复制期间发生变化"));
        }
        writer.write_all(&buffer[..n])?;
        hash.update(&buffer[..n]);
        progress(file_done);
    }
    let current = reader.metadata()?;
    if file_done != size || current.len() != file_done {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "源文件在复制期间发生变化"));
    }
    if let Ok(modified) = current.modified() {
        writer.set_modified(modified)?;
    }
    Ok(PendingCopy { staged, index, size, hash })
}

fn verify_and_publish(
    pending: PendingCopy, entry: &PlanEntry, reserved: &HashSet<PathBuf>, cancel: &AtomicBool,
    buffer: &mut [u8], mut progress: impl FnMut(u64),
) -> io::Result<(PathBuf, String)> {
    let PendingCopy { mut staged, hash, size, .. } = pending;
    check_cancel(cancel)?;
    let writer = staged.file_mut();
    writer.sync_data()?;
    advise_uncached_read(writer);
    writer.rewind()?;
    let mut actual = Sha256::new();
    let mut bytes = 0;
    loop {
        check_cancel(cancel)?;
        let n = read_retry(writer, buffer)?;
        if n == 0 { break; }
        actual.update(&buffer[..n]);
        bytes += n as u64;
        progress(bytes);
    }
    let actual = actual.finalize();
    if bytes != size || actual != hash.finalize() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "SHA-256 校验不一致，已清理暂存文件"));
    }
    let preferred = Path::new(&entry.destination);
    let parent = preferred.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut candidates = std::iter::once(preferred.to_path_buf()).chain(
        (2..).map(|suffix| suffixed_path(preferred, suffix))
            .filter(|candidate| !reserved.contains(&comparison_path(candidate))),
    );
    loop {
        check_cancel(cancel)?;
        let target = candidates.next().expect("suffix range is unbounded");
        let name = target.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        match staged.publish(parent, name) {
            Ok(()) => return Ok((target, hex::encode(actual))),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
}

pub fn execute_import<F>(
    plan: &ArchivePlan,
    manifests_dir: &Path,
    cancel: &AtomicBool,
    on_activity: F,
) -> (ImportReport, io::Result<()>)
where
    F: FnMut(TransferActivity),
{
    let started = Local::now();
    let report_id = Uuid::new_v4().simple().to_string();
    let mut progress = ImportProgress {
        send: on_activity, last_emit: None, started: Instant::now(), done: 0,
        total: plan.total_bytes, count: plan.entries.len(),
    };
    let mut buffer = vec![0; IMPORT_BUFFER_BYTES];
    let mut results: Vec<_> = plan.entries.iter().map(|entry| ReportEntry {
        source: entry.source.clone(), destination: entry.destination.clone(), size: entry.size,
        status: String::new(), sha256: String::new(), error: String::new(),
    }).collect();
    let reserved: HashSet<_> = plan.entries.iter().map(|entry| comparison_path(Path::new(&entry.destination))).collect();
    let root_path = Path::new(&plan.root);
    let mut root = None;
    let mut directories = HashMap::<&Path, SuffixIndex>::new();
    let mut pending = Vec::<PendingCopy>::new();
    let mut pending_bytes = 0;
    let mut done = 0u64;
    let mut full = false;
    progress.emit("正在准备导入", None, 0, 0, 0, 0, None, true);
    for (index, entry) in plan.entries.iter().enumerate() {
        if full || cancel.load(Ordering::Relaxed) {
            break;
        }
        if entry.size >= FLUSH_BATCH_BYTES && !pending.is_empty() {
            full = finish_copies(&mut pending, plan, &mut results, &reserved, cancel, &mut buffer, &mut progress, &mut done);
            pending_bytes = 0;
            if full || cancel.load(Ordering::Relaxed) {
                break;
            }
        }
        let target = Path::new(&entry.destination);
        let operation = (|| {
            let name = target.file_name().ok_or(io::ErrorKind::InvalidInput)?;
            let parent = target.parent().and_then(|parent| parent.strip_prefix(root_path).ok())
                .filter(|path| path.components().all(|part| matches!(part, std::path::Component::Normal(_))))
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "归档路径超出目标目录"))?;
            let source = Path::new(&entry.source);
            if regular_file(source)?.is_none() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "源文件不是普通文件或已不存在"));
            }
            let mut source = File::open(source)?;
            let size = source.metadata()?.len();
            if root.is_none() {
                root = Some(std::sync::Arc::new(Directory::open(root_path, true)?));
            }
            let directory = root.as_ref().unwrap().descend(parent)?;
            let index_of_suffixes = match directories.entry(parent) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => entry.insert(index_existing_suffixes(&directory, cancel)?),
            };
            let base = filename_key(name.to_str().unwrap_or_default());
            let variants = index_of_suffixes.get(&base).into_iter().flatten().map(|(_, path)| path.as_os_str());
            for (candidate_index, candidate) in std::iter::once(name).chain(variants).enumerate() {
                check_cancel(cancel)?;
                let matched = match duplicate_hash(&mut source, size, root_path, parent, &directory, candidate, cancel, &mut buffer, |bytes| {
                    progress.emit("正在校验重复文件", Some(entry), index + 1, bytes, size, done + pending_bytes + bytes, None, false);
                }) {
                    Ok(matched) => matched,
                    Err(error) if candidate_index > 0
                        && !cancel.load(Ordering::Relaxed)
                        && error.kind() != io::ErrorKind::Interrupted
                        && error.kind() != io::ErrorKind::InvalidInput => None,
                    Err(error) => return Err(error),
                };
                if let Some(hash) = matched {
                    done = done.saturating_add(size);
                    let result = &mut results[index];
                    result.destination = strip_verbatim(&root_path.join(parent).join(candidate));
                    result.status = "skipped".into();
                    result.sha256 = hash;
                    result.size = size;
                    if progress.last_emit.is_some_and(|last| last.elapsed().as_millis() >= 100) {
                        progress.emit("一致，已跳过", Some(entry), index + 1, size, size, done + pending_bytes,
                            Some(format!("一致，已跳过：{}", entry.relative)), false);
                    }
                    return Ok(());
                }
            }
            source.rewind()?;
            let copy = stage_copy(source, size, directory, index, cancel, &mut buffer, |bytes| {
                progress.emit("正在复制素材", Some(entry), index + 1, bytes, size, done + pending_bytes + bytes, None, false);
            })?;
            pending_bytes = pending_bytes.saturating_add(copy.size);
            pending.push(copy);
            Ok::<(), io::Error>(())
        })();
        if let Err(error) = operation {
            full = is_storage_full(&error);
            mark_failure(&mut results[index], cancel, error.to_string());
        }
        if !full && (pending_bytes >= FLUSH_BATCH_BYTES || pending.len() >= 64) {
            full = finish_copies(&mut pending, plan, &mut results, &reserved, cancel, &mut buffer, &mut progress, &mut done);
            pending_bytes = 0;
        }
    }
    if !full && !cancel.load(Ordering::Relaxed) {
        full = finish_copies(&mut pending, plan, &mut results, &reserved, cancel, &mut buffer, &mut progress, &mut done);
    }
    drop(pending);
    for result in results.iter_mut().filter(|result| result.status.is_empty()) {
        let reason = if full { "目标磁盘空间不足，已停止后续复制" } else { "任务已取消" };
        mark_failure(result, cancel, reason.into());
    }
    let status = if results.iter().any(|r| r.status == "cancelled") {
        "cancelled"
    } else if results.iter().any(|r| r.status == "failed") {
        "partial"
    } else {
        "completed"
    };
    let manifest_path = manifests_dir.join(format!("{report_id}.json"));
    let report = ImportReport {
        id: report_id, status: status.into(), started: started.to_rfc3339(),
        finished: Local::now().to_rfc3339(), root: plan.root.clone(), engine: "dart".into(),
        manifest_path: manifest_path.to_string_lossy().into_owned(), entries: results,
    };
    let manifest_result = write_new_json(manifests_dir, manifest_path.file_name().unwrap(), &report);
    let label = match status {
        "completed" if manifest_result.is_err() => "文件校验完成，导入清单保存失败",
        "completed" => "导入校验完成",
        "cancelled" => "导入已取消",
        _ => "导入结束，部分文件失败",
    };
    if status == "completed" {
        progress.total = done;
    }
    progress.emit(label, None, plan.entries.len(), 0, 0, done, Some(label.into()), true);
    (report, manifest_result)
}

fn mark_failure(result: &mut ReportEntry, cancel: &AtomicBool, reason: String) {
    result.status = if cancel.load(Ordering::Relaxed) { "cancelled" } else { "failed" }.into();
    result.error = reason;
}

fn finish_copies(
    pending: &mut Vec<PendingCopy>, plan: &ArchivePlan, results: &mut [ReportEntry],
    reserved: &HashSet<PathBuf>, cancel: &AtomicBool, buffer: &mut [u8],
    progress: &mut ImportProgress<impl FnMut(TransferActivity)>, done: &mut u64,
) -> bool {
    for copy in pending.drain(..) {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let index = copy.index;
        let size = copy.size;
        let entry = &plan.entries[index];
        let result = &mut results[index];
        match verify_and_publish(copy, entry, reserved, cancel, buffer, |bytes| {
            progress.emit("正在校验 SHA-256", Some(entry), index + 1, bytes, size, *done + bytes, None, false);
        }) {
            Ok((path, hash)) => {
                result.status = "success".into();
                result.destination = strip_verbatim(&path);
                result.sha256 = hash;
                result.size = size;
                *done = done.saturating_add(size);
            }
            Err(error) => {
                let full = is_storage_full(&error);
                mark_failure(result, cancel, error.to_string());
                if full {
                    return true;
                }
            }
        }
    }
    false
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
        let dst = dir.join("target.bin");
        fs::write(&dst, b"existing").unwrap();
        let parent = std::sync::Arc::new(Directory::open(&dir, false).unwrap());
        let mut staged = StagedFile::create(parent).unwrap();
        staged.file_mut().write_all(b"new").unwrap();
        let err = staged.publish(&dir, dst.file_name().unwrap()).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&dst).unwrap(), b"existing");
        staged.publish(&dir, "next.bin".as_ref()).unwrap();
        drop(staged);
        assert_eq!(fs::read(dir.join("next.bin")).unwrap(), b"new");
        fs::remove_dir_all(&dir).unwrap();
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

        #[cfg(windows)]
        let locked_target = {
            use std::os::windows::fs::OpenOptionsExt;
            let file = File::options().read(true).share_mode(0).open(&entry.destination).unwrap();
            assert!(File::open(&entry.destination).is_err());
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
    fn import_blocks_directory_links_before_comparison_or_copy() {
        let base = std::env::temp_dir().join(format!("cam-test-link-{}", Uuid::new_v4()));
        let outside = base.join("outside");
        let library = base.join("archive");
        fs::create_dir_all(&outside).unwrap();
        fs::create_dir_all(&library).unwrap();
        let mut plan = single_file_plan(&base);
        fs::write(outside.join("target.JPG"), b"photo").unwrap();
        let linked = library.join("project");
        crate::engine::platform::test_directory_link(&outside, &linked);
        plan.root = library.to_string_lossy().into_owned();
        plan.entries[0].destination = linked.join("target.JPG").to_string_lossy().into_owned();
        let (report, written) = execute_import(&plan, &base.join("manifests"), &AtomicBool::new(false), |_| {});
        written.unwrap();
        assert_eq!(report.entries[0].status, "failed");
        assert_eq!(fs::read(outside.join("target.JPG")).unwrap(), b"photo");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn import_checks_directory_identity_before_publishing() {
        let base = std::env::temp_dir().join(format!("cam-test-swap-{}", Uuid::new_v4()));
        let archive = base.join("archive");
        let moved = base.join("moved");
        fs::create_dir_all(&archive).unwrap();
        let mut plan = single_file_plan(&base);
        plan.entries[0].destination = archive.join("target.JPG").to_string_lossy().into_owned();
        let directory = std::sync::Arc::new(Directory::open(&archive, false).unwrap());
        let cancel = AtomicBool::new(false);
        let mut buffer = [0; 8];
        let pending = stage_copy(File::open(&plan.entries[0].source).unwrap(), 5, directory, 0, &cancel, &mut buffer, |_| {}).unwrap();
        fs::rename(&archive, &moved).unwrap();
        fs::create_dir(&archive).unwrap();
        let result = verify_and_publish(pending, &plan.entries[0], &HashSet::new(), &cancel, &mut buffer, |_| {});
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(fs::read_dir(&moved).unwrap().count(), 0);
        assert_eq!(fs::read_dir(&archive).unwrap().count(), 0);
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn import_rejects_replaced_staging_file_after_readback() {
        let base = std::env::temp_dir().join(format!("cam-test-stage-swap-{}", Uuid::new_v4()));
        fs::create_dir(&base).unwrap();
        let plan = single_file_plan(&base);
        let source = &plan.entries[0].source;
        let cancel = AtomicBool::new(false);
        let mut buffer = [0; 8];
        for use_link in [false, true] {
            let directory = std::sync::Arc::new(Directory::open(&base, false).unwrap());
            let pending = stage_copy(File::open(source).unwrap(), 5, directory, 0, &cancel, &mut buffer, |_| {}).unwrap();
            let staging = fs::read_dir(&base).unwrap().flatten().find(|item| item.file_name().to_string_lossy().starts_with(".cam-tmp-")).unwrap().path();
            let staged_path = staging.join("copy");
            let result = verify_and_publish(pending, &plan.entries[0], &HashSet::new(), &cancel, &mut buffer, |_| {
                fs::remove_file(&staged_path).unwrap();
                if use_link { std::os::unix::fs::symlink(source, &staged_path).unwrap(); }
                else { fs::write(&staged_path, b"wrong").unwrap(); }
            });
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
            assert!(!Path::new(&plan.entries[0].destination).exists());
            assert!(!staging.exists());
        }
        assert_eq!(fs::read(source).unwrap(), b"photo");
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn import_keeps_staging_identity_locked_through_readback() {
        let base = std::env::temp_dir().join(format!("cam-test-stage-lock-{}", Uuid::new_v4()));
        fs::create_dir(&base).unwrap();
        let plan = single_file_plan(&base);
        let source = &plan.entries[0].source;
        let cancel = AtomicBool::new(false);
        let mut buffer = [0; 8];
        let directory = std::sync::Arc::new(Directory::open(&base, false).unwrap());
        let pending = stage_copy(File::open(source).unwrap(), 5, directory, 0, &cancel, &mut buffer, |_| {}).unwrap();
        let staging = fs::read_dir(&base).unwrap().flatten().find(|item| item.file_name().to_string_lossy().starts_with(".cam-tmp-")).unwrap().path();
        let (target, _) = verify_and_publish(pending, &plan.entries[0], &HashSet::new(), &cancel, &mut buffer, |_| {
            assert!(fs::rename(&staging, base.join("displaced")).is_err());
            assert!(fs::write(&staging, b"wrong").is_err());
        }).unwrap();
        assert_eq!(fs::read(target).unwrap(), b"photo");
        assert!(!staging.exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn suffix_index_honors_cancel_and_indexes_sparse_names() {
        let base = std::env::temp_dir().join(format!("cam-test-index-{}", Uuid::new_v4()));
        fs::create_dir(&base).unwrap();
        for suffix in (2..=150).rev() {
            fs::write(base.join(format!("target_{suffix}.JPG")), []).unwrap();
        }
        let dir = Directory::open(&base, false).unwrap();
        let cancel = AtomicBool::new(true);
        assert_eq!(index_existing_suffixes(&dir, &cancel).unwrap_err().kind(), io::ErrorKind::Interrupted);
        cancel.store(false, Ordering::Relaxed);
        let index = index_existing_suffixes(&dir, &cancel).unwrap();
        let suffixes: Vec<_> = index[&filename_key("target.JPG")].iter().map(|(suffix, _)| *suffix).collect();
        assert_eq!(suffixes, (2..=150).collect::<Vec<_>>());
        drop(dir);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn parallel_scan_progress_does_not_regress() {
        let base = std::env::temp_dir().join(format!("cam-test-progress-{}", Uuid::new_v4()));
        for group in 0..8 {
            let path = base.join("DCIM").join(group.to_string());
            fs::create_dir_all(&path).unwrap();
            for file in 0..40 { fs::write(path.join(format!("{file}.JPG")), b"image").unwrap(); }
        }
        let mut progress = Vec::new();
        let scanned = scan_media(base.to_str().unwrap(), &AtomicBool::new(false), |event| progress.push(event)).unwrap();
        assert_eq!(scanned.files.len(), 320);
        assert_eq!(progress.last().unwrap().index, 320);
        assert!(progress.windows(2).all(|pair| pair[0].count <= pair[1].count && pair[0].index <= pair[1].index));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn filename_utf8_check_distinguishes_invalid_encoding_from_replacement_character() {
        #[cfg(unix)]
        let invalid = {
            use std::os::unix::ffi::OsStringExt;
            std::ffi::OsString::from_vec(b"X\xFF.JPG".to_vec())
        };
        #[cfg(windows)]
        let invalid = {
            use std::os::windows::ffi::OsStringExt;
            std::ffi::OsString::from_wide(&[0x0058, 0xD800, 0x002E, 0x004A, 0x0050, 0x0047])
        };
        assert!(Path::new(&invalid).to_str().is_none());
        assert_eq!(Path::new("X�.JPG").to_str(), Some("X�.JPG"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn scan_preserves_utf8_name_without_colliding_with_non_utf8_names() {
        use std::os::unix::ffi::OsStrExt;
        let base = std::env::temp_dir().join(format!("cam-test-utf8-{}", Uuid::new_v4()));
        fs::create_dir(&base).unwrap();
        fs::write(base.join("X�.JPG"), b"valid").unwrap();
        fs::write(base.join(std::ffi::OsStr::from_bytes(b"X\xFF.JPG")), b"invalid").unwrap();
        let folder = base.join(std::ffi::OsStr::from_bytes(b"D\xFE"));
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("nested.JPG"), b"invalid ancestor").unwrap();
        let output = scan_media(base.to_str().unwrap(), &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(output.files.len(), 1);
        assert_eq!(fs::read(&output.files[0].source).unwrap(), b"valid");
        assert_eq!(output.warnings.iter().filter(|line| line.contains("UTF-8")).count(), 2);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn import_reuses_sparse_suffix_and_records_live_size() {
        let base = std::env::temp_dir().join(format!("cam-test-sparse-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&base).unwrap();
        let plan = single_file_plan(&base);
        let entry = &plan.entries[0];
        let data = vec![91; 3 * COMPARE_EDGE_BYTES];
        let mut different = data.clone();
        different[COMPARE_EDGE_BYTES + 3] = 7;
        fs::write(&entry.source, &data).unwrap();
        fs::write(&entry.destination, &different).unwrap();
        let original_copy = base.join("target_4.JPG");
        fs::write(&original_copy, &data).unwrap();
        let mut activities = Vec::new();
        let cancel = AtomicBool::new(false);
        let (report, manifest) = execute_import(&plan, &base.join("manifests"), &cancel, |activity| activities.push(activity));
        manifest.unwrap();
        assert_eq!(report.entries[0].status, "skipped");
        assert_eq!(Path::new(&report.entries[0].destination), original_copy);
        assert_eq!(report.entries[0].size, data.len() as u64);
        assert_eq!(report.entries[0].sha256, hex::encode(Sha256::digest(&data)));
        assert_eq!(activities.first().unwrap().kind, "import");
        assert_eq!(activities.last().unwrap().progress, 1.0);
        assert!(!base.join("target_2.JPG").exists());
        fs::remove_file(&original_copy).unwrap();
        let (report, manifest) = execute_import(&plan, &base.join("manifests"), &cancel, |_| {});
        manifest.unwrap();
        assert_eq!(report.entries[0].status, "success");
        assert_eq!(report.entries[0].size, data.len() as u64);
        assert_eq!(fs::read(base.join("target_2.JPG")).unwrap(), data);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn cancelled_copy_removes_staging_file_and_preserves_source() {
        let base = std::env::temp_dir().join(format!("cam-test-cancel-copy-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&base).unwrap();
        let plan = single_file_plan(&base);
        let cancel = AtomicBool::new(false);
        let mut buffer = [0; 2];
        let directory = std::sync::Arc::new(Directory::open(&base, false).unwrap());
        let result = stage_copy(File::open(&plan.entries[0].source).unwrap(), 5, directory, 0, &cancel,
            &mut buffer, |_| cancel.store(true, Ordering::Relaxed));
        assert_eq!(result.err().unwrap().kind(), io::ErrorKind::Interrupted);
        assert_eq!(fs::read(&plan.entries[0].source).unwrap(), b"photo");
        assert_eq!(fs::read_dir(&base).unwrap().count(), 1);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn filename_template_preserves_literal_braces_in_fields() {
        let mut settings = AppSettings { device: "{original}".into(), ..AppSettings::default() };
        settings.rules.filename = "{model}_{device}_{original}".into();
        let file = MediaFile {
            id: "id".into(), name: "take{date}.JPG".into(), relative: "take{date}.JPG".into(),
            source: "take{date}.JPG".into(), model: Some("{device}".into()), size: 1,
            captured_ms: 0, date: "2026-12-14".into(), date_source: "modified".into(),
            date_label: String::new(), category: "photo".into(),
        };
        let tokens = filename_tokens(&settings.rules.filename).unwrap();
        let path = output_relative(&file, &settings, &tokens, "Project", "Device", false);
        assert_eq!(path.file_name().unwrap(), "{device}_{original}_take{date}.JPG");
        assert!(filename_tokens("{unsupported}").is_err());
        assert!(filename_tokens("oops}").is_err());
        assert_eq!(safe_segment(&format!("{} .tail", "a".repeat(108))), "a".repeat(108));
    }

    #[test]
    fn archive_examples_use_existing_archive_rules_with_defaults_and_subdirectories() {
        let examples = archive_examples(AppSettings::default()).unwrap();
        assert_eq!(examples.len(), 3);
        let expected = [
            PathBuf::from("示例项目").join("示例相机").join(EXAMPLE_DATE)
                .join("ARW").join("DSC00001.ARW"),
            PathBuf::from("示例项目").join("示例相机").join(EXAMPLE_DATE)
                .join("VIDEO").join("C0001.MP4"),
            PathBuf::from("示例项目").join("示例相机").join(EXAMPLE_DATE)
                .join("XML").join("C0001.XML"),
        ];
        for (example, expected) in examples.iter().zip(&expected) {
            assert_eq!(Path::new(example), expected.as_path());
        }

        let mut settings = AppSettings {
            project: "Studio".into(),
            device: "A7C2".into(),
            ..AppSettings::default()
        };
        settings.rules.layers = vec!["project".into(), "original".into(), "date".into()];
        settings.rules.filename = "{date}_{model}_{original}".into();
        let custom_settings = settings.clone();
        let custom = archive_examples(custom_settings).unwrap();
        let expected = [
            PathBuf::from("Studio").join("DCIM").join("100MSDCF").join(EXAMPLE_DATE)
                .join("ARW").join("2025-03-15_A7C2_DSC00001.ARW"),
            PathBuf::from("Studio").join("PRIVATE").join("M4ROOT").join("CLIP").join(EXAMPLE_DATE)
                .join("VIDEO").join("2025-03-15_A7C2_C0001.MP4"),
            PathBuf::from("Studio").join("PRIVATE").join("M4ROOT").join("CLIP").join(EXAMPLE_DATE)
                .join("XML").join("2025-03-15_A7C2_C0001.XML"),
        ];
        for (example, expected) in custom.iter().zip(&expected) {
            assert_eq!(Path::new(example), expected.as_path());
        }

        settings.device = "  ".into();
        settings.rules.filename = "{unknown}".into();
        let error = archive_examples(settings).unwrap_err();
        assert!(error.contains("文件名模板"));
    }

    #[test]
    fn destination_space_uses_nearest_existing_directory_and_rejects_invalid_paths() {
        let base = std::env::temp_dir().join(format!("cam-test-space-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&base).unwrap();
        let nested = base.join("missing").join("deeper");
        assert_eq!(nearest_existing_dir(&nested).unwrap(), base);
        assert_eq!(probe_existing_dir(&nested).unwrap(), base);
        let space = destination_space(&nested.to_string_lossy()).unwrap();
        assert_eq!(space.free_bytes.is_some(), disk_space(&base).is_some());
        assert_eq!(
            serde_json::to_value(&space).unwrap(),
            serde_json::json!({ "freeBytes": space.free_bytes }),
        );

        assert!(destination_space("   ").is_err());
        let file = base.join("file.txt");
        fs::write(&file, b"x").unwrap();
        assert!(destination_space(&file.to_string_lossy()).is_err());
        assert!(destination_space(&file.join("child").to_string_lossy()).is_err());
        assert!(destination_space("relative-missing-cam-path").is_err());
        #[cfg(windows)]
        {
            for invalid in [r"D:\bad*dir", r"D:\bad?dir", r"D:\bad:dir", r"D:\bad<dir", r"D:\CON", r"D:\bad."] {
                let error = destination_space(invalid).unwrap_err();
                assert!(error.contains("无效"), "{invalid}: {error}");
            }
            assert!(validate_windows_probe_path(Path::new(r"\\server\share\photos")).is_ok());
            assert!(validate_windows_probe_path(Path::new(r"D:\photos\2025")).is_ok());
            assert!(destination_space(r"C:\").is_ok());
        }
        fs::remove_dir_all(&base).unwrap();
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
        build_minimal_tiff_with_ifd0_offset(le, 8, model, date_original, exif_offset_pad)
    }

    fn build_minimal_tiff_with_ifd0_offset(
        le: bool,
        ifd0_offset: u32,
        model: &str,
        date_original: &str,
        exif_offset_pad: usize,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        let push_u16 = |buf: &mut Vec<u8>, v: u16| {
            buf.extend_from_slice(&if le { v.to_le_bytes() } else { v.to_be_bytes() });
        };
        let push_u32 = |buf: &mut Vec<u8>, v: u32| {
            buf.extend_from_slice(&if le { v.to_le_bytes() } else { v.to_be_bytes() });
        };

        // Header: byte order + 42 + IFD0 offset
        if le {
            out.extend_from_slice(b"II");
        } else {
            out.extend_from_slice(b"MM");
        }
        push_u16(&mut out, 42);
        push_u32(&mut out, ifd0_offset);
        if out.len() < ifd0_offset as usize {
            out.resize(ifd0_offset as usize, 0);
        }

        let mut model_bytes = model.as_bytes().to_vec();
        model_bytes.push(0);
        let mut date_bytes = date_original.as_bytes().to_vec();
        date_bytes.push(0);

        // IFD0 at ifd0_offset: 2 entries (Model 0x0110, ExifIFD 0x8769) + next IFD (4 bytes)
        // Size of IFD0 = 2 + 2*12 + 4 = 30
        let model_offset = ifd0_offset + 30;
        let exif_ifd_offset = model_offset + model_bytes.len() as u32 + exif_offset_pad as u32;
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
    fn hasselblad_extensions_and_iso_datetime_metadata() {
        let base = std::env::temp_dir().join(format!(
            "cam-test-hasselblad-a-{}",
            Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&base).unwrap();

        for name in ["B0000079.3FR", "b0000079.3fr", "Job_0079.fff", "JOB_0079.FFF"] {
            assert_eq!(classify_file_name(name, false), Some("photo"), "name: {name}");
        }
        assert_eq!(classify(Path::new("DCIM/100HBLAD/B0000079.3FR")), Some("photo"));
        assert_eq!(classify(Path::new("DCIM/100HBLAD/Job_0079.fff")), Some("photo"));
        assert_eq!(classify(Path::new("DCIM/100HBLAD/b0000079.3fr")), Some("photo"));
        assert_eq!(classify(Path::new("DCIM/100HBLAD/JOB_0079.FFF")), Some("photo"));

        let colon_ms = parse_exif_datetime("2023:05:03 12:45:20");
        let iso_ms = parse_exif_datetime("2023-05-03T12:45:20");
        assert!(colon_ms.is_some());
        assert_eq!(iso_ms, colon_ms);

        let mut buf = Vec::new();

        // Phocus .FFF export: big-endian, IFD0 past the 32 KB prefix window, ISO 'T' time.
        let fff = base.join("Job_0079.FFF");
        let fff_bytes = build_minimal_tiff_with_ifd0_offset(
            false,
            600 * 1024,
            "Hasselblad X2D 100C",
            "2023-05-03T12:45:20",
            0,
        );
        fs::write(&fff, &fff_bytes).unwrap();
        assert_eq!(
            read_photo_metadata_with_buf(&fff, &mut buf),
            (iso_ms, Some("Hasselblad X2D 100C".into()))
        );

        // Camera .3FR: little-endian, IFD0 at offset 8, colon-separated time.
        let three_fr = base.join("B0000079.3FR");
        let three_fr_bytes = build_minimal_tiff(true, "X2D 100C", "2023:05:03 12:45:20", 0);
        fs::write(&three_fr, &three_fr_bytes).unwrap();
        assert_eq!(
            read_photo_metadata_with_buf(&three_fr, &mut buf),
            (colon_ms, Some("X2D 100C".into()))
        );

        fs::remove_dir_all(&base).unwrap();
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

    #[test]
    fn duplicate_hash_rejects_renamed_file_or_directory_during_verify() {
        let base = std::env::temp_dir().join(format!("cam-test-dup-rename-{}", Uuid::new_v4().simple()));
        let sub = base.join("shoot");
        fs::create_dir_all(&sub).unwrap();
        let data = vec![73u8; 3 * COMPARE_EDGE_BYTES];
        let src_path = base.join("src.JPG");
        let dst_path = sub.join("target.JPG");
        fs::write(&src_path, &data).unwrap();
        fs::write(&dst_path, &data).unwrap();
        let cancel = AtomicBool::new(false);
        let mut buffer = vec![0u8; 4 * COMPARE_EDGE_BYTES];

        // Concurrent target file rename during verification must not report skipped.
        let root_dir = std::sync::Arc::new(Directory::open(&base, false).unwrap());
        let sub_dir = root_dir.descend(Path::new("shoot")).unwrap();
        let mut renamed = false;
        let mut src_file = File::open(&src_path).unwrap();
        let res = duplicate_hash(
            &mut src_file,
            data.len() as u64,
            &base,
            Path::new("shoot"),
            &sub_dir,
            std::ffi::OsStr::new("target.JPG"),
            &cancel,
            &mut buffer,
            |_| {
                if !renamed {
                    renamed = true;
                    fs::rename(&dst_path, sub.join("moved.JPG")).unwrap();
                }
            },
        )
        .unwrap();
        assert_eq!(res, None);

        // Small files (<= 128 KiB) only invoke the final progress(size) callback; renaming there must still reject skipping.
        let small = vec![55u8; 16 * 1024];
        let small_src = base.join("small_src.JPG");
        let small_dst = sub.join("small_target.JPG");
        fs::write(&small_src, &small).unwrap();
        fs::write(&small_dst, &small).unwrap();
        let mut small_renamed = false;
        let mut small_file = File::open(&small_src).unwrap();
        let small_res = duplicate_hash(
            &mut small_file,
            small.len() as u64,
            &base,
            Path::new("shoot"),
            &sub_dir,
            std::ffi::OsStr::new("small_target.JPG"),
            &cancel,
            &mut buffer,
            |_| {
                if !small_renamed {
                    small_renamed = true;
                    fs::rename(&small_dst, sub.join("small_moved.JPG")).unwrap();
                }
            },
        )
        .unwrap();
        assert!(small_renamed);
        assert_eq!(small_res, None);

        // Replacing the target with a different file identity during verification must not report skipped.
        fs::rename(sub.join("moved.JPG"), &dst_path).unwrap();
        let mut replaced = false;
        let mut src_file = File::open(&src_path).unwrap();
        let res = duplicate_hash(
            &mut src_file,
            data.len() as u64,
            &base,
            Path::new("shoot"),
            &sub_dir,
            std::ffi::OsStr::new("target.JPG"),
            &cancel,
            &mut buffer,
            |_| {
                if !replaced {
                    replaced = true;
                    fs::rename(&dst_path, sub.join("old.JPG")).unwrap();
                    fs::write(&dst_path, &data).unwrap();
                }
            },
        )
        .unwrap();
        assert_eq!(res, None);

        // Parent directory identity mismatch (e.g. concurrent directory rename on Unix) must return InvalidInput.
        let other_sub = base.join("other_shoot");
        fs::create_dir(&other_sub).unwrap();
        let mut src_file = File::open(&src_path).unwrap();
        let err = duplicate_hash(
            &mut src_file,
            data.len() as u64,
            &base,
            Path::new("other_shoot"),
            &sub_dir,
            std::ffi::OsStr::new("target.JPG"),
            &cancel,
            &mut buffer,
            |_| {},
        )
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);

        #[cfg(unix)]
        {
            let mut dir_renamed = false;
            let mut src_file = File::open(&src_path).unwrap();
            let err = duplicate_hash(
                &mut src_file,
                data.len() as u64,
                &base,
                Path::new("shoot"),
                &sub_dir,
                std::ffi::OsStr::new("target.JPG"),
                &cancel,
                &mut buffer,
                |_| {
                    if !dir_renamed {
                        dir_renamed = true;
                        fs::rename(&sub, base.join("shoot_moved")).unwrap();
                    }
                },
            )
            .unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        }

        drop(sub_dir);
        drop(root_dir);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn index_existing_suffixes_ignores_leading_zero_variants_and_isolates_unreadable_variant() {
        let base = std::env::temp_dir().join(format!("cam-test-suffix-edge-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&base).unwrap();
        let plan = single_file_plan(&base);
        let entry = &plan.entries[0];
        let data = b"photo";
        fs::write(&entry.source, data).unwrap();
        // Leading-zero suffix must not be indexed as a canonical _2 conflict variant.
        fs::write(base.join("target_0002.JPG"), data).unwrap();
        let dir = Directory::open(&base, false).unwrap();
        let indexed = index_existing_suffixes(&dir, &AtomicBool::new(false)).unwrap();
        assert!(indexed.is_empty());
        drop(dir);

        // An unreadable _2 variant must not block copying into the free preferred destination.
        let blocked_variant = base.join("target_2.JPG");
        fs::write(&blocked_variant, data).unwrap();
        #[cfg(windows)]
        let _lock = {
            use std::os::windows::fs::OpenOptionsExt;
            fs::File::options().read(true).write(true).share_mode(0).open(&blocked_variant).unwrap()
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&blocked_variant, fs::Permissions::from_mode(0o000)).unwrap();
        }
        let (report, manifest) = execute_import(&plan, &base.join("manifests"), &AtomicBool::new(false), |_| {});
        manifest.unwrap();
        assert_eq!(report.status, "completed");
        assert_eq!(report.entries[0].status, "success");
        assert_eq!(Path::new(&report.entries[0].destination), Path::new(&entry.destination));
        assert_eq!(fs::read(&entry.destination).unwrap(), data);
        #[cfg(windows)]
        drop(_lock);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&blocked_variant, fs::Permissions::from_mode(0o644));
        }
        fs::remove_dir_all(base).unwrap();
    }

    fn test_media_file(
        id: &str,
        relative: &str,
        name: &str,
        category: &str,
        model: Option<&str>,
    ) -> MediaFile {
        MediaFile {
            id: id.into(),
            source: relative.into(),
            relative: relative.into(),
            name: name.into(),
            size: 1,
            captured_ms: EXAMPLE_CAPTURED_MS,
            date: EXAMPLE_DATE.into(),
            date_source: "modified".into(),
            date_label: String::new(),
            category: category.into(),
            model: model.map(str::to_string),
        }
    }

    fn plan_relatives(files: &[MediaFile], settings: &AppSettings, base: &Path) -> Vec<String> {
        let src = base.join("card");
        let dst = base.join("library");
        fs::create_dir_all(&src).unwrap();
        let mut scoped = settings.clone();
        scoped.destination = dst.to_string_lossy().into_owned();
        let plan = build_plan(&src.to_string_lossy(), files, &scoped).unwrap();
        plan.entries.into_iter().map(|entry| entry.relative).collect()
    }

    #[test]
    fn archive_rule_defaults_and_legacy_settings_deserialize() {
        let legacy: ArchiveRules = serde_json::from_str("{}").unwrap();
        assert!(legacy.preserve_sequences);
        assert!(!legacy.flatten_proxies);
        let explicit: ArchiveRules =
            serde_json::from_str(r#"{"preserveSequences":false,"flattenProxies":true}"#).unwrap();
        assert!(!explicit.preserve_sequences);
        assert!(explicit.flatten_proxies);

        let rules_json = serde_json::to_value(ArchiveRules::default()).unwrap();
        assert_eq!(rules_json["preserveSequences"], serde_json::json!(true));
        assert_eq!(rules_json["flattenProxies"], serde_json::json!(false));
        assert!(rules_json.get("preserve_sequences").is_none());

        let legacy_settings: AppSettings =
            serde_json::from_str(r#"{"destination":"D:\\lib","project":"P"}"#).unwrap();
        assert!(!legacy_settings.watch_cards);
        assert!(legacy_settings.rules.preserve_sequences);
        assert!(!legacy_settings.rules.flatten_proxies);

        let settings_json = serde_json::to_value(AppSettings::default()).unwrap();
        assert_eq!(settings_json["watchCards"], serde_json::json!(false));
        assert_eq!(settings_json["rules"]["preserveSequences"], serde_json::json!(true));
        assert_eq!(settings_json["rules"]["flattenProxies"], serde_json::json!(false));
        let explicit_settings: AppSettings =
            serde_json::from_str(r#"{"watchCards":true}"#).unwrap();
        assert!(explicit_settings.watch_cards);
    }

    #[test]
    fn scan_classifies_camera_formats_and_proxies_without_thumbnails() {
        assert_eq!(classify_file_name("C0001.LRV", false), Some("proxy"));
        assert_eq!(classify_file_name("C0001.LRF", false), Some("proxy"));
        assert_eq!(classify_file_name("C0001.lrv", true), Some("proxy"));
        assert_eq!(classify(Path::new("DCIM/CLIP/C0001.LRV")), Some("proxy"));
        assert_eq!(classify(Path::new("DCIM/CLIP/C0001.LRF")), Some("proxy"));
        assert_eq!(classify(Path::new("DCIM/SUB/C0001.MP4")), Some("proxy"));
        assert_eq!(classify_file_name("thumb.THM", false), None);

        let base = std::env::temp_dir().join(format!("cam-test-formats-{}", Uuid::new_v4().simple()));
        let src = base.join("card");
        let media_dir = src.join("DCIM/100MEDIA");
        let thumbs = src.join("DCIM/100GOPRO/THUMBNAILS");
        fs::create_dir_all(&media_dir).unwrap();
        fs::create_dir_all(&thumbs).unwrap();
        let names = [
            "VID_0001.INSV",
            "IMG_0001.INSP",
            "GOPR0001.GPR",
            "IMG_0001.CR3",
            "DSC00001.ARW",
            "B0000079.3FR",
            "Job_0079.fff",
            "C0001.LRV",
            "C0002.LRF",
            "DJI_0001.CRM",
            "C0001.XML",
            "THMBNL.THM",
        ];
        for name in names {
            fs::write(media_dir.join(name), b"media-placeholder").unwrap();
        }
        fs::write(thumbs.join("GOPR0001.JPG"), b"thumb").unwrap();
        fs::write(src.join("DCIM/100MEDIA/thumb.THM"), b"thumb").unwrap();

        let out = scan_media(src.to_str().unwrap(), &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(out.files.len(), 11);
        let by_name = |name: &str| out.files.iter().find(|file| file.name == name).unwrap();
        assert_eq!(by_name("VID_0001.INSV").category, "video");
        assert_eq!(by_name("IMG_0001.INSP").category, "photo");
        assert_eq!(by_name("GOPR0001.GPR").category, "photo");
        assert_eq!(by_name("IMG_0001.CR3").category, "photo");
        assert_eq!(by_name("DSC00001.ARW").category, "photo");
        assert_eq!(by_name("B0000079.3FR").category, "photo");
        assert_eq!(by_name("Job_0079.fff").category, "photo");
        assert_eq!(by_name("C0001.LRV").category, "proxy");
        assert_eq!(by_name("C0002.LRF").category, "proxy");
        assert_eq!(by_name("DJI_0001.CRM").category, "video");
        assert_eq!(by_name("C0001.XML").category, "sidecar");
        assert!(out.files.iter().all(|file| file.name != "THMBNL.THM"));
        assert!(out.files.iter().all(|file| file.name != "thumb.THM"));
        assert!(out.files.iter().all(|file| !file.relative.contains("THUMBNAILS")));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn preserve_sequences_keeps_dji_groups_original_names_and_scoped_selection() {
        let base = std::env::temp_dir().join(format!("cam-test-seq-{}", Uuid::new_v4().simple()));
        let files = vec![
            test_media_file(
                "p1",
                "DCIM/PANORAMA/DJI_20250101_0001_001.JPG",
                "DJI_20250101_0001_001.JPG",
                "photo",
                None,
            ),
            test_media_file(
                "p2",
                "DCIM/PANORAMA/DJI_20250101_0001_002.JPG",
                "DJI_20250101_0001_002.JPG",
                "photo",
                None,
            ),
            test_media_file(
                "h1",
                "DCIM/Hyperlapse/DJI_0002_001.MP4",
                "DJI_0002_001.MP4",
                "video",
                None,
            ),
            test_media_file(
                "near",
                "DCIM/PANORAMA_OLD/DJI_0003_001.JPG",
                "DJI_0003_001.JPG",
                "photo",
                None,
            ),
            test_media_file(
                "plain",
                "DCIM/100MEDIA/DJI_0004.MP4",
                "DJI_0004.MP4",
                "video",
                None,
            ),
        ];
        let mut settings = AppSettings {
            project: "Trip".into(),
            device: "DJI".into(),
            ..Default::default()
        };
        settings.rules.layers = vec!["project".into(), "device".into(), "date".into()];
        settings.rules.filename = "{date}_{original}".into();

        let relative = plan_relatives(&files, &settings, &base);
        assert_eq!(
            relative,
            vec![
                "Trip\\DJI\\DCIM\\PANORAMA\\DJI_20250101_0001_001.JPG",
                "Trip\\DJI\\DCIM\\PANORAMA\\DJI_20250101_0001_002.JPG",
                "Trip\\DJI\\DCIM\\Hyperlapse\\DJI_0002_001.MP4",
                "Trip\\DJI\\2025-03-15\\JPG\\2025-03-15_DJI_0003_001.JPG",
                "Trip\\DJI\\2025-03-15\\VIDEO\\2025-03-15_DJI_0004.MP4",
            ]
            .into_iter()
            .map(|path| path.replace('\\', std::path::MAIN_SEPARATOR_STR))
            .collect::<Vec<_>>()
        );

        settings.rules.preserve_sequences = false;
        let split = plan_relatives(&files, &settings, &base);
        assert_eq!(
            split[0],
            ["Trip", "DJI", "2025-03-15", "JPG", "2025-03-15_DJI_20250101_0001_001.JPG"]
                .iter()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        );
        assert_eq!(
            split[2],
            ["Trip", "DJI", "2025-03-15", "VIDEO", "2025-03-15_DJI_0002_001.MP4"]
                .iter()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        );

        settings.rules.mode = "original".into();
        settings.rules.preserve_sequences = true;
        let original = plan_relatives(&files, &settings, &base);
        assert_eq!(
            original[0],
            ["Trip", "DJI", "DCIM", "PANORAMA", "DJI_20250101_0001_001.JPG"]
                .iter()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        );
        assert_eq!(
            original[2],
            ["Trip", "DJI", "DCIM", "Hyperlapse", "DJI_0002_001.MP4"]
                .iter()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        );
        assert_eq!(
            original[4],
            ["Trip", "DJI", "DCIM", "100MEDIA", "2025-03-15_DJI_0004.MP4"]
                .iter()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        );

        // Only the supplied selection is planned; sibling sequence members on disk stay untouched.
        let src = base.join("card");
        fs::create_dir_all(src.join("DCIM/PANORAMA")).unwrap();
        fs::write(src.join("DCIM/PANORAMA/DJI_20250101_0001_003.JPG"), b"x").unwrap();
        let selected = vec![files[1].clone()];
        let mut dst_settings = settings.clone();
        dst_settings.rules.mode = "organized".into();
        dst_settings.destination = base.join("library").to_string_lossy().into_owned();
        let plan = build_plan(&src.to_string_lossy(), &selected, &dst_settings).unwrap();
        assert_eq!(plan.entries.len(), 1);
        assert_eq!(
            plan.entries[0].relative,
            ["Trip", "DJI", "DCIM", "PANORAMA", "DJI_20250101_0001_002.JPG"]
                .iter()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn flatten_proxies_organizes_lrf_lrv_under_project_device_proxy() {
        let base = std::env::temp_dir().join(format!("cam-test-proxy-{}", Uuid::new_v4().simple()));
        let files = vec![
            test_media_file("lrv1", "DCIM/CLIP/C0001.LRV", "C0001.LRV", "proxy", None),
            test_media_file("lrf1", "DCIM/CLIP/C0001.LRF", "C0001.LRF", "proxy", None),
            test_media_file("sub", "DCIM/SUB/C0002.MP4", "C0002.MP4", "proxy", None),
            test_media_file("lrv2", "SUB/C0001.LRV", "C0001.LRV", "proxy", None),
            test_media_file("video", "DCIM/CLIP/C0001.MP4", "C0001.MP4", "video", None),
        ];
        let mut settings = AppSettings {
            project: "Trip".into(),
            device: "Cam".into(),
            ..Default::default()
        };
        settings.rules.layers =
            vec!["project".into(), "device".into(), "date".into(), "original".into()];
        settings.rules.rename_lrf = true;
        settings.rules.flatten_proxies = true;

        let relative = plan_relatives(&files, &settings, &base);
        assert_eq!(
            relative[0],
            ["Trip", "Cam", "PROXY", "C0001.LRV"]
                .iter()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        );
        assert_eq!(
            relative[1],
            ["Trip", "Cam", "PROXY", "C0001_LRF.mp4"]
                .iter()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        );
        assert_eq!(
            relative[2],
            ["Trip", "Cam", "PROXY", "C0002.MP4"]
                .iter()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        );
        assert_eq!(
            relative[3],
            ["Trip", "Cam", "PROXY", "C0001_2.LRV"]
                .iter()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        );
        assert_eq!(
            relative[4],
            ["Trip", "Cam", "2025-03-15", "DCIM", "CLIP", "VIDEO", "C0001.MP4"]
                .iter()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        );

        settings.rules.flatten_proxies = false;
        let layered = plan_relatives(&files, &settings, &base);
        assert_eq!(
            layered[0],
            ["Trip", "Cam", "2025-03-15", "DCIM", "CLIP", "PROXY", "C0001.LRV"]
                .iter()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        );
        assert_eq!(
            layered[1],
            ["Trip", "Cam", "2025-03-15", "DCIM", "CLIP", "LRF", "C0001_LRF.mp4"]
                .iter()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        );

        settings.rules.flatten_proxies = true;
        settings.rules.separate_sidecars = false;
        let merged = plan_relatives(&files, &settings, &base);
        assert_eq!(
            merged[0],
            ["Trip", "Cam", "PROXY", "C0001.LRV"]
                .iter()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        );

        settings.rules.mode = "original".into();
        let original = plan_relatives(&files, &settings, &base);
        assert_eq!(
            original[0],
            ["Trip", "Cam", "DCIM", "CLIP", "C0001.LRV"]
                .iter()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn detected_camera_recognizes_models_paths_and_avoids_mixed_misidentification() {
        let f = |model: Option<&str>, relative: &str| {
            let name = relative.rsplit(['/', '\\']).next().unwrap();
            test_media_file("id", relative, name, "photo", model)
        };
        assert_eq!(detected_camera(&[]), None);
        assert_eq!(detected_camera(&[f(None, "misc/notes.txt")]), None);
        assert_eq!(detected_camera(&[f(None, "DCIM/PANORAMA_OLD/RANDOM.JPG")]), None);
        assert_eq!(detected_camera(&[f(None, "DCIM/100GOPRO_BACKUP/RANDOM.MP4")]), None);
        assert_eq!(detected_camera(&[f(None, "DCIM/100CANONICAL/RANDOM.JPG")]), None);
        assert_eq!(detected_camera(&[f(None, "DCIM/100MSDCF_OLD/DSCABC.JPG")]), None);
        assert_eq!(detected_camera(&[f(None, "DCIM/Camera01/VID_0001.MP4")]), None);

        assert_eq!(
            detected_camera(&[f(Some("ILCE-7M4"), "DCIM/100MSDCF/DSC00001.JPG")]),
            Some("Sony ILCE-7M4".into())
        );
        assert_eq!(
            detected_camera(&[f(Some("Canon EOS R5"), "DCIM/100CANON/IMG_0001.CR3")]),
            Some("Canon EOS R5".into())
        );
        assert_eq!(
            detected_camera(&[f(Some("HERO11 Black"), "DCIM/100GOPRO/GOPR0001.GPR")]),
            Some("GoPro HERO11 Black".into())
        );
        assert_eq!(
            detected_camera(&[f(Some("Insta360 X3"), "DCIM/VID_0001.INSV")]),
            Some("Insta360 X3".into())
        );
        assert_eq!(
            detected_camera(&[f(Some("FC3582"), "DCIM/100MEDIA/DJI_0001.JPG")]),
            Some("DJI 飞行器".into())
        );
        assert_eq!(
            detected_camera(&[f(Some("DJI Osmo Pocket 3"), "DCIM/100MEDIA/DJI_0001.MP4")]),
            Some("DJI Pocket".into())
        );
        assert_eq!(
            detected_camera(&[f(Some("Osmo Action 4"), "DCIM/100MEDIA/DJI_0001.MP4")]),
            Some("DJI Action".into())
        );

        assert_eq!(
            detected_camera(&[f(None, "DCIM/100GOPRO/GOPR0001.MP4")]),
            Some("GoPro".into())
        );
        assert_eq!(
            detected_camera(&[f(None, "DCIM/100GOPRO/GX010001.MP4")]),
            Some("GoPro".into())
        );
        assert_eq!(
            detected_camera(&[f(None, "DCIM/VID_0001.INSV")]),
            Some("Insta360".into())
        );
        assert_eq!(
            detected_camera(&[f(None, "DCIM/100CANON/IMG_0001.CR3")]),
            Some("Canon".into())
        );
        assert_eq!(
            detected_camera(&[f(None, "DCIM/100MSDCF/DSC00001.ARW")]),
            Some("Sony".into())
        );
        assert_eq!(
            detected_camera(&[f(None, "DCIM/PANORAMA/DJI_0001.JPG")]),
            Some("DJI".into())
        );
        assert_eq!(
            detected_camera(&[f(None, "DCIM/HYPERLAPSE/DJI_0001.JPG")]),
            Some("DJI".into())
        );

        assert_eq!(
            detected_camera(&[
                f(Some("ILCE-7M4"), "DCIM/100MSDCF/DSC00001.JPG"),
                f(Some("ILCE-1"), "DCIM/100MSDCF/DSC00002.JPG"),
            ]),
            Some("Sony".into())
        );
        assert_eq!(
            detected_camera(&[
                f(Some("ILCE-7M4"), "DCIM/100MSDCF/DSC00001.JPG"),
                f(Some("Canon EOS R5"), "DCIM/100CANON/IMG_0001.CR3"),
            ]),
            None
        );
        assert_eq!(
            detected_camera(&[
                f(Some("FC3582"), "DCIM/100MEDIA/DJI_0001.JPG"),
                f(Some("Mavic 3"), "DCIM/100MEDIA/DJI_0002.JPG"),
            ]),
            Some("DJI 飞行器".into())
        );
        assert_eq!(
            detected_camera(&[
                f(Some("FC3582"), "DCIM/100MEDIA/DJI_0001.JPG"),
                f(Some("Osmo Pocket 3"), "DCIM/100MEDIA/DJI_0002.JPG"),
            ]),
            Some("DJI".into())
        );
        assert_eq!(
            detected_camera(&[f(Some("ILCE-7M4"), "DCIM/100GOPRO/DSC00001.JPG")]),
            None
        );
        assert_eq!(
            detected_camera(&[f(Some("NIKON Z6"), "DCIM/100NIKON/DSC_0001.JPG")]),
            None
        );
        assert_eq!(
            detected_camera(&[
                f(None, "DCIM/VID_0001.INSV"),
                f(None, "DCIM/100GOPRO/GOPR0001.MP4"),
            ]),
            None
        );
    }

    #[test]
    fn detected_camera_recognizes_hasselblad_models() {
        let cases = [
            ("X2D 100C", "Hasselblad X2D 100C"),
            ("Hasselblad X2D 100C", "Hasselblad X2D 100C"),
            ("X1D", "Hasselblad X1D"),
            ("Hasselblad X1D", "Hasselblad X1D"),
            ("X1D II 50C", "Hasselblad X1D II 50C"),
            ("Hasselblad X1DM2-50c", "Hasselblad X1DM2-50c"),
            ("CFV 100C/Electronic Shutter", "Hasselblad CFV 100C"),
            (" CFV-50c/Flash Sync", "Hasselblad CFV-50c"),
            ("Hasselblad CFV-50c", "Hasselblad CFV-50c"),
            ("Hasselblad H3D", "Hasselblad H3D"),
            ("Hasselblad H5D-50c", "Hasselblad H5D-50c"),
            ("Hasselblad H6D-100cMS", "Hasselblad H6D-100cMS"),
            ("Hasselblad 500 mech.", "Hasselblad 500 mech."),
            ("907X 50C", "Hasselblad 907X 50C"),
        ];
        for (raw, label) in cases {
            let info = classify_camera_model(raw).unwrap_or_else(|| panic!("unclassified: {raw:?}"));
            assert_eq!(info.brand, CameraBrand::Hasselblad, "brand for {raw:?}");
            assert_eq!(info.dji_kind, None, "kind for {raw:?}");
            assert_eq!(info.label, label, "label for {raw:?}");
        }
        assert_eq!(classify_camera_model(" Flash Sync"), None);
        assert_eq!(classify_camera_model("/Flash Sync"), None);
        assert_eq!(
            classify_camera_model("DJI Mavic 3 Hasselblad").map(|info| info.brand),
            Some(CameraBrand::Dji)
        );

        let f = |model: Option<&str>, relative: &str| {
            let name = relative.rsplit(['/', '\\']).next().unwrap();
            test_media_file("id", relative, name, "photo", model)
        };
        assert_eq!(
            detected_camera(&[f(Some("X2D 100C"), "DCIM/100HBLAD/B0000079.3FR")]),
            Some("Hasselblad X2D 100C".into())
        );
        assert_eq!(
            detected_camera(&[
                f(Some("X2D 100C"), "DCIM/100HBLAD/B0000079.3FR"),
                f(Some("Hasselblad X2D 100C"), "DCIM/100HBLAD/Job_0079.fff"),
            ]),
            Some("Hasselblad X2D 100C".into())
        );
        assert_eq!(
            detected_camera(&[f(None, "DCIM/100HBLAD/B0000079.3FR")]),
            Some("Hasselblad".into())
        );
        assert_eq!(
            detected_camera(&[
                f(Some("X1D II 50C"), "DCIM/100HBLAD/B0000079.3FR"),
                f(Some("Hasselblad X1DM2-50c"), "DCIM/100HBLAD/x1d-II-sample-02.fff"),
            ]),
            Some("Hasselblad".into())
        );
        assert_eq!(
            detected_camera(&[
                f(Some("X2D 100C"), "DCIM/100HBLAD/B0000079.3FR"),
                f(Some("ILCE-7M4"), "DCIM/100MSDCF/DSC00001.ARW"),
            ]),
            None
        );
        assert_eq!(
            detected_camera(&[f(Some(" Flash Sync"), "DCIM/100HBLAD/B0000079.3FR")]),
            None
        );
        // 3FR/FFF path brands are extension-only and ignore conflicting directory/name hints.
        assert_eq!(
            detected_camera(&[f(
                Some("Hasselblad X2D 100C"),
                "DCIM/100MSDCF/DSC00001.FFF"
            )]),
            Some("Hasselblad X2D 100C".into())
        );
        assert_eq!(
            detected_camera(&[f(None, "DCIM/100MSDCF/DSC00001.3FR")]),
            Some("Hasselblad".into())
        );
        assert_eq!(
            detected_camera(&[f(None, "DCIM/100HBLAD/Job_0079.fff")]),
            Some("Hasselblad".into())
        );
    }

    #[test]
    fn detected_camera_recognizes_dji_l_series_models() {
        for raw in ["L1D-20c", "L2D-20c", "l2d-20c"] {
            let info = classify_camera_model(raw).unwrap_or_else(|| panic!("unclassified: {raw:?}"));
            assert_eq!(info.brand, CameraBrand::Dji, "brand for {raw:?}");
            assert_eq!(
                info.dji_kind,
                Some(DjiCameraKind::Aircraft),
                "kind for {raw:?}"
            );
            assert_eq!(info.label, "DJI 飞行器", "label for {raw:?}");
        }
        assert_eq!(classify_camera_model("L1D-20"), None);
        assert_eq!(classify_camera_model("L1D-abc"), None);
        assert_eq!(classify_camera_model("LXD-20c"), None);

        let f = |model: Option<&str>, relative: &str| {
            let name = relative.rsplit(['/', '\\']).next().unwrap();
            test_media_file("id", relative, name, "photo", model)
        };
        assert_eq!(
            detected_camera(&[f(Some("L2D-20c"), "DCIM/100MEDIA/DJI_0023.DNG")]),
            Some("DJI 飞行器".into())
        );
        assert_eq!(
            detected_camera(&[
                f(Some("L2D-20c"), "DCIM/100MEDIA/DJI_0023.DNG"),
                f(Some("FC3582"), "DCIM/100MEDIA/DJI_0001.JPG"),
            ]),
            Some("DJI 飞行器".into())
        );
        assert_eq!(
            detected_camera(&[
                f(Some("L2D-20c"), "photos/A.DNG"),
                f(Some("X2D 100C"), "photos/B.TIF"),
            ]),
            None
        );
    }
}
