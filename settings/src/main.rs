//! gsr-settings: thin top bar with expandable sections. Lives only while open.
mod gpu;

use gsr_core::{
    config::{is_output, Config, Mode},
    devices, ipc,
};
use gtk4::{self as gtk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::{cell::Cell, rc::Rc, time::Duration};

const CSS: &str = "
window.gsr { background: transparent; }
.card { background: @window_bg_color; border-radius: 14px; padding: 5px 8px; margin: 0 14px 18px 14px;
        border: 1px solid alpha(currentColor, 0.15); box-shadow: 0 6px 20px rgba(0,0,0,.45); font-size: 9.5pt; }
.panel { border-top: 1px solid alpha(currentColor, 0.12); padding: 8px 4px 4px 4px; margin-top: 5px; }
.rowlabel { opacity: .65; font-size: 8.5pt; }
.bar button { padding: 3px 8px; min-height: 24px; }
.rec { color: #e53935; }
.replay { color: #fb8c00; }
";

const MODES: [&str; 2] = ["record", "replay"];
const CODECS: [&str; 9] = ["auto", "h264", "hevc", "av1", "vp8", "vp9", "hevc_10bit", "av1_10bit", "hevc_hdr"];
const CONTAINERS: [&str; 3] = ["mp4", "mkv", "webm"];
const BMODES: [&str; 4] = ["auto", "qp", "vbr", "cbr"];
const QUAL: [&str; 4] = ["medium", "high", "very_high", "ultra"];
const ACODECS: [&str; 3] = ["opus", "aac", "flac"];
const STORAGE: [&str; 2] = ["ram", "disk"];
const ABITRATES: [&str; 6] = ["auto", "96", "128", "160", "192", "320"];


fn dropdown(items: &[&str], current: &str) -> gtk::DropDown {
    let dd = gtk::DropDown::from_strings(items);
    dd.set_selected(items.iter().position(|i| *i == current).unwrap_or(0) as u32);
    dd
}

fn picked<'a>(dd: &gtk::DropDown, items: &[&'a str]) -> &'a str {
    items[(dd.selected() as usize).min(items.len() - 1)]
}

fn spin(min: f64, max: f64, step: f64, v: u32) -> gtk::SpinButton {
    let s = gtk::SpinButton::with_range(min, max, step);
    s.set_value(v as f64);
    s
}

/// Compact cell: small caption above the control.
fn field(grid: &gtk::Grid, col: i32, row: i32, span: i32, label: &str, w: &impl IsA<gtk::Widget>) -> gtk::Box {
    let l = gtk::Label::builder().label(label).xalign(0.0).css_classes(["rowlabel"]).build();
    let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).build();
    b.append(&l);
    b.append(w);
    grid.attach(&b, col, row, span, 1);
    b
}

fn panel() -> gtk::Grid {
    gtk::Grid::builder()
        .row_spacing(8)
        .column_spacing(10)
        .column_homogeneous(true)
        .css_classes(["panel"])
        .build()
}

/// Bar button: icon + current value.
fn section(icon: &str, tip: &str) -> (gtk::ToggleButton, gtk::Label) {
    let label = gtk::Label::new(None);
    let b = gtk::Box::builder().spacing(5).build();
    b.append(&gtk::Image::from_icon_name(icon));
    b.append(&label);
    let t = gtk::ToggleButton::builder().child(&b).tooltip_text(tip).css_classes(["flat"]).build();
    (t, label)
}

