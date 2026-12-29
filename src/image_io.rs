// SPDX-License-Identifier: MIT

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::UNIX_EPOCH;

use crate::config::cache_dir;

const VIDEO_EXTS: &[&str] = &["mp4", "webm", "mkv", "mov", "m4v"];

pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn is_video_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIDEO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn resolve_image_path(path: &Path) -> Result<PathBuf, String> {
    if !path.is_file() {
        return Err(format!("wallpaper not found: {}", path.display()));
    }
    if !is_video_path(path) {
        return Ok(path.to_path_buf());
    }
    extract_video_first_frame(path)
}

pub fn extract_video_first_frame(video: &Path) -> Result<PathBuf, String> {
    let dir = cache_dir().join("bwliss-wallpaper").join("live-frames");
    fs::create_dir_all(&dir).map_err(|e| format!("create live-frames dir: {e}"))?;
    let mtime = fs::metadata(video)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let mut hasher = DefaultHasher::new();
    video.hash(&mut hasher);
    mtime.hash(&mut hasher);
    let frame = dir.join(format!("{:016x}.jpg", hasher.finish()));
    if frame.is_file() {
        return Ok(frame);
    }
    let tmp = dir.join(format!("{:016x}.{}.jpg", hasher.finish(), std::process::id()));
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(video)
        .args(["-frames:v", "1", "-q:v", "2"])
        .arg(&tmp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("spawn ffmpeg: {e}"))?;
    if !status.success() {
        let _ = fs::remove_file(&tmp);
        return Err(format!("ffmpeg failed with {status} for {}", video.display()));
    }
    fs::rename(&tmp, &frame).map_err(|e| format!("rename extracted frame: {e}"))?;
    Ok(frame)
}

pub fn load_rgba_image(path: &Path, max_dim: u32) -> Result<DecodedImage, String> {
    let resolved = resolve_image_path(path)?;
    let img = image::open(&resolved)
        .map_err(|e| format!("decode {}: {e}", resolved.display()))?;
    let img = if max_dim > 0 && (img.width() > max_dim || img.height() > max_dim) {
        img.resize(max_dim, max_dim, image::imageops::FilterType::CatmullRom)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Ok(DecodedImage {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

pub fn solid_color_image(rgb: [u8; 3]) -> DecodedImage {
    DecodedImage {
        width: 1,
        height: 1,
        rgba: vec![rgb[0], rgb[1], rgb[2], 255],
    }
}
