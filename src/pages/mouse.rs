//! Mouse & Touchpad page: speed, acceleration, scrolling, buttons, tapping. Written to
//! labwc's <libinput> in rc.xml; Apply reloads labwc, so it works at once (like Keyboard,
//! because a swapped button applied on the spot would be hard to click back).

use gtk::prelude::*;
use std::rc::Rc;

use super::Page;
use crate::pointer::{self, Settings};
use crate::ui;

pub const PAGE: Page = Page {
    id: "mouse",
    title: "Mouse & Touchpad",
    section: super::Section::Input,
    icon: "input-mouse-symbolic",
    keywords: &[
        "Mouse", "Touchpad", "Trackpad", "Pointer", "Speed", "Sensitivity", "Acceleration",
        "Games", "Natural scrolling", "Scroll speed", "Left-handed", "Buttons", "Tap to click",
        "Disable while typing", "libinput",
        "Myš", "Touchpad", "Rychlost", "Citlivost", "Akcelerace", "Zrychlení", "Hry",
        "Přirozené posouvání", "Posouvání", "Rolování", "Levák", "Tlačítka", "Klepnutí",
    ],
    available: super::always,
    build,
};

/// Controls of one device kind.
struct Device {
    category: &'static str,
    speed: gtk::Scale,
    accel: gtk::Switch,
    natural: gtk::Switch,
    left: gtk::Switch,
    scroll: gtk::Scale,
    tap: gtk::Switch,
    dwt: gtk::Switch,
}

/// A slider without a number, with labelled marks ("Slow", "Fast").
fn scale(min: f64, max: f64, step: f64, marks: &[(f64, &str)]) -> gtk::Scale {
    let s = gtk::Scale::with_range(gtk::Orientation::Horizontal, min, max, step);
    s.set_width_request(280);
    s.set_draw_value(false);
    for (at, text) in marks {
        s.add_mark(*at, gtk::PositionType::Bottom, Some(text));
    }
    s
}

impl Device {
    fn new(category: &'static str) -> Self {
        Device {
            category,
            speed: scale(-1.0, 1.0, 0.05, &[(-1.0, "Slow"), (0.0, ""), (1.0, "Fast")]),
            accel: gtk::Switch::new(),
            natural: gtk::Switch::new(),
            left: gtk::Switch::new(),
            scroll: scale(0.25, 3.0, 0.05, &[(0.25, "Slow"), (1.0, ""), (3.0, "Fast")]),
            tap: gtk::Switch::new(),
            dwt: gtk::Switch::new(),
        }
    }

    fn group(&self, title: &str, touchpad: bool) -> gtk::Box {
        let (g, inner) = ui::group(title);
        inner.append(&ui::row("Pointer speed", &self.speed));
        inner.append(&ui::row("Acceleration (off: the same movement always goes as far, better for games)", &self.accel));
        inner.append(&ui::row("Scroll speed", &self.scroll));
        inner.append(&ui::row("Natural scrolling (content follows the fingers)", &self.natural));
        if touchpad {
            inner.append(&ui::row("Tap to click", &self.tap));
            inner.append(&ui::row("Off while typing", &self.dwt));
        }
        inner.append(&ui::row("Left-handed (primary button on the right)", &self.left));
        g
    }

    fn show(&self, s: &Settings) {
        self.speed.set_value(s.speed);
        self.accel.set_active(s.accel);
        self.natural.set_active(s.natural_scroll);
        self.left.set_active(s.left_handed);
        self.scroll.set_value(s.scroll_factor);
        self.tap.set_active(s.tap);
        self.dwt.set_active(s.disable_while_typing);
    }

    fn read(&self) -> Settings {
        // whole steps: no 0.30000000000000004 in rc.xml
        let round = |v: f64| (v * 100.0).round() / 100.0;
        Settings {
            speed: round(self.speed.value()),
            accel: self.accel.is_active(),
            natural_scroll: self.natural.is_active(),
            left_handed: self.left.is_active(),
            scroll_factor: round(self.scroll.value()),
            tap: self.tap.is_active(),
            disable_while_typing: self.dwt.is_active(),
        }
    }
}

/// The widgets that functions other than `build` use, shared through `Rc`.
struct Ui {
    /// The mouse, and the touchpad when there is one: their groups of controls.
    devices: Vec<Device>,
    /// Reads rc.xml again (`load`).
    reload: gtk::Button,
    /// Shows the default settings; Apply saves them.
    defaults: gtk::Button,
    /// Saves to rc.xml and reloads labwc (`save`).
    apply: gtk::Button,
    status: ui::Status,
}

/// Builds the page: a group per device, where it is saved, the footer.
fn build(_win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page, _) = ui::page(
        "Mouse & Touchpad",
        "How the pointer moves and scrolls. Apply takes effect at once.",
    );
    let touchpad = pointer::has_touchpad();
    let mut devices = vec![Device::new(pointer::MOUSE)];
    page.append(&devices[0].group("Mouse", false));
    if touchpad {
        let d = Device::new(pointer::TOUCHPAD);
        page.append(&d.group("Touchpad", true));
        devices.push(d);
    }
    page.append(&ui::note(if touchpad {
        "Saved in ~/.config/labwc/rc.xml (<libinput>)."
    } else {
        "No touchpad found. Saved in ~/.config/labwc/rc.xml (<libinput>)."
    }));

    let ui = Rc::new(Ui {
        devices,
        reload: gtk::Button::with_mnemonic("_Reload"),
        defaults: gtk::Button::with_mnemonic("_Defaults"),
        apply: ui::styled_button("_Apply", ui::ButtonKind::Suggested),
        status: ui::Status::new(),
    });
    let footer = ui::footer();
    footer.append(&ui.reload);
    footer.append(&ui.defaults);
    footer.append(&ui.apply);
    footer.append(ui.status.widget());

    load(&ui);
    connect(&ui);
    ui::with_footer(&scroll, &footer)
}

/// What the page does: Reload, Defaults, Apply.
fn connect(ui: &Rc<Ui>) {
    let u = ui.clone();
    ui.reload.connect_clicked(move |_| {
        load(&u);
        u.status.clear();
    });
    let u = ui.clone();
    ui.defaults.connect_clicked(move |_| {
        for d in &u.devices {
            d.show(&Settings::default());
        }
        u.status.info("Defaults shown, Apply saves them");
    });
    let u = ui.clone();
    ui.apply.connect_clicked(move |_| save(&u));
}

/// Shows what rc.xml says for each device.
fn load(ui: &Ui) {
    for d in &ui.devices {
        d.show(&pointer::load(d.category));
    }
}

/// Apply: writes every device to rc.xml and reloads labwc.
fn save(ui: &Ui) {
    let all: Vec<(&str, Settings)> = ui.devices.iter().map(|d| (d.category, d.read())).collect();
    let refs: Vec<(&str, &Settings)> = all.iter().map(|(c, s)| (*c, s)).collect();
    ui.status.result(pointer::save(&refs), "Mouse & Touchpad applied");
}
