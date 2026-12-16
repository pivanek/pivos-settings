//! Sound page: output and input device, port (speakers/headphones), volumes,
//! per-application volume and card profiles (e.g. HDMI vs analog output).
//! Follows changes made elsewhere through `pactl subscribe`.

use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::Page;
use crate::audio::{self, Audio, Device};
use crate::ui;

pub const PAGE: Page = Page {
    id: "sound",
    title: "Sound",
    section: super::Section::Desktop,
    icon: "audio-volume-high-symbolic",
    keywords: &[
        "Audio", "Volume", "Output", "Speakers", "Headphones", "HDMI", "Input", "Microphone",
        "Mute", "Applications", "Profile", "PipeWire", "Bluetooth headphones",
        "Zvuk", "Hlasitost", "Výstup", "Reproduktory", "Sluchátka", "Mikrofon", "Ztlumit",
        "Aplikace",
    ],
    available: super::always,
    build,
};

/// Ignore external volume updates this long after the user moved a slider.
const TOUCH_GRACE: Duration = Duration::from_millis(800);

struct Volume {
    scale: gtk::Scale,
    mute: gtk::ToggleButton,
    touched: Rc<Cell<Option<Instant>>>,
}

/// The widgets and the state that functions other than `build` use, shared through `Rc`.
struct Ui {
    /// The state shown last: tells a changed volume (updated in place) from a new device
    /// or app (the sections are built again), see `structure`.
    last: RefCell<Option<Audio>>,
    /// True while the page sets values itself: the handlers then send nothing to PipeWire.
    updating: Cell<bool>,
    /// Sliders and mute buttons by "kind:target" (sink:…, source:…, sink-input:…).
    volumes: RefCell<HashMap<String, Volume>>,
    output: gtk::Box,
    input: gtk::Box,
    /// Apps playing sound, each with its own volume.
    apps: gtk::Box,
    /// Sound cards with more than one profile (HDMI or analog, …).
    cards: gtk::Box,
    status: ui::Status,
}

/// Builds the page: output, input, applications and devices, each filled by `rebuild`.
fn build(_win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page, _) = ui::page("Sound", "Where sound plays and how loud.");
    let ui = Rc::new(Ui {
        last: RefCell::new(None),
        updating: Cell::new(false),
        volumes: RefCell::new(HashMap::new()),
        output: gtk::Box::new(gtk::Orientation::Vertical, 8),
        input: gtk::Box::new(gtk::Orientation::Vertical, 8),
        apps: gtk::Box::new(gtk::Orientation::Vertical, 8),
        cards: gtk::Box::new(gtk::Orientation::Vertical, 8),
        status: ui::Status::new(),
    });
    for (title, content) in [
        ("Output", &ui.output),
        ("Input", &ui.input),
        ("Applications", &ui.apps),
        ("Devices", &ui.cards),
    ] {
        let (g, inner) = ui::group(title);
        inner.append(content);
        page.append(&g);
    }
    page.append(ui.status.widget());
    connect(&ui, &page);
    scroll.upcast()
}

/// What the page does: reads the state when shown and after every change PipeWire
/// reports while it is shown (another app, a plugged headset, the volume keys).
fn connect(ui: &Rc<Ui>, page: &gtk::Box) {
    let u = ui.clone();
    ui::watch(page, "pactl", &["subscribe"], move || refresh(&u));
}

/// Reads the state from PipeWire (off the GUI thread) and shows it.
fn refresh(ui: &Rc<Ui>) {
    let ui = ui.clone();
    ui::bg(audio::query, move |r| match r {
        Ok(a) => show(&ui, a),
        Err(e) => ui.status.error(&format!("{e} (is PipeWire running?)")),
    });
}

