use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Record,
    Replay,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub mode: Mode,
    /// Value for `-w`: screen | focused | portal | <monitor name>
    pub source: String,
    pub fps: u32,
    pub codec: String,
    pub container: String,
    /// auto | qp | vbr | cbr
    pub bitrate_mode: String,
    /// medium | high | very_high | ultra (qp/vbr)
    pub quality: String,
    /// kbps, used for cbr
    pub bitrate_kbps: u32,
    /// Audio device ids
    pub audio: Vec<String>,
    pub audio_codec: String,
    /// System sound and microphones in separate tracks
    pub separate_tracks: bool,
    /// kbps, 0 = recorder default
    pub audio_kbps: u32,
    pub cursor: bool,
    pub replay_secs: u32,
    /// ram | disk
    pub replay_storage: String,
    pub output_dir: String,
    pub extra_args: String,
    /// Widget look: colors as #rrggbb, opacity of the background 0.2..1.0
    pub ui_bg: String,
    pub ui_fg: String,
    pub ui_btn: String,
    pub ui_opacity: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: Mode::Record,
            source: "screen".into(),
            fps: 60,
            codec: "auto".into(),
            container: "mp4".into(),
            bitrate_mode: "auto".into(),
            quality: "very_high".into(),
            bitrate_kbps: 20000,
            audio: vec!["default_output".into()],
            audio_codec: "opus".into(),
            separate_tracks: false,
            audio_kbps: 0,
            cursor: true,
            replay_secs: 60,
            replay_storage: "ram".into(),
            output_dir: "~/Videos".into(),
            extra_args: String::new(),
            ui_bg: "#1e1e22".into(),
            ui_fg: "#e6e6ea".into(),
            ui_btn: "#3a3a44".into(),
            ui_opacity: 0.95,
        }
    }
}

/// Playback devices (their monitors) as opposed to microphones.
pub fn is_output(id: &str) -> bool {
    id == "default_output" || id.ends_with(".monitor")
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into())
}

impl Config {
    pub fn path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".config"));
        base.join("gsr-gui").join("config.toml")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let p = Self::path();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(p, toml::to_string_pretty(self).unwrap_or_default())
    }

    pub fn output_path(&self) -> PathBuf {
        match self.output_dir.strip_prefix('~') {
            Some(rest) => home().join(rest.trim_start_matches('/')),
            None => PathBuf::from(&self.output_dir),
        }
    }

    /// Arguments for gpu-screen-recorder.
    pub fn build_args(&self, stamp: &str) -> Vec<String> {
        let mut a: Vec<String> = Vec::new();
        let mut push = |k: &str, v: String| {
            a.push(k.into());
            a.push(v);
        };
        push("-w", self.source.clone());
        push("-f", self.fps.to_string());
        push("-c", self.container.clone());
        if self.codec != "auto" {
            push("-k", self.codec.clone());
        }
        // Replay buffer works best with CBR (bounded RAM use).
        let bm = match (self.bitrate_mode.as_str(), self.mode) {
            ("auto", Mode::Replay) => "cbr",
            (m, _) => m,
        };
        if bm != "auto" {
            push("-bm", bm.into());
        }
        if bm == "cbr" {
            push("-q", self.bitrate_kbps.to_string());
        } else {
            push("-q", self.quality.clone());
        }
        if !self.audio.is_empty() {
            if self.separate_tracks {
                let (out, input): (Vec<_>, Vec<_>) = self.audio.iter().cloned().partition(|d| is_output(d));
                for track in [out, input].into_iter().filter(|t| !t.is_empty()) {
                    push("-a", track.join("|"));
                }
            } else {
                push("-a", self.audio.join("|"));
            }
            push("-ac", self.audio_codec.clone());
            if self.audio_kbps > 0 {
                push("-ab", self.audio_kbps.to_string());
            }
        }
        push("-cursor", if self.cursor { "yes" } else { "no" }.into());
        if self.mode == Mode::Replay {
            push("-r", self.replay_secs.to_string());
            push("-replay-storage", self.replay_storage.clone());
        }
        let out = match self.mode {
            Mode::Replay => self.output_path(),
            Mode::Record => self.output_path().join(format!("Video_{stamp}.{}", self.container)),
        };
        push("-o", out.to_string_lossy().into_owned());
        a.extend(self.extra_args.split_whitespace().map(String::from));
        a
    }
}
