//! Date & Time page: the time now, the time zone, automatic time (NTP) and whether the
//! hardware clock keeps local time (Windows on the same computer). Apply runs the changes
//! with sudo in a terminal.

use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use super::Page;
use crate::clock::{self, State};
use crate::ui;

pub const PAGE: Page = Page {
    id: "datetime",
    title: "Date & Time",
    section: super::Section::Input,
    icon: "preferences-system-time-symbolic",
    keywords: &[
        "Date", "Time", "Clock", "Time zone", "Timezone", "NTP", "Automatic time", "Synchronise",
        "Hardware clock", "RTC", "Windows", "Dual boot", "UTC",
        "Datum", "Čas", "Hodiny", "Časové pásmo", "Automatický čas", "Synchronizace",
        "Hardwarové hodiny",
    ],
    available: super::always,
    build,
};

struct Ui {
    /// what timedatectl said last
    state: RefCell<State>,
    /// read when the zone dialog is first opened (or on Apply)
    zones: RefCell<Vec<String>>,
    now: gtk::Label,
    synced: gtk::Label,
    /// shows the chosen zone, opens the list; a DropDown with ~600 zones cost 2.5 MB on
    /// every visit of the page, the dialog only while it is open
    zone: gtk::Button,
    chosen: RefCell<String>,
    ntp: gtk::Switch,
    local_rtc: gtk::Switch,
    status: gtk::Label,
    /// changes started in a terminal: read again when the window is used next, and say
    /// whether they happened
    pending: RefCell<Option<State>>,
}

fn value() -> gtk::Label {
    gtk::Label::builder().xalign(1.0).css_classes(["value"]).build()
}

fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page) = ui::page("Date & Time", "The clock, the time zone and where the time comes from.");
    let zone = gtk::Button::builder().label("…").width_request(260).build();
    let ui = Rc::new(Ui {
        state: RefCell::new(State::default()),
        zones: RefCell::new(Vec::new()),
        now: value(),
        synced: value(),
        zone,
        chosen: RefCell::new(String::new()),
        ntp: gtk::Switch::new(),
        local_rtc: gtk::Switch::new(),
        status: gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).build(),
        pending: RefCell::new(None),
    });

    let (g, inner) = ui::group("Now");
    inner.append(&ui::row("Local time", &ui.now));
    inner.append(&ui::row("Synchronised with a time server", &ui.synced));
    page.append(&g);

    let (g, inner) = ui::group("Settings");
    inner.append(&ui::row("Time zone", &ui.zone));
    inner.append(&ui::row("Set the time automatically (NTP)", &ui.ntp));
    inner.append(&ui::row("Hardware clock in local time", &ui.local_rtc));
    let hint = gtk::Label::builder()
        .label(
            "Only for Windows on the same computer: it keeps the hardware clock in local time, \
             Linux in UTC, so one of them shows the wrong time after a restart.",
        )
        .xalign(0.0)
        .wrap(true)
        .build();
    hint.add_css_class("dim-label");
    inner.append(&hint);
    page.append(&g);

    let footer = ui::footer();
    let reload = gtk::Button::with_mnemonic("_Reload");
    let apply = gtk::Button::with_mnemonic("_Apply…");
    apply.add_css_class("suggested-action");
    footer.append(&reload);
    footer.append(&apply);
    footer.append(&ui.status);

    // the clock ticks only while the page is shown
    {
        let ui2 = ui.clone();
        let timer: Rc<RefCell<Option<glib::SourceId>>> = Rc::default();
        let t = timer.clone();
        scroll.connect_map(move |_| {
            tick(&ui2);
            let ui3 = ui2.clone();
            *t.borrow_mut() = Some(glib::timeout_add_seconds_local(1, move || {
                tick(&ui3);
                glib::ControlFlow::Continue
            }));
            load(&ui2);
        });
        scroll.connect_unmap(move |_| {
            if let Some(id) = timer.borrow_mut().take() {
                id.remove();
            }
        });
    }
    {
        let ui = ui.clone();
        reload.connect_clicked(move |_| load(&ui));
    }
    {
        let ui = ui.clone();
        let win = win.clone();
        ui.zone.clone().connect_clicked(move |_| zone_dialog(&ui, &win));
    }
    {
        let ui = ui.clone();
        apply.connect_clicked(move |_| apply_changes(&ui));
    }
    {
        let ui = ui.clone();
        win.connect_is_active_notify(move |w| {
            if w.is_active() && ui.pending.borrow().is_some() {
                load(&ui);
            }
        });
    }
    ui::with_footer(&scroll, &footer)
}

fn tick(ui: &Ui) {
    // in the zone timedatectl reports, so a new zone shows without a restart
    let zone = ui.state.borrow().timezone.clone();
    let tz = if zone.is_empty() { glib::TimeZone::local() } else { glib::TimeZone::new(Some(&zone)) };
    if let Ok(now) = glib::DateTime::now(&tz) {
        if let Ok(text) = now.format("%A %-d %B %Y   %H:%M:%S") {
            ui.now.set_text(&text);
        }
    }
}

