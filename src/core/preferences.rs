use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use bevy::prelude::{Resource, warn};
use bevy::window::PresentMode;
use oxin_app::{DebugDisplayConfig, DebugDisplayMode, resolve_assets_dir};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::play::hud::subtitles::{SubtitleConfig, SubtitleHighlightMode, SubtitleTemplate};

const PREFERENCES_REL_PATH: &str = "userdata/preferences.json";
const PREFERENCES_SCHEMA_VERSION: &str = "2.1.1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VSyncMode {
    Off,
    #[default]
    On,
    Adaptive,
}

impl VSyncMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::On => "On",
            Self::Adaptive => "Adaptive",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "false" | "0" | "none" => Some(Self::Off),
            "on" | "true" | "1" | "vsync" => Some(Self::On),
            "adaptive" | "relaxed" => Some(Self::Adaptive),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::On,
            Self::On => Self::Adaptive,
            Self::Adaptive => Self::Off,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Off => Self::Adaptive,
            Self::On => Self::Off,
            Self::Adaptive => Self::On,
        }
    }

    pub fn to_present_mode(self) -> PresentMode {
        match self {
            Self::Off => PresentMode::AutoNoVsync,
            Self::On => PresentMode::AutoVsync,
            Self::Adaptive => PresentMode::FifoRelaxed,
        }
    }
}

/// What the line under the health bar shows during a song.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScoreHudMode {
    /// V-Slice: score only, sitting on the right of the health bar.
    #[default]
    VSlice,
    /// Score and accuracy, centered under the bar.
    Important,
    /// Score, accuracy, combo breaks and the V-Slice clear rank, centered.
    Detailed,
}

