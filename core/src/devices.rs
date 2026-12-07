use std::process::Command;

/// (id, description) pairs from a `gpu-screen-recorder --list-*` call.
fn list(flag: &str) -> Vec<(String, String)> {
    let Ok(out) = Command::new("gpu-screen-recorder").arg(flag).output() else {
        return vec![];
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.split_once('|'))
        .map(|(a, b)| (a.trim().to_string(), b.trim().to_string()))
        .collect()
}

pub fn monitors() -> Vec<(String, String)> {
    list("--list-monitors")
}

pub fn audio_devices() -> Vec<(String, String)> {
    list("--list-audio-devices")
}