/// What decides the layout; volumes and mute are updated in place.
fn structure(a: &Audio) -> String {
    let dev = |d: &Device| format!("{}|{}|{:?}", d.name, d.active_port, d.ports);
    format!(
        "{}#{}#{}#{}#{:?}#{}#{}",
        a.sinks.iter().map(dev).collect::<String>(),
        a.sources.iter().map(dev).collect::<String>(),
        a.streams.iter().map(|s| format!("{}{}", s.index, s.media)).collect::<String>(),
        a.cards.iter().map(|c| format!("{}{}", c.name, c.active)).collect::<String>(),
        a.cards.iter().map(|c| c.profiles.len()).collect::<Vec<_>>(),
        a.default_sink,
        a.default_source
    )
}

/// Shows `a`: volumes in place when only they changed, otherwise all sections again.
fn show(ui: &Rc<Ui>, a: Audio) {
    ui.status.clear();
    let same = ui.last.borrow().as_ref().is_some_and(|l| structure(l) == structure(&a));
    if same {
        // only values changed: update sliders the user isn't moving
        let vols = ui.volumes.borrow();
        let set = |key: String, vol: u32, mute: bool| {
            if let Some(v) = vols.get(&key) {
                if v.touched.get().is_some_and(|t| t.elapsed() < TOUCH_GRACE) {
                    return;
                }
                ui.updating.set(true);
                v.scale.set_value(vol as f64);
                v.mute.set_active(mute);
                ui.updating.set(false);
            }
        };
        for d in &a.sinks {
            set(format!("sink:{}", d.name), d.volume, d.mute);
        }
        for d in &a.sources {
            set(format!("source:{}", d.name), d.volume, d.mute);
        }
        for s in &a.streams {
            set(format!("sink-input:{}", s.index), s.volume, s.mute);
        }
    } else {
        rebuild(ui, &a);
    }
    *ui.last.borrow_mut() = Some(a);
}

/// Builds the four sections again from `a`.
fn rebuild(ui: &Rc<Ui>, a: &Audio) {
    ui.updating.set(true);
    ui.volumes.borrow_mut().clear();
    for b in [&ui.output, &ui.input, &ui.apps, &ui.cards] {
        ui::clear(b);
    }
    device_section(ui, &ui.output, "sink", &a.sinks, &a.default_sink, "No output device.");
    device_section(ui, &ui.input, "source", &a.sources, &a.default_source, "No microphone.");

    if a.streams.is_empty() {
        ui.apps.append(&ui::dim("No application is playing sound."));
    }
    for s in &a.streams {
        let title = if s.media.is_empty() || s.media == s.app {
            s.app.clone()
        } else {
            format!("{} — {}", s.app, s.media)
        };
        let label = gtk::Label::builder()
            .label(title)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        ui.apps.append(&label);
        ui.apps.append(&volume_control(ui, "sink-input", &s.index.to_string(), s.volume, s.mute));
    }

    let mut any_card = false;
    for c in a.cards.iter().filter(|c| c.profiles.len() > 1) {
        any_card = true;
        let names: Vec<String> = c.profiles.iter().map(|p| plugged(&p.description, p.available)).collect();
        let selected = c.profiles.iter().position(|p| p.name == c.active);
        let card = c.name.clone();
        let profiles: Vec<String> = c.profiles.iter().map(|p| p.name.clone()).collect();
        let dd = dropdown(ui, &names, selected, move |i| {
            audio::run(vec!["set-card-profile".into(), card.clone(), profiles[i].clone()]);
        });
        ui.cards.append(&ui::row(&c.description, &dd));
    }
    if any_card {
        ui.cards.append(&ui::dim(
            "The profile decides which outputs a sound card offers, e.g. HDMI or analog. \
             No sound over HDMI? Pick an HDMI profile here.",
        ));
    } else {
        ui.cards.append(&ui::dim("No sound card with more than one profile."));
    }
    ui.updating.set(false);
}