impl ScoreHudMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::VSlice => "vslice",
            Self::Important => "important",
            Self::Detailed => "detailed",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::VSlice => "V-SLICE",
            Self::Important => "IMPORTANT",
            Self::Detailed => "DETAILED",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "important" | "solo" | "sololoimportante" | "acc" => Self::Important,
            "detailed" | "detail" | "full" => Self::Detailed,
            _ => Self::VSlice,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::VSlice => Self::Important,
            Self::Important => Self::Detailed,
            Self::Detailed => Self::VSlice,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::VSlice => Self::Detailed,
            Self::Important => Self::VSlice,
            Self::Detailed => Self::Important,
        }
    }

    pub fn is_centered(self) -> bool {
        !matches!(self, Self::VSlice)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DebugDisplayPref {
    Off,
    Simple,
    #[default]
    Advanced,
}

impl DebugDisplayPref {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Simple => "Simple",
            Self::Advanced => "Advanced",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "false" | "0" | "none" => Some(Self::Off),
            "simple" | "basic" | "fps" => Some(Self::Simple),
            "advanced" | "full" | "true" | "1" => Some(Self::Advanced),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Simple,
            Self::Simple => Self::Advanced,
            Self::Advanced => Self::Off,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Off => Self::Advanced,
            Self::Simple => Self::Off,
            Self::Advanced => Self::Simple,
        }
    }

    pub fn to_app_mode(self) -> DebugDisplayMode {
        match self {
            Self::Off => DebugDisplayMode::Off,
            Self::Simple => DebugDisplayMode::Simple,
            Self::Advanced => DebugDisplayMode::Advanced,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HapticsMode {
    #[default]
    All,
    #[serde(rename = "Notes Only", alias = "NotesOnly", alias = "notes_only")]
    NotesOnly,
    None,
}

impl HapticsMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::NotesOnly => "Notes Only",
            Self::None => "None",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace(['_', '-'], " ").as_str() {
            "all" | "on" | "true" => Some(Self::All),
            "notes only" | "notesonly" | "notes" => Some(Self::NotesOnly),
            "none" | "off" | "false" => Some(Self::None),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::All => Self::NotesOnly,
            Self::NotesOnly => Self::None,
            Self::None => Self::All,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::All => Self::None,
            Self::NotesOnly => Self::All,
            Self::None => Self::NotesOnly,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ScreenshotPreferences {
    pub should_hide_mouse: bool,
    pub fancy_preview: bool,
    pub preview_on_save: bool,
}

impl Default for ScreenshotPreferences {
    fn default() -> Self {
        Self {
            should_hide_mouse: true,
            fancy_preview: true,
            preview_on_save: true,
        }
    }
}

/// Complete V-Slice user preferences schema plus Oxide gameplay/subtitle extensions.
/// Persisted as JSON in `userdata/preferences.json` (unknown fields are preserved on round-trip).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PreferencesData {
    pub version: String,
    pub framerate: u32,
    pub unlocked_framerate: bool,
    pub vsync_mode: VSyncMode,
    pub naughtyness: bool,
    pub downscroll: bool,
    pub flashing_lights: bool,
    pub zoom_camera: bool,
    pub subtitles: bool,
    pub debug_display: DebugDisplayPref,
    #[serde(rename = "debugDisplayBGOpacity", alias = "debug_display_bg_opacity")]
    pub debug_display_bg_opacity: u8,
    pub haptics_mode: HapticsMode,
    pub haptics_intensity_multiplier: f32,
    pub auto_pause: bool,
    pub auto_fullscreen: bool,
    pub global_offset: i32,
    pub audio_visual_offset: i32,
    pub strumline_background_opacity: u8,
    #[serde(rename = "enabledDiscordRPC", alias = "enabled_discord_rpc")]
    pub enabled_discord_rpc: bool,
    pub screenshot: ScreenshotPreferences,

    // Oxide gameplay & subtitle extensions
    pub ghost_tap: bool,
    pub lazer_scoring: bool,
    pub no_shaders: bool,
    pub subtitle_template: String,
    pub subtitle_highlight: String,
    pub subtitle_idle_preset: usize,
    pub score_hud_mode: String,

    // Mod-defined custom preferences persisted per mod id (mirrors V-Slice `Save.modOptions`).
    pub mod_options: BTreeMap<String, BTreeMap<String, Value>>,

    // Preserve any unrecognized fields on round-trip.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Default for PreferencesData {
    fn default() -> Self {
        Self {
            version: PREFERENCES_SCHEMA_VERSION.to_string(),
            framerate: 60,
            unlocked_framerate: false,
            vsync_mode: VSyncMode::On,
            naughtyness: true,
            downscroll: false,
            flashing_lights: true,
            zoom_camera: true,
            subtitles: true,
            debug_display: DebugDisplayPref::Advanced,
            debug_display_bg_opacity: 55,
            haptics_mode: HapticsMode::All,
            haptics_intensity_multiplier: 1.0,
            auto_pause: true,
            auto_fullscreen: false,
            global_offset: 0,
            audio_visual_offset: 0,
            strumline_background_opacity: 0,
            enabled_discord_rpc: true,
            screenshot: ScreenshotPreferences::default(),
            ghost_tap: true,
            lazer_scoring: false,
            no_shaders: false,
            subtitle_template: "simple".to_string(),
            subtitle_highlight: "line".to_string(),
            subtitle_idle_preset: 0,
            score_hud_mode: ScoreHudMode::VSlice.as_str().to_string(),
            mod_options: BTreeMap::new(),
            extra: BTreeMap::new(),
        }
    }
}

impl PreferencesData {
    pub fn debug_display_config(&self) -> DebugDisplayConfig {
        DebugDisplayConfig {
            mode: self.debug_display.to_app_mode(),
            bg_opacity: f32::from(self.debug_display_bg_opacity.min(100)) / 100.0,
        }
    }

    pub fn parsed_subtitle_template(&self) -> SubtitleTemplate {
        SubtitleTemplate::from_name(&self.subtitle_template).unwrap_or_default()
    }

    pub fn parsed_subtitle_highlight(&self) -> SubtitleHighlightMode {
        SubtitleHighlightMode::from_name(&self.subtitle_highlight).unwrap_or_default()
    }

    pub fn subtitle_idle_text(&self) -> &'static str {
        match self.subtitle_idle_preset % 3 {
            1 => "...",
            2 => "♪",
            _ => "",
        }
    }

    pub fn subtitle_idle_label(&self) -> &'static str {
        match self.subtitle_idle_preset % 3 {
            1 => "DOTS (...)",
            2 => "NOTE (♪)",
            _ => "NONE",
        }
    }

    pub fn to_subtitle_config(&self) -> SubtitleConfig {
        SubtitleConfig {
            template: self.parsed_subtitle_template(),
            highlight_mode: self.parsed_subtitle_highlight(),
            idle_text: self.subtitle_idle_text().to_string(),
            ..SubtitleConfig::default()
        }
    }

    pub fn sanitize(&mut self) {
        self.framerate = self.framerate.clamp(30, 500);
        self.debug_display_bg_opacity = self.debug_display_bg_opacity.min(100);
        self.strumline_background_opacity = self.strumline_background_opacity.min(100);
        self.haptics_intensity_multiplier = if self.haptics_intensity_multiplier.is_finite() {
            self.haptics_intensity_multiplier.clamp(0.1, 5.0)
        } else {
            1.0
        };
        self.global_offset = self.global_offset.clamp(-500, 500);
        self.audio_visual_offset = self.audio_visual_offset.clamp(-500, 500);
        self.subtitle_idle_preset %= 3;
        self.score_hud_mode = self.parsed_score_hud_mode().as_str().to_string();
    }

    pub fn parsed_score_hud_mode(&self) -> ScoreHudMode {
        ScoreHudMode::parse(&self.score_hud_mode)
    }

    pub fn get_field(&self, key: &str) -> Option<Value> {
        let canon = canonical_core_key(key)?;
        Some(match canon {
            "framerate" => json!(self.framerate),
            "unlockedFramerate" => json!(self.unlocked_framerate),
            "vsyncMode" => json!(self.vsync_mode.as_str()),
            "naughtyness" => json!(self.naughtyness),
            "downscroll" => json!(self.downscroll),
            "flashingLights" => json!(self.flashing_lights),
            "zoomCamera" => json!(self.zoom_camera),
            "subtitles" => json!(self.subtitles),
            "debugDisplay" => json!(self.debug_display.as_str()),
            "debugDisplayBGOpacity" => json!(self.debug_display_bg_opacity),
            "hapticsMode" => json!(self.haptics_mode.as_str()),
            "hapticsIntensityMultiplier" => json!(self.haptics_intensity_multiplier),
            "autoPause" => json!(self.auto_pause),
            "autoFullscreen" => json!(self.auto_fullscreen),
            "globalOffset" => json!(self.global_offset),
            "audioVisualOffset" => json!(self.audio_visual_offset),
            "strumlineBackgroundOpacity" => json!(self.strumline_background_opacity),
            "enabledDiscordRPC" => json!(self.enabled_discord_rpc),
            "shouldHideMouse" => json!(self.screenshot.should_hide_mouse),
            "fancyPreview" => json!(self.screenshot.fancy_preview),
            "previewOnSave" => json!(self.screenshot.preview_on_save),
            "ghostTap" => json!(self.ghost_tap),
            "lazerScoring" => json!(self.lazer_scoring),
            "noShaders" => json!(self.no_shaders),
            "subtitleTemplate" => json!(self.subtitle_template),
            "subtitleHighlight" => json!(self.subtitle_highlight),
            "subtitleIdlePreset" => json!(self.subtitle_idle_preset),
            "scoreHudMode" => json!(self.parsed_score_hud_mode().as_str()),
            _ => return None,
        })
    }

    pub fn set_field(&mut self, key: &str, value: &Value) -> Result<Value, String> {
        let Some(canon) = canonical_core_key(key) else {
            return Err(format!("unknown preference key '{key}'"));
        };
        match canon {
            "framerate" => {
                let v = coerce_i64(value, canon)?.clamp(30, 500) as u32;
                self.framerate = v;
                Ok(json!(v))
            }
            "unlockedFramerate" => {
                let v = coerce_bool(value, canon)?;
                self.unlocked_framerate = v;
                Ok(json!(v))
            }
            "vsyncMode" => {
                let raw = coerce_str(value, canon)?;
                let v = VSyncMode::parse(&raw)
                    .ok_or_else(|| format!("invalid vsyncMode '{raw}' (expected Off, On, Adaptive)"))?;
                self.vsync_mode = v;
                Ok(json!(v.as_str()))
            }
            "naughtyness" => {
                let v = coerce_bool(value, canon)?;
                self.naughtyness = v;
                Ok(json!(v))
            }
            "downscroll" => {
                let v = coerce_bool(value, canon)?;
                self.downscroll = v;
                Ok(json!(v))
            }
            "flashingLights" => {
                let v = coerce_bool(value, canon)?;
                self.flashing_lights = v;
                Ok(json!(v))
            }
            "zoomCamera" => {
                let v = coerce_bool(value, canon)?;
                self.zoom_camera = v;
                Ok(json!(v))
            }
            "subtitles" => {
                let v = coerce_bool(value, canon)?;
                self.subtitles = v;
                Ok(json!(v))
            }
            "debugDisplay" => {
                let raw = coerce_str(value, canon)?;
                let v = DebugDisplayPref::parse(&raw).ok_or_else(|| {
                    format!("invalid debugDisplay '{raw}' (expected Off, Simple, Advanced)")
                })?;
                self.debug_display = v;
                Ok(json!(v.as_str()))
            }
            "debugDisplayBGOpacity" => {
                let v = coerce_i64(value, canon)?.clamp(0, 100) as u8;
                self.debug_display_bg_opacity = v;
                Ok(json!(v))
            }
            "hapticsMode" => {
                let raw = coerce_str(value, canon)?;
                let v = HapticsMode::parse(&raw).ok_or_else(|| {
                    format!("invalid hapticsMode '{raw}' (expected All, Notes Only, None)")
                })?;
                self.haptics_mode = v;
                Ok(json!(v.as_str()))
            }
            "hapticsIntensityMultiplier" => {
                let raw = coerce_f64(value, canon)?;
                if !raw.is_finite() {
                    return Err("hapticsIntensityMultiplier must be finite".to_string());
                }
                let v = (raw as f32).clamp(0.1, 5.0);
                self.haptics_intensity_multiplier = v;
                Ok(json!(v))
            }
            "autoPause" => {
                let v = coerce_bool(value, canon)?;
                self.auto_pause = v;
                Ok(json!(v))
            }
            "autoFullscreen" => {
                let v = coerce_bool(value, canon)?;
                self.auto_fullscreen = v;
                Ok(json!(v))
            }
            "globalOffset" => {
                let v = coerce_i64(value, canon)?.clamp(-500, 500) as i32;
                self.global_offset = v;
                Ok(json!(v))
            }
            "audioVisualOffset" => {
                let v = coerce_i64(value, canon)?.clamp(-500, 500) as i32;
                self.audio_visual_offset = v;
                Ok(json!(v))
            }
            "strumlineBackgroundOpacity" => {
                let v = coerce_i64(value, canon)?.clamp(0, 100) as u8;
                self.strumline_background_opacity = v;
                Ok(json!(v))
            }
            "enabledDiscordRPC" => {
                let v = coerce_bool(value, canon)?;
                self.enabled_discord_rpc = v;
                Ok(json!(v))
            }
            "shouldHideMouse" => {
                let v = coerce_bool(value, canon)?;
                self.screenshot.should_hide_mouse = v;
                Ok(json!(v))
            }
            "fancyPreview" => {
                let v = coerce_bool(value, canon)?;
                self.screenshot.fancy_preview = v;
                Ok(json!(v))
            }
            "previewOnSave" => {
                let v = coerce_bool(value, canon)?;
                self.screenshot.preview_on_save = v;
                Ok(json!(v))
            }
            "ghostTap" => {
                let v = coerce_bool(value, canon)?;
                self.ghost_tap = v;
                Ok(json!(v))
            }
            "lazerScoring" => {
                let v = coerce_bool(value, canon)?;
                self.lazer_scoring = v;
                Ok(json!(v))
            }
            "noShaders" => {
                let v = coerce_bool(value, canon)?;
                self.no_shaders = v;
                Ok(json!(v))
            }
            "subtitleTemplate" => {
                let raw = coerce_str(value, canon)?;
                let parsed = SubtitleTemplate::from_name(&raw).ok_or_else(|| {
                    format!("invalid subtitleTemplate '{raw}' (expected simple, scroll, bounce)")
                })?;
                let normalized = match parsed {
                    SubtitleTemplate::Simple => "simple",
                    SubtitleTemplate::ScrollThreeLine => "scroll",
                    SubtitleTemplate::BounceLetters => "bounce",
                };
                self.subtitle_template = normalized.to_string();
                Ok(json!(normalized))
            }
            "subtitleHighlight" => {
                let raw = coerce_str(value, canon)?;
                let parsed = SubtitleHighlightMode::from_name(&raw).ok_or_else(|| {
                    format!("invalid subtitleHighlight '{raw}' (expected line, word, letter)")
                })?;
                let normalized = match parsed {
                    SubtitleHighlightMode::Word => "word",
                    SubtitleHighlightMode::Letter => "letter",
                    SubtitleHighlightMode::Line => "line",
                };
                self.subtitle_highlight = normalized.to_string();
                Ok(json!(normalized))
            }
            "subtitleIdlePreset" => {
                let v = coerce_i64(value, canon)?.rem_euclid(3) as usize;
                self.subtitle_idle_preset = v;
                Ok(json!(v))
            }
            "scoreHudMode" => {
                let raw = coerce_str(value, canon)?;
                let mode = ScoreHudMode::parse(&raw);
                self.score_hud_mode = mode.as_str().to_string();
                Ok(json!(mode.as_str()))
            }
            _ => Err(format!("unknown preference key '{key}'")),
        }
    }
}

