use std::process::{Command, Stdio};
use std::time::Duration;

const USAGE: &str = "usage: gsr-ctl <toggle|save|settings|status|quit>";

fn main() {
    let cmd = match std::env::args().nth(1).as_deref() {
        Some(c @ ("toggle" | "save" | "settings" | "status" | "quit")) => c.to_string(),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    if let Ok(r) = gsr_core::ipc::send(&cmd) {
        print!("{r}");
        return;
    }
    // Daemon not running.
    if cmd == "quit" || cmd == "status" {
        println!("stopped");
        return;
    }
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("gsr-daemon")))
        .unwrap_or_else(|| "gsr-daemon".into());
    let _ = Command::new(exe)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(100));
        if let Ok(r) = gsr_core::ipc::send(&cmd) {
            print!("{r}");
            return;
        }
    }
    eprintln!("gsr-ctl: could not reach daemon");
    std::process::exit(1);
}
