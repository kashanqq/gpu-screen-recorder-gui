//! GPU cost of the recorder process. Queried only while the widget is open
//! and something is being recorded, so an idle dGPU is never woken up.
use std::process::Command;

/// One line for the bar, e.g. "NVENC 11% · 3D 0% · 148 MB".
pub fn usage(pid: i32) -> Option<String> {
    nvidia(pid).or_else(|| fdinfo(pid))
}

fn nvidia(pid: i32) -> Option<String> {
    let out = Command::new("nvidia-smi").args(["pmon", "-c", "1", "-s", "um"]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    // gpu pid type sm mem enc dec jpg ofa fb ccpm command
    let cols: Vec<&str> = text
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .find(|c| c.get(1).and_then(|p| p.parse::<i32>().ok()) == Some(pid))?;
    let n = |i: usize| cols.get(i).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    Some(format!("NVENC {}% · 3D {}% · {} MB", n(5), n(3), n(9)))
}

/// AMD/Intel: video memory from DRM fdinfo.
fn fdinfo(pid: i32) -> Option<String> {
    let mut kib = 0u64;
    let mut seen = std::collections::HashSet::new();
    for e in std::fs::read_dir(format!("/proc/{pid}/fdinfo")).ok()?.flatten() {
        let Ok(s) = std::fs::read_to_string(e.path()) else { continue };
        let get = |k: &str| s.lines().find_map(|l| l.strip_prefix(k)).map(str::trim);
        let Some(id) = get("drm-client-id:") else { continue };
        if seen.insert(id.to_string()) {
            kib += get("drm-memory-vram:")
                .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
                .unwrap_or(0);
        }
    }
    (kib > 0).then(|| format!("VRAM {} MB", kib / 1024))
}