pub const CORE_PREFERENCE_KEYS: &[&str] = &[
    "framerate",
    "unlockedFramerate",
    "vsyncMode",
    "naughtyness",
    "downscroll",
    "flashingLights",
    "zoomCamera",
    "subtitles",
    "debugDisplay",
    "debugDisplayBGOpacity",
    "hapticsMode",
    "hapticsIntensityMultiplier",
    "autoPause",
    "autoFullscreen",
    "globalOffset",
    "audioVisualOffset",
    "strumlineBackgroundOpacity",
    "enabledDiscordRPC",
    "shouldHideMouse",
    "fancyPreview",
    "previewOnSave",
    "ghostTap",
    "lazerScoring",
    "noShaders",
    "subtitleTemplate",
    "subtitleHighlight",
    "subtitleIdlePreset",
    "scoreHudMode",
];

/// Normalizes V-Slice camelCase, snake_case, and dot-notation screenshot preference keys.
pub fn canonical_core_key(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let norm: String = trimmed
        .chars()
        .filter(|c| *c != '_' && *c != '-' && *c != ' ')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match norm.as_str() {
        "framerate" | "fps" => Some("framerate"),
        "unlockedframerate" | "unlockfps" => Some("unlockedFramerate"),
        "vsyncmode" | "vsync" => Some("vsyncMode"),
        "naughtyness" | "naughtiness" => Some("naughtyness"),
        "downscroll" => Some("downscroll"),
        "flashinglights" | "flashing" => Some("flashingLights"),
        "zoomcamera" | "camerazooms" | "camerazoom" => Some("zoomCamera"),
        "subtitles" | "lyrics" => Some("subtitles"),
        "debugdisplay" => Some("debugDisplay"),
        "debugdisplaybgopacity" => Some("debugDisplayBGOpacity"),
        "hapticsmode" | "haptics" => Some("hapticsMode"),
        "hapticsintensitymultiplier" | "hapticsintensity" => Some("hapticsIntensityMultiplier"),
        "autopause" | "pauseonunfocus" => Some("autoPause"),
        "autofullscreen" | "launchinfullscreen" => Some("autoFullscreen"),
        "globaloffset" | "audiooffset" => Some("globalOffset"),
        "audiovisualoffset" => Some("audioVisualOffset"),
        "strumlinebackgroundopacity" | "strumlinebgopacity" => Some("strumlineBackgroundOpacity"),
        "enableddiscordrpc" | "discordrpc" => Some("enabledDiscordRPC"),
        "shouldhidemouse" | "screenshot.shouldhidemouse" | "hidemouse" => Some("shouldHideMouse"),
        "fancypreview" | "screenshot.fancypreview" => Some("fancyPreview"),
        "previewonsave" | "screenshot.previewonsave" => Some("previewOnSave"),
        "ghosttap" | "ghosttapping" => Some("ghostTap"),
        "lazerscoring" | "osulazerscoring" | "lazer" => Some("lazerScoring"),
        "noshaders" => Some("noShaders"),
        "subtitletemplate" | "lyricsstyle" => Some("subtitleTemplate"),
        "subtitlehighlight" | "lyricsfill" => Some("subtitleHighlight"),
        "subtitleidlepreset" | "lyricsgap" => Some("subtitleIdlePreset"),
        "scorehudmode" | "scoreinfo" | "scoredisplay" => Some("scoreHudMode"),
        _ => None,
    }
}

