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

/// The widgets and the state that functions other than `build` use, shared through `Rc`.
struct Ui {
    /// what timedatectl said last
    state: RefCell<State>,
    /// read when the zone dialog is first opened (or on Apply)
    zones: RefCell<Vec<String>>,
    /// The clock, ticking every second while the page is shown (`tick`).
    now: gtk::Label,
    synced: gtk::Label,
    /// shows the chosen zone, opens the list; a DropDown with ~600 zones cost 2.5 MB on
    /// every visit of the page, the dialog only while it is open
    zone: gtk::Button,
    /// The zone picked in the dialog; Apply sets it.
    chosen: RefCell<String>,
    ntp: gtk::Switch,
    local_rtc: gtk::Switch,
    /// Reads the settings again (`load`).
    reload: gtk::Button,
    /// Opens a terminal that changes what differs (`apply_changes`).
    apply: gtk::Button,
    status: ui::Status,
    /// changes started in a terminal: read again when the window is used next, and say
    /// whether they happened
    pending: RefCell<Option<State>>,
}

/// Builds the page: the clock, the settings, the footer.
fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page, _) = ui::page("Date & Time", "The clock, the time zone and where the time comes from.");
    let ui = Rc::new(Ui {
        state: RefCell::new(State::default()),
        zones: RefCell::new(Vec::new()),
        now: ui::value(),
        synced: ui::value(),
        zone: gtk::Button::builder().label("…").width_request(260).build(),
        chosen: RefCell::new(String::new()),
        ntp: gtk::Switch::new(),
        local_rtc: gtk::Switch::new(),
        reload: gtk::Button::with_mnemonic("_Reload"),
        apply: ui::styled_button("_Apply…", ui::ButtonKind::Suggested),
        status: ui::Status::new(),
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
    inner.append(&ui::dim(
        "Only for Windows on the same computer: it keeps the hardware clock in local time, \
         Linux in UTC, so one of them shows the wrong time after a restart.",
    ));
    page.append(&g);

    let footer = ui::footer();
    footer.append(&ui.reload);
    footer.append(&ui.apply);
    footer.append(ui.status.widget());

    connect(&ui, &scroll, win);
    ui::with_footer(&scroll, &footer)
}

/// What the page does: the clock while shown, Reload, the zone list, Apply, and reading
/// the settings again after the terminal.
fn connect(ui: &Rc<Ui>, scroll: &gtk::ScrolledWindow, win: &gtk::ApplicationWindow) {
    run_clock(ui, scroll);
    let u = ui.clone();
    ui.reload.connect_clicked(move |_| load(&u));
    let (u, w) = (ui.clone(), win.clone());
    ui.zone.connect_clicked(move |_| zone_dialog(&u, &w));
    let u = ui.clone();
    ui.apply.connect_clicked(move |_| apply_changes(&u));
    let u = ui.clone();
    ui::on_return(win, move || {
        if u.pending.borrow().is_some() {
            load(&u);
        }
    });
}

/// The clock ticks only while the page is shown; showing it also reads the settings.
fn run_clock(ui: &Rc<Ui>, scroll: &gtk::ScrolledWindow) {
    let timer: Rc<RefCell<Option<glib::SourceId>>> = Rc::default();
    let (u, t) = (ui.clone(), timer.clone());
    scroll.connect_map(move |_| {
        tick(&u);
        let uu = u.clone();
        *t.borrow_mut() = Some(glib::timeout_add_seconds_local(1, move || {
            tick(&uu);
            glib::ControlFlow::Continue
        }));
        load(&u);
    });
    scroll.connect_unmap(move |_| {
        if let Some(id) = timer.borrow_mut().take() {
            id.remove();
        }
    });
}

/// Shows the time now, in the zone timedatectl reports.
fn tick(ui: &Ui) {
    // so a new zone shows without a restart
    let zone = ui.state.borrow().timezone.clone();
    let tz = if zone.is_empty() { glib::TimeZone::local() } else { glib::TimeZone::new(Some(&zone)) };
    if let Ok(now) = glib::DateTime::now(&tz) {
        if let Ok(text) = now.format("%A %-d %B %Y   %H:%M:%S") {
            ui.now.set_text(&text);
        }
    }
}

/// Reads the settings from timedatectl (off the GUI thread) and shows them; after the
/// terminal also says whether the change happened.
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
                ui.status.terminal_done(s.timezone == wanted.timezone && s.ntp == wanted.ntp && s.local_rtc == wanted.local_rtc);
            }
            *ui.state.borrow_mut() = s;
            tick(&ui);
        }
        Err(e) => ui.status.error(&e),
    });
}

/// Apply: a terminal runs the timedatectl commands for what differs (they need sudo).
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
        ui.status.info("Nothing changed");
        return;
    };
    if ui.status.terminal(&script, "change the date and time settings") {
        ui.pending.replace(Some(new));
    }
}

/// Puts `zone` on the zone button; Apply sets it.
fn show_zone(ui: &Ui, zone: &str) {
    ui.zone.set_label(if zone.is_empty() { "Not set" } else { zone });
    *ui.chosen.borrow_mut() = zone.to_string();
}

/// A searchable list of all zones; picking one shows it on the button (Apply saves it).
fn zone_dialog(ui: &Rc<Ui>, win: &gtk::ApplicationWindow) {
    if ui.zones.borrow().is_empty() {
        *ui.zones.borrow_mut() = clock::zones();
    }
    // ListView, not ui::picker: only the rows on screen exist (there are about 600 zones)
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
    let (dialog, search) = ui::search_dialog(win, "Time zone", "Search, e.g. Prague or New York", &list);
    // typing a name in spaces works too: "new york" -> New_York
    search.connect_search_changed(move |s| filter.set_search(Some(&s.text().replace(' ', "_"))));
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
}
