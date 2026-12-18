//! gsr-daemon: lean resident process. Owns global shortcuts (XDG portal),
//! the tray indicator and the gpu-screen-recorder child. Idle cost: ~0 CPU.
mod portal;
mod tray;

use gsr_core::{
    config::{Config, Mode},
    ipc,
};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;
use tokio::process::Command;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Idle,
    Recording,
    Replay,
}

pub enum Cmd {
    Toggle,
    Save,
    Settings,
    SettingsClosed,
    Exited { ok: bool, file: Option<String>, err: Option<String>, mode: Mode },
    Quit,
}

pub type Tx = UnboundedSender<Cmd>;

pub fn notify(title: &str, body: &str) {
    let _ = std::process::Command::new("notify-send")
        .args(["-a", "GPU Screen Recorder", "-i", "media-record", title, body])
        .stdin(Stdio::null())
        .spawn()
        .map(|mut c| std::thread::spawn(move || c.wait()));
}

fn sibling(name: &str) -> std::path::PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
        .filter(|p| p.exists())
        .unwrap_or_else(|| name.into())
}

fn stamp() -> String {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        let mut buf = [0u8; 32];
        let n = libc::strftime(buf.as_mut_ptr() as *mut _, buf.len(), c"%Y-%m-%d_%H-%M-%S".as_ptr(), &tm);
        String::from_utf8_lossy(&buf[..n]).into_owned()
    }
}

fn start_recorder(tx: Tx) -> Option<(i32, Mode)> {
    let cfg = Config::load();
    let _ = std::fs::create_dir_all(cfg.output_path());
    let mode = cfg.mode;
    let mut child = match Command::new("gpu-screen-recorder")
        .args(cfg.build_args(&stamp()))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            notify("Cannot start gpu-screen-recorder", &e.to_string());
            return None;
        }
    };
    let pid = child.id()? as i32;
    let out = child.stdout.take()?;
    let err = child.stderr.take()?;
    let last_file = Arc::new(Mutex::new(None::<String>));
    let last_err = Arc::new(Mutex::new(None::<String>));

    let lf = last_file.clone();
    let t_out = tokio::spawn(async move {
        let mut lines = BufReader::new(out).lines();
        while let Ok(Some(l)) = lines.next_line().await {
            if !l.trim().is_empty() {
                if mode == Mode::Replay {
                    notify("Replay saved", &l);
                }
                *lf.lock().unwrap() = Some(l);
            }
        }
    });
    let le = last_err.clone();
    let t_err = tokio::spawn(async move {
        let mut lines = BufReader::new(err).lines();
        while let Ok(Some(l)) = lines.next_line().await {
            if !l.trim().is_empty() {
                *le.lock().unwrap() = Some(l);
            }
        }
    });
    tokio::spawn(async move {
        let ok = child.wait().await.map(|s| s.success()).unwrap_or(false);
        let _ = tokio::join!(t_out, t_err);
        let file = last_file.lock().unwrap().clone();
        let err = last_err.lock().unwrap().clone();
        let _ = tx.send(Cmd::Exited { ok, file, err, mode });
    });
    Some((pid, mode))
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    if ipc::send("status").is_ok() {
        eprintln!("gsr-daemon: already running");
        return;
    }
    let sock = ipc::socket_path();
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).expect("bind socket");

    let (tx, mut rx) = unbounded_channel::<Cmd>();
    // (state, recording since, recorder pid)
    let shared = Arc::new(Mutex::new((State::Idle, std::time::Instant::now(), 0i32)));

    // Tray indicator (shown only while recording)
    let tray = tray::new(tx.clone());

    // Global shortcuts via portal (optional)
    tokio::spawn(portal::run(tx.clone()));

    // Termination signals
    {
        let tx = tx.clone();
        tokio::spawn(async move {
            use tokio::signal::unix::{signal, SignalKind};
            let mut term = signal(SignalKind::terminate()).unwrap();
            let mut int = signal(SignalKind::interrupt()).unwrap();
            tokio::select! { _ = term.recv() => {}, _ = int.recv() => {} }
            let _ = tx.send(Cmd::Quit);
        });
    }

    // CLI socket
    {
        let tx = tx.clone();
        let shared = shared.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else { continue };
                let mut buf = String::new();
                let _ = (&mut s).take(64).read_to_string(&mut buf).await;
                let status;
                let reply = match buf.trim() {
                    "toggle" => { let _ = tx.send(Cmd::Toggle); "ok" }
                    "save" => { let _ = tx.send(Cmd::Save); "ok" }
                    "settings" => { let _ = tx.send(Cmd::Settings); "ok" }
                    "quit" => { let _ = tx.send(Cmd::Quit); "ok" }
                    // "<state> <elapsed secs> <recorder pid>"
                    "status" => {
                        let (st, since, pid) = *shared.lock().unwrap();
                        status = match st {
                            State::Idle => "idle 0 0".to_string(),
                            State::Recording => format!("recording {} {pid}", since.elapsed().as_secs()),
                            State::Replay => format!("replay {} {pid}", since.elapsed().as_secs()),
                        };
                        &status
                    }
                    _ => "error: unknown command",
                };
                let _ = s.write_all(format!("{reply}\n").as_bytes()).await;
            }
        });
    }

    let mut rec: Option<(i32, Mode)> = None;
    let mut settings_pid: Option<i32> = None;
    let mut quitting = false;

    let set_state = |st: State, pid: i32| {
        *shared.lock().unwrap() = (st, std::time::Instant::now(), pid);
        tray.update(st)
    };

    while let Some(cmd) = rx.recv().await {
        match cmd {
            Cmd::Toggle => match rec {
                None => {
                    rec = start_recorder(tx.clone());
                    if let Some((pid, m)) = rec {
                        set_state(if m == Mode::Replay { State::Replay } else { State::Recording }, pid).await;
                        notify(
                            if m == Mode::Replay { "Replay buffer on" } else { "Recording started" },
                            "",
                        );
                    }
                }
                Some((pid, _)) => unsafe {
                    libc::kill(pid, libc::SIGINT);
                },
            },
            Cmd::Save => match rec {
                Some((pid, Mode::Replay)) => unsafe {
                    libc::kill(pid, libc::SIGUSR1);
                },
                Some(_) => notify("Not in replay mode", "Switch mode in settings (Alt+Z)"),
                None => notify("Replay buffer is not running", "Start it first (Alt+F9)"),
            },
            Cmd::Settings => match settings_pid {
                Some(pid) => unsafe {
                    libc::kill(pid, libc::SIGTERM);
                },
                None => {
                    if let Ok(mut c) = Command::new(sibling("gsr-settings")).spawn() {
                        settings_pid = c.id().map(|p| p as i32);
                        let tx = tx.clone();
                        tokio::spawn(async move {
                            let _ = c.wait().await;
                            let _ = tx.send(Cmd::SettingsClosed);
                        });
                    }
                }
            },
            Cmd::SettingsClosed => settings_pid = None,
            Cmd::Exited { ok, file, err, mode } => {
                rec = None;
                set_state(State::Idle, 0).await;
                if ok {
                    if mode == Mode::Record {
                        notify("Recording saved", file.as_deref().unwrap_or(""));
                    }
                } else {
                    notify("Recorder stopped with error", err.as_deref().unwrap_or("see logs"));
                }
                if quitting {
                    break;
                }
            }
            Cmd::Quit => {
                match rec {
                    Some((pid, _)) => {
                        quitting = true;
                        unsafe { libc::kill(pid, libc::SIGINT) };
                    }
                    None => break,
                }
            }
        }
    }
    let _ = std::fs::remove_file(&sock);
}