fn coerce_bool(val: &Value, key: &str) -> Result<bool, String> {
    match val {
        Value::Bool(b) => Ok(*b),
        Value::Number(n) => Ok(n.as_f64().unwrap_or(0.0) != 0.0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Ok(true),
            "false" | "0" | "no" | "off" => Ok(false),
            _ => Err(format!("expected boolean for '{key}', got '{s}'")),
        },
        _ => Err(format!("expected boolean for '{key}'")),
    }
}

fn coerce_i64(val: &Value, key: &str) -> Result<i64, String> {
    match val {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f.round() as i64))
            .ok_or_else(|| format!("expected integer for '{key}'")),
        Value::String(s) => s
            .trim()
            .parse::<f64>()
            .map(|f| f.round() as i64)
            .map_err(|_| format!("expected integer for '{key}', got '{s}'")),
        _ => Err(format!("expected integer for '{key}'")),
    }
}

fn coerce_f64(val: &Value, key: &str) -> Result<f64, String> {
    match val {
        Value::Number(n) => n
            .as_f64()
            .ok_or_else(|| format!("expected number for '{key}'")),
        Value::String(s) => s
            .trim()
            .parse::<f64>()
            .map_err(|_| format!("expected number for '{key}', got '{s}'")),
        _ => Err(format!("expected number for '{key}'")),
    }
}

