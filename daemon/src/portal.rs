use crate::{Cmd, Tx};
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use futures_util::StreamExt;

/// Must match the installed `<APP_ID>.desktop` file.
pub const APP_ID: &str = "io.github.kashanqq.GsrGui";

async fn try_run(tx: Tx) -> Result<(), ashpd::Error> {
    // Outside Flatpak the portal needs an explicit app id (KDE refuses without one).
    if let Ok(id) = ashpd::AppID::try_from(APP_ID) {
        if let Err(e) = ashpd::register_host_app(id).await {
            eprintln!("gsr-daemon: cannot register app id: {e}");
        }
    }
    let gs = GlobalShortcuts::new().await?;
    let session = gs.create_session(Default::default()).await?;
    let mut activated = gs.receive_activated().await?;
    gs.bind_shortcuts(
        &session,
        &[
            NewShortcut::new("toggle", "Start/stop recording").preferred_trigger("ALT+F9"),
            NewShortcut::new("save", "Save replay buffer").preferred_trigger("ALT+F10"),
            NewShortcut::new("settings", "Open settings").preferred_trigger("ALT+z"),
        ],
        None,
        Default::default(),
    )
    .await?
    .response()?;
    while let Some(a) = activated.next().await {
        let _ = tx.send(match a.shortcut_id() {
            "toggle" => Cmd::Toggle,
            "save" => Cmd::Save,
            "settings" => Cmd::Settings,
            _ => continue,
        });
    }
    Ok(())
}

pub async fn run(tx: Tx) {
    if let Err(e) = try_run(tx).await {
        eprintln!("gsr-daemon: global shortcuts portal unavailable ({e}); bind keys to `gsr-ctl` instead");
    }
}
