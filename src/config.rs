// SPDX-License-Identifier: MIT

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::transitions::{TransitionKind, TransitionSelection};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallpaperConfig {
    pub transitions: Vec<String>,
    pub duration_secs: f32,
    pub angle_deg: f32,
    pub origin: [f32; 2],
    pub wave: [f32; 2],
    pub fps: u32,
}

impl Default for WallpaperConfig {
    fn default() -> Self {
        Self {
            transitions: TransitionSelection::default().to_id_list(),
            duration_secs: 1.0,
            angle_deg: 30.0,
            origin: [0.5, 0.5],
            wave: [20.0, 20.0],
            fps: 120,
        }
    }
}

impl WallpaperConfig {
    pub fn selection(&self) -> TransitionSelection {
        TransitionSelection::from_ids(&self.transitions)
    }

    pub fn set_selection(&mut self, sel: &TransitionSelection) {
        self.transitions = sel.to_id_list();
    }
}

pub fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|h| h.join(".cache"))
        })
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

pub fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|h| h.join(".config"))
        })
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

pub fn config_path() -> PathBuf {
    config_dir().join("bwliss").join("wallpaper.json")
}

pub fn current_wallpaper_path() -> PathBuf {
    cache_dir().join("current_wallpaper")
}

pub fn read_current_wallpaper() -> Option<PathBuf> {
    let raw = fs::read_to_string(current_wallpaper_path()).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = PathBuf::from(trimmed);
    path.is_absolute().then_some(path)
}

pub fn write_current_wallpaper(path: &Path) -> io::Result<()> {
    let target = current_wallpaper_path();
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = target.with_extension("tmp");
    fs::write(&tmp, format!("{}\n", path.display()))?;
    fs::rename(tmp, target)
}

pub fn load_config() -> WallpaperConfig {
    let path = config_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(cfg) = serde_json::from_str::<WallpaperConfig>(&raw) {
            return cfg;
        }
    }
    WallpaperConfig::default()
}

pub fn save_config(cfg: &WallpaperConfig) -> io::Result<()> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(cfg).map_err(io::Error::other)?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, format!("{json}\n"))?;
    fs::rename(tmp, path)
}

/// Reads the user's transition checkbox selection from `configure-system` prefs `extra`.
/// Checks `wallTransitions` (array of IDs) first, then falls back to legacy `wallTransType`.
pub fn resolve_prefs_transition_selection(extra: &Map<String, Value>) -> TransitionSelection {
    if let Some(arr) = extra.get("wallTransitions").and_then(Value::as_array) {
        let ids: Vec<String> = arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        if !ids.is_empty() {
            return TransitionSelection::from_ids(&ids);
        }
    }
    if let Some(single) = extra.get("wallTransType").and_then(Value::as_str) {
        return TransitionSelection::from_csv(single);
    }
    TransitionSelection::default()
}

pub fn resolve_prefs_duration(extra: &Map<String, Value>) -> f32 {
    extra
        .get("wallTransDuration")
        .and_then(Value::as_f64)
        .map(|v| (v as f32).clamp(0.1, 10.0))
        .unwrap_or(1.0)
}

pub fn resolve_prefs_angle(extra: &Map<String, Value>) -> f32 {
    extra
        .get("wallTransAngle")
        .and_then(Value::as_f64)
        .map(|v| (v as f32).rem_euclid(360.0))
        .unwrap_or(30.0)
}

pub fn state_cache_path() -> PathBuf {
    cache_dir().join("bwliss-wallpaper").join("outputs.json")
}

pub fn load_cached_output_map() -> std::collections::BTreeMap<String, PathBuf> {
    fs::read_to_string(state_cache_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_cached_output_map(map: &std::collections::BTreeMap<String, PathBuf>) -> io::Result<()> {
    let path = state_cache_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(map).map_err(io::Error::other)?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, format!("{json}\n"))?;
    fs::rename(tmp, path)
}

pub fn transition_ids_from_names(names: &[String]) -> Vec<TransitionKind> {
    TransitionSelection::from_ids(names).normalized()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_selection_prefers_array_then_legacy_single() {
        let mut extra = Map::new();
        extra.insert("wallTransType".into(), Value::from("wipe"));
        assert_eq!(
            resolve_prefs_transition_selection(&extra).is_forced(),
            Some(TransitionKind::Wipe)
        );
        extra.insert(
            "wallTransitions".into(),
            serde_json::json!(["doom", "peel"]),
        );
        let sel = resolve_prefs_transition_selection(&extra);
        assert_eq!(sel.is_forced(), None);
        assert_eq!(sel.normalized(), vec![TransitionKind::Doom, TransitionKind::Peel]);
    }
}