fn coerce_str(val: &Value, key: &str) -> Result<String, String> {
    match val {
        Value::String(s) => Ok(s.clone()),
        Value::Bool(b) => Ok(b.to_string()),
        Value::Number(n) => Ok(n.to_string()),
        _ => Err(format!("expected string for '{key}'")),
    }
}

/// Type & validation constraints for a mod-registered custom preference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ModPrefKind {
    Bool,
    Int {
        min: i64,
        max: i64,
        step: i64,
    },
    Float {
        min: f64,
        max: f64,
        step: f64,
    },
    Percentage {
        min: i64,
        max: i64,
        step: i64,
    },
    Enum {
        options: Vec<String>,
    },
    String,
}

/// Metadata for a custom preference registered by a mod (surfaced in the Options UI & scripting API).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModPrefDef {
    pub mod_id: String,
    pub key: String,
    pub label: String,
    pub description: String,
    pub kind: ModPrefKind,
    pub default_value: Value,
}

impl ModPrefDef {
    pub fn sanitize_value(&self, val: &Value) -> Value {
        match &self.kind {
            ModPrefKind::Bool => json!(coerce_bool(val, &self.key).unwrap_or_else(|_| {
                self.default_value.as_bool().unwrap_or(false)
            })),
            ModPrefKind::Int { min, max, .. } => {
                let (lo, hi) = if min <= max { (*min, *max) } else { (*max, *min) };
                let parsed = coerce_i64(val, &self.key)
                    .unwrap_or_else(|_| self.default_value.as_i64().unwrap_or(lo));
                json!(parsed.clamp(lo, hi))
            }
            ModPrefKind::Percentage { min, max, .. } => {
                let (lo, hi) = if min <= max { (*min, *max) } else { (*max, *min) };
                let parsed = coerce_i64(val, &self.key)
                    .unwrap_or_else(|_| self.default_value.as_i64().unwrap_or(lo));
                json!(parsed.clamp(lo, hi))
            }
            ModPrefKind::Float { min, max, .. } => {
                let (lo, hi) = if min <= max { (*min, *max) } else { (*max, *min) };
                let parsed = coerce_f64(val, &self.key)
                    .ok()
                    .filter(|f| f.is_finite())
                    .unwrap_or_else(|| self.default_value.as_f64().unwrap_or(lo));
                json!(parsed.clamp(lo, hi))
            }
            ModPrefKind::Enum { options } => {
                if options.is_empty() {
                    return val.clone();
                }
                if let Ok(s) = coerce_str(val, &self.key)
                    && let Some(matched) = options.iter().find(|opt| opt.eq_ignore_ascii_case(&s))
                {
                    return json!(matched);
                }
                self.default_value.clone()
            }
            ModPrefKind::String => {
                json!(coerce_str(val, &self.key).unwrap_or_else(|_| {
                    self.default_value.as_str().unwrap_or("").to_string()
                }))
            }
        }
    }