/// Device dropdown (the default one), port dropdown and volume for sinks or sources.
fn device_section(ui: &Rc<Ui>, b: &gtk::Box, kind: &'static str, devs: &[Device], default: &str, none: &str) {
    if devs.is_empty() {
        b.append(&ui::dim(none));
        return;
    }
    let names: Vec<String> = devs.iter().map(|d| d.description.clone()).collect();
    let cur = devs.iter().position(|d| d.name == default).unwrap_or(0);
    let ids: Vec<String> = devs.iter().map(|d| d.name.clone()).collect();
    let dd = dropdown(ui, &names, Some(cur), move |i| {
        audio::run(vec![format!("set-default-{kind}"), ids[i].clone()]);
    });
    b.append(&ui::row("Device", &dd));
    let d = &devs[cur];
    if d.ports.len() > 1 {
        let names: Vec<String> = d.ports.iter().map(|p| plugged(&p.description, p.available)).collect();
        let selected = d.ports.iter().position(|p| p.name == d.active_port);
        let dev = d.name.clone();
        let ports: Vec<String> = d.ports.iter().map(|p| p.name.clone()).collect();
        let pd = dropdown(ui, &names, selected, move |i| {
            audio::run(vec![format!("set-{kind}-port"), dev.clone(), ports[i].clone()]);
        });
        b.append(&ui::row("Connector", &pd));
    }
    b.append(&volume_control(ui, kind, &d.name, d.volume, d.mute));
}

/// A dropdown of `names` with `selected` chosen. Picking another item calls `pick` with
/// its index, but not while the page sets the values itself (`updating`).
fn dropdown(ui: &Rc<Ui>, names: &[String], selected: Option<usize>, pick: impl Fn(usize) + 'static) -> gtk::DropDown {
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let dd = gtk::DropDown::from_strings(&names);
    if let Some(i) = selected {
        dd.set_selected(i as u32);
    }
    let (u, count) = (ui.clone(), names.len());
    dd.connect_selected_notify(move |dd| {
        let i = dd.selected() as usize;
        if !u.updating.get() && i < count {
            pick(i);
        }
    });
    dd
}

/// The name of a port or profile, marked when nothing is plugged in there.
fn plugged(description: &str, available: bool) -> String {
    if available { description.to_string() } else { format!("{description} (unplugged)") }
}

/// Slider (0-150 %) and mute button; changes are sent at most every 60 ms.
fn volume_control(ui: &Rc<Ui>, kind: &'static str, target: &str, vol: u32, mute: bool) -> gtk::Box {
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 150.0, 1.0);
    scale.set_hexpand(true);
    scale.set_value(vol as f64);
    scale.set_draw_value(true);
    scale.set_value_pos(gtk::PositionType::Right);
    scale.add_mark(100.0, gtk::PositionType::Bottom, None);
    let mute_btn = gtk::ToggleButton::builder()
        .icon_name("audio-volume-muted-symbolic")
        .tooltip_text("Mute")
        .build();
    mute_btn.set_active(mute);
    mute_btn.set_valign(gtk::Align::Center);
    let touched: Rc<Cell<Option<Instant>>> = Rc::new(Cell::new(None));

    let pending: Rc<Cell<Option<u32>>> = Rc::new(Cell::new(None));
    {
        let u = ui.clone();
        let touched = touched.clone();
        let target = target.to_string();
        scale.connect_value_changed(move |s| {
            if u.updating.get() {
                return;
            }
            touched.set(Some(Instant::now()));
            let first = pending.replace(Some(s.value().round() as u32)).is_none();
            if first {
                let pending = pending.clone();
                let target = target.clone();
                glib::timeout_add_local_once(Duration::from_millis(60), move || {
                    if let Some(v) = pending.take() {
                        audio::set_volume(kind, &target, v);
                    }
                });
            }
        });
    }
    {
        let u = ui.clone();
        let touched = touched.clone();
        let target = target.to_string();
        mute_btn.connect_toggled(move |b| {
            if u.updating.get() {
                return;
            }
            touched.set(Some(Instant::now()));
            audio::set_mute(kind, &target, b.is_active());
        });
    }
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.append(&scale);
    row.append(&mute_btn);
    ui.volumes.borrow_mut().insert(
        format!("{kind}:{target}"),
        Volume { scale, mute: mute_btn, touched },
    );
    row
}
