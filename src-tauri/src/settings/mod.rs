//! Persistent user settings (JSON in the app config dir). Unknown/missing fields fall back to defaults.
use chord_engine::{Accidentals, Key, SpellOptions};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub last_device: Option<String>,
    /// 0 = all channels, 1..=16 = one channel
    pub channel: u8,
    pub sustain_counts: bool,
    pub settle_ms: u32,
    pub accidentals: Accidentals,
    /// e.g. "Db", "F#m"; None = no key
    pub key: Option<String>,
    /// 88 | 61 | 49
    pub keyboard_keys: u8,
    /// "dark" | "light"
    pub theme: String,
    pub font_scale: f32,
    pub history_len: u8,
    /// "theme" | "green" | "transparent"
    pub background: String,
    pub always_on_top: bool,
    pub compact: bool,
    pub show_alternatives: bool,
    pub audio_enabled: bool,
    /// cpal device id; None = system default output
    pub audio_device: Option<String>,
    pub audio_buffer: u32,
    pub master_volume: f32,
    /// Extra folders searched for .vst3 plugins
    pub vst_scan_dirs: Vec<String>,
    /// Selected instrument: module path + class id
    pub vst_path: Option<String>,
    pub vst_cid: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: 1,
            last_device: None,
            channel: 0,
            sustain_counts: true,
            settle_ms: 30,
            accidentals: Accidentals::Auto,
            key: None,
            keyboard_keys: 88,
            theme: "dark".into(),
            font_scale: 1.0,
            history_len: 12,
            background: "theme".into(),
            always_on_top: false,
            compact: false,
            show_alternatives: true,
            audio_enabled: false,
            audio_device: None,
            audio_buffer: 256,
            master_volume: 0.8,
            vst_scan_dirs: Vec::new(),
            vst_path: None,
            vst_cid: None,
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<Settings>(&s).ok())
            .map(Settings::sanitized)
            .unwrap_or_default()
    }

    /// Clamp values so a hand-edited config can't break the app.
    pub fn sanitized(mut self) -> Settings {
        self.channel = self.channel.min(16);
        self.settle_ms = self.settle_ms.min(200);
        if ![88, 61, 49].contains(&self.keyboard_keys) {
            self.keyboard_keys = 88;
        }
        self.font_scale = self.font_scale.clamp(0.5, 3.0);
        self.history_len = self.history_len.clamp(8, 16);
        if ![64, 128, 256, 512, 1024].contains(&self.audio_buffer) {
            self.audio_buffer = 256;
        }
        self.master_volume = self.master_volume.clamp(0.0, 1.0);
        if !["dark", "light"].contains(&self.theme.as_str()) {
            self.theme = "dark".into();
        }
        if !["theme", "green", "transparent"].contains(&self.background.as_str()) {
            self.background = "theme".into();
        }
        if self.key.as_deref().map_or(false, |k| Key::parse(k).is_none()) {
            self.key = None;
        }
        self
    }

    /// Atomic write (temp file + rename).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap())?;
        std::fs::rename(tmp, path)
    }

    pub fn audio_cfg(&self) -> crate::audio::AudioCfg {
        crate::audio::AudioCfg {
            enabled: self.audio_enabled,
            device: self.audio_device.clone(),
            buffer: self.audio_buffer,
            volume: self.master_volume,
            instrument: self.vst_path.clone().zip(self.vst_cid.clone()),
        }
    }

    pub fn spell_options(&self) -> SpellOptions {
        SpellOptions { accidentals: self.accidentals, key: self.key.as_deref().and_then(Key::parse) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_defaults() {
        let dir = std::env::temp_dir().join(format!("chordlive-test-{}", std::process::id()));
        let p = dir.join("settings.json");
        assert_eq!(Settings::load(&p), Settings::default()); // missing file
        let mut s = Settings::default();
        s.theme = "light".into();
        s.channel = 5;
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
        std::fs::write(&p, "{ not json").unwrap();
        assert_eq!(Settings::load(&p), Settings::default()); // corrupt file
        std::fs::write(&p, r#"{"channel": 99, "keyboard_keys": 5, "key": "H", "theme": "light"}"#).unwrap();
        let l = Settings::load(&p);
        assert_eq!((l.channel, l.keyboard_keys, l.key.clone(), l.theme.as_str()), (16, 88, None, "light"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