    pub fn format_display(&self, val: &Value) -> String {
        match &self.kind {
            ModPrefKind::Bool => {
                if val.as_bool().unwrap_or(false) {
                    "ON".to_string()
                } else {
                    "OFF".to_string()
                }
            }
            ModPrefKind::Percentage { .. } => {
                format!("{}%", val.as_i64().unwrap_or(0))
            }
            ModPrefKind::Int { .. } => val.as_i64().unwrap_or(0).to_string(),
            ModPrefKind::Float { .. } => format!("{:.2}", val.as_f64().unwrap_or(0.0)),
            ModPrefKind::Enum { .. } | ModPrefKind::String => {
                val.as_str().map(str::to_string).unwrap_or_else(|| val.to_string())
            }
        }
    }
}

#[derive(Debug, Default)]
struct PreferencesInner {
    file_path: Option<PathBuf>,
    saved: PreferencesData,
    session_overrides: BTreeMap<String, Value>,
    mod_session_overrides: BTreeMap<String, BTreeMap<String, Value>>,
    mod_pref_defs: Vec<ModPrefDef>,
    revision: u64,
}

impl PreferencesInner {
    fn effective_data(&self) -> PreferencesData {
        let mut eff = self.saved.clone();
        for (k, v) in &self.session_overrides {
            let _ = eff.set_field(k, v);
        }
        for (mod_id, map) in &self.mod_session_overrides {
            let dst = eff.mod_options.entry(mod_id.clone()).or_default();
            for (k, v) in map {
                dst.insert(k.clone(), v.clone());
            }
        }
        eff.sanitize();
        eff
    }

    fn flush_to_disk(&self) {
        let Some(path) = &self.file_path else {
            return;
        };
        if let Some(parent) = path.parent()
            && let Err(err) = fs::create_dir_all(parent)
        {
            warn!("Failed to create preferences dir '{}': {err}", parent.display());
            return;
        }
        match serde_json::to_string_pretty(&self.saved) {
            Ok(serialized) => {
                if let Err(err) = fs::write(path, serialized) {
                    warn!("Failed to write preferences '{}': {err}", path.display());
                }
            }
            Err(err) => warn!("Failed to serialize preferences: {err}"),
        }
    }

    fn find_mod_def(&self, mod_id: &str, key: &str) -> Option<&ModPrefDef> {
        self.mod_pref_defs
            .iter()
            .find(|d| d.mod_id == mod_id && d.key == key)
    }
}

/// Shared runtime handle to V-Slice + Oxide user preferences, session-only overrides,
/// and mod-defined custom preferences.
#[derive(Resource, Clone, Debug)]
pub struct UserPreferences {
    inner: Arc<RwLock<PreferencesInner>>,
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self::in_memory()
    }
}

fn default_preferences_path() -> PathBuf {
    let assets_dir = resolve_assets_dir();
    let root = assets_dir
        .parent()
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    root.join(PREFERENCES_REL_PATH)
}

fn normalize_mod_ns(mod_id: &str) -> String {
    let trimmed = mod_id.trim();
    if trimmed.is_empty() {
        "global".to_string()
    } else {
        trimmed.to_string()
    }
}

impl UserPreferences {
    /// Creates an isolated in-memory preferences store (does not read or write disk).
    pub fn in_memory() -> Self {
        Self {
            inner: Arc::new(RwLock::new(PreferencesInner {
                file_path: None,
                saved: PreferencesData::default(),
                session_overrides: BTreeMap::new(),
                mod_session_overrides: BTreeMap::new(),
                mod_pref_defs: Vec::new(),
                revision: 1,
            })),
        }
    }

    /// Loads preferences from the default `userdata/preferences.json` path (creating defaults if absent).
    pub fn load_default() -> Self {
        Self::load_from_path(default_preferences_path())
    }

    /// Loads preferences from a specific JSON file path, falling back cleanly to defaults if missing/invalid.
    pub fn load_from_path(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref().to_path_buf();
        let mut saved = match fs::read_to_string(&path) {
            Ok(raw) => match serde_json::from_str::<PreferencesData>(&raw) {
                Ok(parsed) => parsed,
                Err(err) => {
                    warn!(
                        "Failed to parse preferences '{}': {err}; using defaults",
                        path.display()
                    );
                    PreferencesData::default()
                }
            },
            Err(_) => PreferencesData::default(),
        };
        saved.sanitize();
        Self {
            inner: Arc::new(RwLock::new(PreferencesInner {
                file_path: Some(path),
                saved,
                session_overrides: BTreeMap::new(),
                mod_session_overrides: BTreeMap::new(),
                mod_pref_defs: Vec::new(),
                revision: 1,
            })),
        }
    }

    pub fn revision(&self) -> u64 {
        self.inner.read().unwrap_or_else(|e| e.into_inner()).revision
    }

    /// Returns the effective preferences (saved values with session overrides applied).
    pub fn snapshot(&self) -> PreferencesData {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .effective_data()
    }

