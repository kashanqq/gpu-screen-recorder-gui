use crate::{Cmd, State, Tx};
use ksni::{menu::StandardItem, Icon, MenuItem, TrayMethods};

pub struct GsrTray {
    tx: Tx,
    state: State,
}

fn dot(rgb: [u8; 3]) -> Icon {
    const N: i32 = 32;
    let mut data = Vec::with_capacity((N * N * 4) as usize);
    let c = (N as f32 - 1.0) / 2.0;
    let r = 12.0f32;
    for y in 0..N {
        for x in 0..N {
            let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt();
            let a = (r + 0.5 - d).clamp(0.0, 1.0);
            data.extend_from_slice(&[(a * 255.0) as u8, rgb[0], rgb[1], rgb[2]]);
        }
    }
    Icon { width: N, height: N, data }
}

impl ksni::Tray for GsrTray {
    fn id(&self) -> String {
        "gsr-gui".into()
    }
    fn title(&self) -> String {
        match self.state {
            State::Idle => "GPU Screen Recorder",
            State::Recording => "GPU Screen Recorder - recording",
            State::Replay => "GPU Screen Recorder - replay buffer",
        }
        .into()
    }
    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![dot(match self.state {
            State::Idle => [0x8a, 0x8a, 0x8a],
            State::Recording => [0xe5, 0x39, 0x35],
            State::Replay => [0xfb, 0x8c, 0x00],
        })]
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.tx.send(Cmd::Settings);
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |label: &str, f: fn() -> Cmd| -> MenuItem<Self> {
            StandardItem {
                label: label.into(),
                activate: Box::new(move |t: &mut Self| {
                    let _ = t.tx.send(f());
                }),
                ..Default::default()
            }
            .into()
        };
        vec![
            item(if self.state == State::Idle { "Start" } else { "Stop" }, || Cmd::Toggle),
            item("Save replay", || Cmd::Save),
            item("Settings…", || Cmd::Settings),
            MenuItem::Separator,
            item("Quit", || Cmd::Quit),
        ]
    }
}

pub struct TrayHandle(Option<ksni::Handle<GsrTray>>);

impl TrayHandle {
    pub async fn update(&self, st: State) {
        if let Some(h) = &self.0 {
            h.update(|t| t.state = st).await;
        }
    }
}

pub async fn spawn(tx: Tx) -> TrayHandle {
    match (GsrTray { tx, state: State::Idle }).spawn().await {
        Ok(h) => TrayHandle(Some(h)),
        Err(e) => {
            eprintln!("gsr-daemon: tray unavailable: {e}");
            TrayHandle(None)
        }
    }
}