fn load(ui: &Rc<Ui>) {
    let ui = ui.clone();
    ui::bg(clock::query, move |r| match r {
        Ok(s) => {
            ui.synced.set_text(if s.synced { "yes" } else if s.ntp { "not yet" } else { "no (automatic time is off)" });
            show_zone(&ui, &s.timezone);
            ui.ntp.set_active(s.ntp);
            ui.ntp.set_sensitive(s.can_ntp);
            ui.local_rtc.set_active(s.local_rtc);
            if let Some(wanted) = ui.pending.borrow_mut().take() {
                let done = s.timezone == wanted.timezone && s.ntp == wanted.ntp && s.local_rtc == wanted.local_rtc;
                let text = if done { "Changed" } else { "Not changed: the terminal was closed or sudo refused" };
                ui::set_status(&ui.status, text, !done);
            }
            *ui.state.borrow_mut() = s;
            tick(&ui);
        }
        Err(e) => ui::set_status(&ui.status, &e, true),
    });
}

fn apply_changes(ui: &Rc<Ui>) {
    let old = ui.state.borrow().clone();
    let new = State {
        timezone: ui.chosen.borrow().clone(),
        ntp: ui.ntp.is_active(),
        local_rtc: ui.local_rtc.is_active(),
        ..old.clone()
    };
    if new.timezone != old.timezone && ui.zones.borrow().is_empty() {
        *ui.zones.borrow_mut() = clock::zones();
    }
    let Some(script) = clock::script(&old, &new, &ui.zones.borrow()) else {
        ui.pending.replace(None);
        ui::set_status(&ui.status, "Nothing changed", false);
        return;
    };
    match ui::open_terminal(&script) {
        Ok(()) => {
            ui.pending.replace(Some(new));
            ui::set_status(&ui.status, "Opened a terminal to change the date and time settings", false);
        }
        Err(e) => ui::set_status(&ui.status, &e, true),
    }
}

fn show_zone(ui: &Ui, zone: &str) {
    ui.zone.set_label(if zone.is_empty() { "Not set" } else { zone });
    *ui.chosen.borrow_mut() = zone.to_string();
}

/// A searchable list of all zones; picking one shows it on the button (Apply saves it).
fn zone_dialog(ui: &Rc<Ui>, win: &gtk::ApplicationWindow) {
    if ui.zones.borrow().is_empty() {
        *ui.zones.borrow_mut() = clock::zones();
    }
    let dialog = gtk::Window::builder()
        .title("Time zone")
        .transient_for(win)
        .modal(true)
        .default_width(380)
        .default_height(520)
        .build();
    let b = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    let search = gtk::SearchEntry::builder().placeholder_text("Search, e.g. Prague or New York").build();
    // ListView: only the rows on screen exist
    let zones = ui.zones.borrow();
    let names: Vec<&str> = zones.iter().map(String::as_str).collect();
    let model = gtk::StringList::new(&names);
    let filter = gtk::StringFilter::new(Some(gtk::PropertyExpression::new(
        gtk::StringObject::static_type(),
        None::<&gtk::Expression>,
        "string",
    )));
    filter.set_match_mode(gtk::StringFilterMatchMode::Substring);
    filter.set_ignore_case(true);
    let filtered = gtk::FilterListModel::new(Some(model), Some(filter.clone()));
    let selection = gtk::SingleSelection::new(Some(filtered));
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        item.set_child(Some(&gtk::Label::builder().xalign(0.0).margin_start(6).build()));
    });
    factory.connect_bind(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let text = item.item().and_downcast::<gtk::StringObject>().map(|s| s.string()).unwrap_or_default();
        if let Some(l) = item.child().and_downcast::<gtk::Label>() {
            l.set_text(&text);
        }
    });
    let list = gtk::ListView::new(Some(selection.clone()), Some(factory));
    list.set_single_click_activate(true);
    let current = ui.chosen.borrow().clone();
    if let Some(i) = names.iter().position(|z| *z == current) {
        selection.set_selected(i as u32);
        list.scroll_to(i as u32, gtk::ListScrollFlags::NONE, None);
    }
    drop(names);
    drop(zones);
    {
        // typing a name in spaces works too: "new york" -> New_York
        search.connect_search_changed(move |s| filter.set_search(Some(&s.text().replace(' ', "_"))));
    }
    let scroll = gtk::ScrolledWindow::builder().child(&list).vexpand(true).build();
    b.append(&search);
    b.append(&scroll);
    dialog.set_child(Some(&b));
    let pick = {
        let ui = ui.clone();
        let dialog = dialog.clone();
        move |zone: Option<glib::GString>| {
            if let Some(z) = zone {
                show_zone(&ui, &z);
            }
            dialog.close();
        }
    };
    {
        let pick = pick.clone();
        list.connect_activate(move |l, pos| {
            let zone = l.model().and_then(|m| m.item(pos)).and_downcast::<gtk::StringObject>().map(|s| s.string());
            pick(zone);
        });
    }
    {
        // Enter in the search picks the first match
        let selection = selection.clone();
        search.connect_activate(move |_| {
            let zone = selection.model().and_then(|m| m.item(0)).and_downcast::<gtk::StringObject>().map(|s| s.string());
            pick(zone);
        });
    }
    {
        let dialog = dialog.clone();
        search.connect_stop_search(move |_| dialog.close());
    }
    dialog.present();
    search.grab_focus();
}