    /// Returns the persisted user preferences ignoring session-only overrides.
    pub fn saved_snapshot(&self) -> PreferencesData {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .saved
            .clone()
    }

    /// Reads an effective core preference value (session override takes precedence over saved).
    pub fn get(&self, key: &str) -> Option<Value> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let canon = canonical_core_key(key)?;
        if let Some(ov) = guard.session_overrides.get(canon) {
            return Some(ov.clone());
        }
        guard.saved.get_field(canon)
    }

    /// Reads the saved (disk-backed) core preference value ignoring session overrides.
    pub fn get_saved(&self, key: &str) -> Option<Value> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.saved.get_field(key)
    }

    /// Applies a session-only override for a core preference (never persisted to disk).
    pub fn set_override(&self, key: &str, value: Value) -> Result<Value, String> {
        let Some(canon) = canonical_core_key(key) else {
            return Err(format!("unknown preference key '{key}'"));
        };
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let mut probe = guard.effective_data();
        let validated = probe.set_field(canon, &value)?;
        guard.session_overrides.insert(canon.to_string(), validated.clone());
        guard.revision = guard.revision.wrapping_add(1);
        Ok(validated)
    }

    /// Updates a core preference persistently, clears any conflicting session override, and flushes to disk.
    pub fn set_saved(&self, key: &str, value: Value) -> Result<Value, String> {
        let Some(canon) = canonical_core_key(key) else {
            return Err(format!("unknown preference key '{key}'"));
        };
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let validated = guard.saved.set_field(canon, &value)?;
        guard.session_overrides.remove(canon);
        guard.revision = guard.revision.wrapping_add(1);
        guard.flush_to_disk();
        Ok(validated)
    }

    /// Mutates saved preferences directly via a closure, clears session overrides for touched keys, and flushes.
    pub fn update_saved(&self, mutate: impl FnOnce(&mut PreferencesData)) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        mutate(&mut guard.saved);
        guard.saved.sanitize();
        guard.revision = guard.revision.wrapping_add(1);
        guard.flush_to_disk();
    }

    pub fn clear_override(&self, key: &str) -> bool {
        let Some(canon) = canonical_core_key(key) else {
            return false;
        };
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let removed = guard.session_overrides.remove(canon).is_some();
        if removed {
            guard.revision = guard.revision.wrapping_add(1);
        }
        removed
    }

    pub fn clear_all_overrides(&self) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        if !guard.session_overrides.is_empty() || !guard.mod_session_overrides.is_empty() {
            guard.session_overrides.clear();
            guard.mod_session_overrides.clear();
            guard.revision = guard.revision.wrapping_add(1);
        }
    }

    pub fn is_overridden(&self, key: &str) -> bool {
        let Some(canon) = canonical_core_key(key) else {
            return false;
        };
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .session_overrides
            .contains_key(canon)
    }

    pub fn override_keys(&self) -> Vec<String> {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .session_overrides
            .keys()
            .cloned()
            .collect()
    }

    pub fn all_effective_map(&self) -> BTreeMap<String, Value> {
        let eff = self.snapshot();
        let mut out = BTreeMap::new();
        for &key in CORE_PREFERENCE_KEYS {
            if let Some(val) = eff.get_field(key) {
                out.insert(key.to_string(), val);
            }
        }
        out
    }

    /// Registers (or updates) a custom mod preference definition so it is validated, has a default,
    /// and appears in the Options menu.
    pub fn register_mod_pref(&self, mut def: ModPrefDef) {
        def.mod_id = normalize_mod_ns(&def.mod_id);
        def.default_value = def.sanitize_value(&def.default_value);
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = guard
            .mod_pref_defs
            .iter_mut()
            .find(|d| d.mod_id == def.mod_id && d.key == def.key)
        {
            *existing = def;
        } else {
            guard.mod_pref_defs.push(def);
        }
        guard.revision = guard.revision.wrapping_add(1);
    }

    pub fn mod_pref_defs(&self) -> Vec<ModPrefDef> {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .mod_pref_defs
            .clone()
    }

    /// Reads an effective custom mod preference (session override -> saved -> registered default).
    pub fn get_mod_pref(&self, mod_id: &str, key: &str) -> Option<Value> {
        let ns = normalize_mod_ns(mod_id);
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        if let Some(ov) = guard.mod_session_overrides.get(&ns).and_then(|m| m.get(key)) {
            return Some(ov.clone());
        }
        if let Some(saved) = guard.saved.mod_options.get(&ns).and_then(|m| m.get(key)) {
            return Some(saved.clone());
        }
        guard.find_mod_def(&ns, key).map(|d| d.default_value.clone())
    }

    /// Reads the saved custom mod preference ignoring session overrides.
    pub fn get_mod_pref_saved(&self, mod_id: &str, key: &str) -> Option<Value> {
        let ns = normalize_mod_ns(mod_id);
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        if let Some(saved) = guard.saved.mod_options.get(&ns).and_then(|m| m.get(key)) {
            return Some(saved.clone());
        }
        guard.find_mod_def(&ns, key).map(|d| d.default_value.clone())
    }

    /// Sets a session-only override for a custom mod preference (not persisted to disk).
    pub fn set_mod_pref_override(&self, mod_id: &str, key: &str, value: Value) -> Value {
        let ns = normalize_mod_ns(mod_id);
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let sanitized = guard
            .find_mod_def(&ns, key)
            .map_or_else(|| value.clone(), |def| def.sanitize_value(&value));
        guard
            .mod_session_overrides
            .entry(ns)
            .or_default()
            .insert(key.to_string(), sanitized.clone());
        guard.revision = guard.revision.wrapping_add(1);
        sanitized
    }

    /// Sets and persists a custom mod preference under `modOptions[mod_id][key]`.
    pub fn set_mod_pref_saved(&self, mod_id: &str, key: &str, value: Value) -> Value {
        let ns = normalize_mod_ns(mod_id);
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let sanitized = guard
            .find_mod_def(&ns, key)
            .map_or_else(|| value.clone(), |def| def.sanitize_value(&value));
        guard
            .saved
            .mod_options
            .entry(ns.clone())
            .or_default()
            .insert(key.to_string(), sanitized.clone());
        if let Some(ov_map) = guard.mod_session_overrides.get_mut(&ns) {
            ov_map.remove(key);
        }
        guard.revision = guard.revision.wrapping_add(1);
        guard.flush_to_disk();
        sanitized
    }

    pub fn clear_mod_pref_override(&self, mod_id: &str, key: &str) -> bool {
        let ns = normalize_mod_ns(mod_id);
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let removed = guard
            .mod_session_overrides
            .get_mut(&ns)
            .is_some_and(|m| m.remove(key).is_some());
        if removed {
            guard.revision = guard.revision.wrapping_add(1);
        }
        removed
    }

    pub fn is_mod_pref_overridden(&self, mod_id: &str, key: &str) -> bool {
        let ns = normalize_mod_ns(mod_id);
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .mod_session_overrides
            .get(&ns)
            .is_some_and(|m| m.contains_key(key))
    }

    pub fn mod_pref_keys(&self, mod_id: &str) -> Vec<String> {
        let ns = normalize_mod_ns(mod_id);
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let mut keys = BTreeMap::<String, ()>::new();
        for def in &guard.mod_pref_defs {
            if def.mod_id == ns {
                keys.insert(def.key.clone(), ());
            }
        }
        if let Some(map) = guard.saved.mod_options.get(&ns) {
            for k in map.keys() {
                keys.insert(k.clone(), ());
            }
        }
        if let Some(map) = guard.mod_session_overrides.get(&ns) {
            for k in map.keys() {
                keys.insert(k.clone(), ());
            }
        }
        keys.into_keys().collect()
    }

    pub fn all_mod_prefs(&self, mod_id: &str) -> BTreeMap<String, Value> {
        let keys = self.mod_pref_keys(mod_id);
        let mut out = BTreeMap::new();
        for key in keys {
            if let Some(val) = self.get_mod_pref(mod_id, &key) {
                out.insert(key, val);
            }
        }
        out
    }

    /// Steps a registered custom mod preference forward/backward (used by the Options menu UI).
    pub fn step_mod_pref(&self, mod_id: &str, key: &str, dir: i32) {
        let def_opt = {
            let ns = normalize_mod_ns(mod_id);
            self.inner
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .find_mod_def(&ns, key)
                .cloned()
        };
        let Some(def) = def_opt else {
            return;
        };
        let cur = self
            .get_mod_pref(&def.mod_id, &def.key)
            .unwrap_or_else(|| def.default_value.clone());
        let next = match &def.kind {
            ModPrefKind::Bool => json!(!cur.as_bool().unwrap_or(false)),
            ModPrefKind::Int { min, max, step } | ModPrefKind::Percentage { min, max, step } => {
                let s = (*step).max(1);
                let delta = if dir < 0 { -s } else { s };
                let cur_i = cur.as_i64().unwrap_or(*min);
                json!((cur_i + delta).clamp(*min, *max))
            }
            ModPrefKind::Float { min, max, step } => {
                let s = step.abs().max(0.01);
                let delta = if dir < 0 { -s } else { s };
                let cur_f = cur.as_f64().unwrap_or(*min);
                let rounded = ((cur_f + delta) * 100.0).round() / 100.0;
                json!(rounded.clamp(*min, *max))
            }
            ModPrefKind::Enum { options } => {
                if options.is_empty() {
                    cur
                } else {
                    let cur_s = cur.as_str().unwrap_or("");
                    let idx = options
                        .iter()
                        .position(|o| o.eq_ignore_ascii_case(cur_s))
                        .unwrap_or(0);
                    let next_idx = if dir < 0 {
                        (idx + options.len() - 1) % options.len()
                    } else {
                        (idx + 1) % options.len()
                    };
                    json!(options[next_idx])
                }
            }
            ModPrefKind::String => cur,
        };
        self.set_mod_pref_saved(&def.mod_id, &def.key, next);
    }

    pub fn flush(&self) {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .flush_to_disk();
    }
}