fn build(app: &gtk::Application) {
    let cfg = Config::load();
    let monitors = devices::monitors();
    let audio = devices::audio_devices();

    let win = gtk::ApplicationWindow::builder()
        .application(app)
        .css_classes(["gsr"])
        .title("GPU Screen Recorder")
        .build();
    if gtk4_layer_shell::is_supported() {
        win.init_layer_shell();
        win.set_layer(Layer::Overlay);
        win.set_anchor(Edge::Top, true);
        win.set_margin(Edge::Top, 6);
        win.set_keyboard_mode(KeyboardMode::OnDemand);
        win.set_namespace(Some("gsr-settings"));
    }

    // ---- controls ----
    let mut sources: Vec<(String, String)> = vec![
        ("screen".into(), "All screens".into()),
        ("focused".into(), "Focused window".into()),
        ("portal".into(), "Portal".into()),
    ];
    sources.extend(monitors.iter().map(|(n, r)| (n.clone(), format!("{n} ({r})"))));
    let src_labels: Vec<&str> = sources.iter().map(|s| s.1.as_str()).collect();
    let src = gtk::DropDown::from_strings(&src_labels);
    src.set_selected(sources.iter().position(|s| s.0 == cfg.source).unwrap_or(0) as u32);

    let mode = dropdown(&MODES, if cfg.mode == Mode::Replay { "replay" } else { "record" });
    let fps = spin(1.0, 240.0, 1.0, cfg.fps);
    let codec = dropdown(&CODECS, &cfg.codec);
    let container = dropdown(&CONTAINERS, &cfg.container);
    let bmode = dropdown(&BMODES, &cfg.bitrate_mode);
    let qual = dropdown(&QUAL, &cfg.quality);
    let kbps = spin(500.0, 200_000.0, 500.0, cfg.bitrate_kbps);
    let acodec = dropdown(&ACODECS, &cfg.audio_codec);
    let abitrate = dropdown(&ABITRATES, &cfg.audio_kbps.to_string());
    let split = gtk::CheckButton::builder()
        .label("Separate tracks")
        .tooltip_text("System sound and microphone as two audio tracks")
        .active(cfg.separate_tracks)
        .build();
    let cursor = gtk::Switch::builder().active(cfg.cursor).halign(gtk::Align::Start).valign(gtk::Align::Center).build();
    let rsecs = spin(5.0, 1200.0, 5.0, cfg.replay_secs);
    let rstore = dropdown(&STORAGE, &cfg.replay_storage);
    let outdir = gtk::Entry::builder().text(&cfg.output_dir).hexpand(true).build();
    let browse = gtk::Button::from_icon_name("folder-open-symbolic");
    let extra = gtk::Entry::builder().text(&cfg.extra_args).placeholder_text("e.g. -tune quality").build();

    let out_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let in_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let checks: Vec<(String, gtk::CheckButton)> = audio
        .iter()
        .map(|(id, desc)| {
            let text = desc.strip_prefix("Monitor of ").unwrap_or(desc);
            let label = gtk::Label::builder()
                .label(text)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .max_width_chars(24)
                .xalign(0.0)
                .build();
            let c = gtk::CheckButton::builder().child(&label).tooltip_text(desc).build();
            c.set_active(cfg.audio.contains(id));
            if is_output(id) { &out_box } else { &in_box }.append(&c);
            (id.clone(), c)
        })
        .collect();
    let scrolled = |b: &gtk::Box| {
        gtk::ScrolledWindow::builder()
            .child(b)
            .propagate_natural_height(true)
            .max_content_height(160)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build()
    };
    let out_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    out_row.append(&outdir);
    out_row.append(&browse);

    // ---- detail panels ----
    let p_mode = panel();
    field(&p_mode, 0, 0, 1, "Mode", &mode);
    let rsecs_f = field(&p_mode, 1, 0, 1, "Replay length, s", &rsecs);
    let rstore_f = field(&p_mode, 2, 0, 1, "Replay storage", &rstore);
    let p_src = panel();
    field(&p_src, 0, 0, 2, "Source", &src);
    field(&p_src, 2, 0, 1, "Show cursor", &cursor);
    let p_video = panel();
    field(&p_video, 0, 0, 1, "FPS", &fps);
    field(&p_video, 1, 0, 1, "Video codec", &codec);
    field(&p_video, 2, 0, 1, "Container", &container);
    field(&p_video, 0, 1, 1, "Bitrate mode", &bmode);
    let qual_f = field(&p_video, 1, 1, 1, "Quality", &qual);
    field(&p_video, 2, 1, 1, "Bitrate, kbps (CBR only)", &kbps);
    let p_audio = panel();
    field(&p_audio, 0, 0, 1, "Output (what you hear)", &scrolled(&out_box)).set_valign(gtk::Align::Start);
    field(&p_audio, 1, 0, 1, "Input (microphones)", &scrolled(&in_box)).set_valign(gtk::Align::Start);
    let enc = gtk::Box::new(gtk::Orientation::Vertical, 2);
    enc.append(&acodec);
    enc.append(&gtk::Label::builder().label("Audio bitrate, kbps").xalign(0.0).css_classes(["rowlabel"]).build());
    enc.append(&abitrate);
    enc.append(&split);
    field(&p_audio, 2, 0, 1, "Audio codec", &enc).set_valign(gtk::Align::Start);
    let p_out = panel();
    field(&p_out, 0, 0, 3, "Output folder", &out_row);
    field(&p_out, 0, 1, 3, "Extra arguments", &extra);

    // ---- bar ----
    let rec_icon = gtk::Image::from_icon_name("media-record-symbolic");
    let rec_label = gtk::Label::new(Some("Ready"));
    let rec_box = gtk::Box::builder().spacing(5).build();
    rec_box.append(&rec_icon);
    rec_box.append(&rec_label);
    let rec_btn = gtk::Button::builder().child(&rec_box).tooltip_text("Start / stop (Alt+F9)").css_classes(["flat"]).build();
    let save_btn = gtk::Button::builder()
        .icon_name("document-save-symbolic")
        .tooltip_text("Save replay (Alt+F10)")
        .css_classes(["flat"])
        .visible(false)
        .build();
    let gpu_label = gtk::Label::builder().label("GPU 0%").css_classes(["rowlabel"]).margin_start(6).margin_end(6).build();

    let (t_mode, l_mode) = section("media-playlist-repeat-symbolic", "Mode");
    let (t_src, l_src) = section("video-display-symbolic", "Source");
    let (t_video, l_video) = section("camera-video-symbolic", "Video");
    let (t_audio, l_audio) = section("audio-volume-high-symbolic", "Audio");
    let (t_out, l_out) = section("folder-symbolic", "Output");
    let close = gtk::Button::builder().icon_name("window-close-symbolic").css_classes(["flat"]).build();

    let bar = gtk::Box::builder().spacing(2).css_classes(["bar"]).build();
    bar.append(&rec_btn);
    bar.append(&save_btn);
    bar.append(&gpu_label);
    bar.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    for t in [&t_mode, &t_src, &t_video, &t_audio, &t_out] {
        bar.append(t);
    }
    bar.append(&close);

    let stack = gtk::Stack::builder().vhomogeneous(false).hhomogeneous(true).visible(false).build();
    let sections = [(t_mode, p_mode), (t_src, p_src), (t_video, p_video), (t_audio, p_audio), (t_out, p_out)];
    for (_, p) in &sections {
        stack.add_child(p);
    }
    for (t, p) in &sections {
        let (stack, p, win) = (stack.clone(), p.clone(), win.clone());
        let all: Vec<gtk::ToggleButton> = sections.iter().map(|s| s.0.clone()).collect();
        t.connect_toggled(move |t| {
            if t.is_active() {
                stack.set_visible_child(&p);
                stack.set_visible(true);
                all.iter().filter(|b| *b != t).for_each(|b| b.set_active(false));
            } else if all.iter().all(|b| !b.is_active()) {
                stack.set_visible(false);
            }
            // Let the layer surface shrink back to its content.
            win.set_default_size(1, 1);
        });
    }

    let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["card"]).build();
    card.append(&bar);
    card.append(&stack);
    win.set_child(Some(&card));

    // ---- autosave + bar summaries ----
    let update: Rc<dyn Fn(bool)> = {
        let (mode, src, fps, codec, container, bmode, qual, kbps, acodec, cursor, rsecs, rstore, outdir, extra) = (
            mode.clone(), src.clone(), fps.clone(), codec.clone(), container.clone(), bmode.clone(), qual.clone(),
            kbps.clone(), acodec.clone(), cursor.clone(), rsecs.clone(), rstore.clone(), outdir.clone(), extra.clone(),
        );
        let abitrate = abitrate.clone();
        let split = split.clone();
        let checks = checks.clone();
        Rc::new(move |write: bool| {
            let c = Config {
                mode: if picked(&mode, &MODES) == "replay" { Mode::Replay } else { Mode::Record },
                source: sources[src.selected() as usize].0.clone(),
                fps: fps.value() as u32,
                codec: picked(&codec, &CODECS).into(),
                container: picked(&container, &CONTAINERS).into(),
                bitrate_mode: picked(&bmode, &BMODES).into(),
                quality: picked(&qual, &QUAL).into(),
                bitrate_kbps: kbps.value() as u32,
                audio: checks.iter().filter(|(_, c)| c.is_active()).map(|(i, _)| i.clone()).collect(),
                audio_codec: picked(&acodec, &ACODECS).into(),
                separate_tracks: split.is_active(),
                audio_kbps: picked(&abitrate, &ABITRATES).parse().unwrap_or(0),
                cursor: cursor.is_active(),
                replay_secs: rsecs.value() as u32,
                replay_storage: picked(&rstore, &STORAGE).into(),
                output_dir: outdir.text().into(),
                extra_args: extra.text().into(),
            };

            let replay = c.mode == Mode::Replay;
            let cbr = c.bitrate_mode == "cbr" || (replay && c.bitrate_mode == "auto");
            qual_f.set_sensitive(!cbr);
            rsecs_f.set_visible(replay);
            rstore_f.set_visible(replay);

            l_mode.set_text(&if replay { format!("Replay {}s", c.replay_secs) } else { "Record".into() });
            l_src.set_text(match c.source.as_str() {
                "screen" => "Screen",
                "focused" => "Window",
                "portal" => "Portal",
                m => m,
            });
            l_video.set_text(&format!("{}fps {}", c.fps, c.codec));
            let outs = c.audio.iter().filter(|a| is_output(a)).count();
            l_audio.set_text(&match (outs, c.audio.len() - outs) {
                (0, 0) => "Off".to_string(),
                (o, i) => format!("{o} out · {i} in"),
            });
            let dir = c.output_dir.trim_end_matches('/').rsplit('/').next().unwrap_or("");
            l_out.set_text(&dir.chars().take(12).collect::<String>());

            if write {
                if let Err(e) = c.save() {
                    eprintln!("gsr-settings: cannot save config: {e}");
                }
            }
        })
    };
    update(false);
    for dd in [&mode, &src, &codec, &container, &bmode, &qual, &acodec, &abitrate, &rstore] {
        let f = update.clone();
        dd.connect_selected_notify(move |_| f(true));
    }
    {
        // Typing a bitrate only makes sense with constant bitrate: switch to it.
        let bmode = bmode.clone();
        kbps.connect_value_changed(move |_| bmode.set_selected(3));
    }
    for sp in [&fps, &kbps, &rsecs] {
        let f = update.clone();
        sp.connect_value_changed(move |_| f(true));
    }
    {
        let f = update.clone();
        cursor.connect_active_notify(move |_| f(true));
    }
    for e in [&outdir, &extra] {
        let f = update.clone();
        e.connect_changed(move |_| f(true));
    }
    {
        let f = update.clone();
        split.connect_toggled(move |_| f(true));
    }
    for (_, c) in &checks {
        let f = update.clone();
        c.connect_toggled(move |_| f(true));
    }

    // ---- live state ----
    let busy = Rc::new(Cell::new(false));
    let refresh: Rc<dyn Fn()> = {
        let (rec_icon, rec_label, save_btn, gpu_label) = (rec_icon.clone(), rec_label.clone(), save_btn.clone(), gpu_label.clone());
        Rc::new(move || {
            let reply = ipc::send("status").unwrap_or_default();
            let mut it = reply.split_whitespace();
            let state = it.next().unwrap_or("idle").to_string();
            let secs: u64 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            let pid: i32 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            let time = format!("{:02}:{:02}", secs / 60, secs % 60);

            rec_icon.remove_css_class("rec");
            rec_icon.remove_css_class("replay");
            save_btn.set_visible(state == "replay");
            match state.as_str() {
                "recording" => {
                    rec_icon.add_css_class("rec");
                    rec_label.set_text(&format!("REC {time}"));
                }
                "replay" => {
                    rec_icon.add_css_class("replay");
                    rec_label.set_text(&format!("Replay {time}"));
                }
                _ => {
                    rec_label.set_text("Ready");
                    gpu_label.set_text("GPU 0%");
                    return;
                }
            }
            // nvidia-smi takes a while: run it off the UI thread, one at a time.
            if !busy.replace(true) {
                let (gpu_label, busy) = (gpu_label.clone(), busy.clone());
                glib::spawn_future_local(async move {
                    if let Ok(Some(text)) = gio::spawn_blocking(move || gpu::usage(pid)).await {
                        gpu_label.set_text(&text);
                    }
                    busy.set(false);
                });
            }
        })
    };
    refresh();
    {
        let f = refresh.clone();
        glib::timeout_add_local(Duration::from_secs(1), move || {
            f();
            glib::ControlFlow::Continue
        });
    }
    rec_btn.connect_clicked(|_| {
        let _ = ipc::send("toggle");
    });
    save_btn.connect_clicked(|_| {
        let _ = ipc::send("save");
    });

    // ---- misc ----
    {
        let (outdir, win) = (outdir.clone(), win.clone());
        browse.connect_clicked(move |_| {
            let dlg = gtk::FileDialog::builder().title("Output folder").build();
            let outdir = outdir.clone();
            dlg.select_folder(Some(&win), gio::Cancellable::NONE, move |r| {
                if let Some(p) = r.ok().and_then(|f| f.path()) {
                    outdir.set_text(&p.to_string_lossy());
                }
            });
        });
    }
    {
        let win = win.clone();
        close.connect_clicked(move |_| win.close());
    }
    let keys = gtk::EventControllerKey::new();
    {
        let win = win.clone();
        keys.connect_key_pressed(move |_, k, _, _| {
            if k == gtk::gdk::Key::Escape {
                win.close();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
    }
    win.add_controller(keys);

    win.present();
}

fn main() -> glib::ExitCode {
    // Simple form: CPU renderer is lighter than spinning up GL on a dGPU.
    if std::env::var_os("GSK_RENDERER").is_none() {
        std::env::set_var("GSK_RENDERER", "cairo");
    }
    let app = gtk::Application::builder()
        .application_id("io.github.gsrgui.settings")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_startup(|_| {
        let p = gtk::CssProvider::new();
        p.load_from_string(CSS);
        if let Some(d) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&d, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }
    });
    app.connect_activate(build);
    app.run()
}
