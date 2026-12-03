//! Network page: connection status, WiFi (on/off, networks, join with a
//! password, hidden networks, forget), VPN (WireGuard / OpenVPN import, on/off)
//! and nmtui for everything else. Follows NetworkManager through `nmcli monitor`.

use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::Page;
use crate::net::{self, Net, Security};
use crate::ui;

pub const PAGE: Page = Page {
    id: "network",
    title: "Network",
    section: super::Section::Network,
    icon: "network-wireless-symbolic",
    keywords: &[
        "WiFi", "Wireless", "WLAN", "Ethernet", "Wired", "Internet", "Password", "Hidden network",
        "VPN", "WireGuard", "OpenVPN", "IP address", "NetworkManager", "nmtui",
        "Síť", "Bezdrátová", "Kabel", "Heslo", "Skrytá síť", "Připojit",
    ],
    available: super::always,
    build,
};

struct Ui {
    win: gtk::ApplicationWindow,
    last: RefCell<Option<Net>>,
    updating: Cell<bool>,
    busy: Cell<bool>,
    devices: gtk::Box,
    wifi_group: gtk::Box,
    wifi_switch: gtk::Switch,
    networks: gtk::Box,
    vpns: gtk::Box,
    status: gtk::Label,
}

fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page) = ui::page("Network", "Wired, WiFi and VPN connections.");
    let ui = Rc::new(Ui {
        win: win.clone(),
        last: RefCell::new(None),
        updating: Cell::new(false),
        busy: Cell::new(false),
        devices: gtk::Box::new(gtk::Orientation::Vertical, 6),
        wifi_group: gtk::Box::new(gtk::Orientation::Vertical, 0),
        wifi_switch: gtk::Switch::new(),
        networks: gtk::Box::new(gtk::Orientation::Vertical, 4),
        vpns: gtk::Box::new(gtk::Orientation::Vertical, 6),
        status: gtk::Label::builder().xalign(0.0).wrap(true).visible(false).build(),
    });
    page.append(&ui.status);

    let (g, inner) = ui::group("Connections");
    inner.append(&ui.devices);
    page.append(&g);

    let (g, inner) = ui::group("WiFi");
    inner.append(&ui::row("WiFi", &ui.wifi_switch));
    inner.append(&ui.networks);
    let wifi_buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let rescan = gtk::Button::with_label("Search again");
    let hidden = gtk::Button::with_label("Hidden network…");
    wifi_buttons.append(&rescan);
    wifi_buttons.append(&hidden);
    inner.append(&wifi_buttons);
    ui.wifi_group.append(&g);
    page.append(&ui.wifi_group);

    let (g, inner) = ui::group("VPN");
    inner.append(&ui.vpns);
    let import = gtk::Button::with_label("Import WireGuard or OpenVPN file…");
    import.set_halign(gtk::Align::Start);
    inner.append(&import);
    page.append(&g);

    let advanced = gtk::Button::with_label("Advanced settings (nmtui)…");
    advanced.set_halign(gtk::Align::Start);
    advanced.set_tooltip_text(Some("IP addresses, DNS, enterprise WiFi, other VPN types"));
    page.append(&advanced);

    let refresh = {
        let ui = ui.clone();
        move || refresh(&ui)
    };
    {
        let refresh = refresh.clone();
        page.connect_map(move |_| refresh());
    }
    ui::watch(&page, "nmcli", &["monitor"], refresh);

    {
        let u = ui.clone();
        ui.wifi_switch.connect_active_notify(move |s| {
            if u.updating.get() {
                return;
            }
            let on = s.is_active();
            action(&u, if on { "Turning WiFi on…" } else { "Turning WiFi off…" }, move || net::set_wifi(on));
        });
    }
    {
        let u = ui.clone();
        rescan.connect_clicked(move |_| action(&u, "Searching for networks…", net::rescan));
    }
    {
        let u = ui.clone();
        hidden.connect_clicked(move |_| join_dialog(&u, None));
    }
    {
        let u = ui.clone();
        import.connect_clicked(move |_| import_vpn(&u));
    }
    {
        let u = ui.clone();
        advanced.connect_clicked(move |_| {
            if let Err(e) = ui::open_terminal("nmtui") {
                ui::set_status(&u.status, &e, true);
            }
        });
    }
    scroll.upcast()
}

fn refresh(ui: &Rc<Ui>) {
    let ui = ui.clone();
    ui::bg(net::query, move |r| match r {
        Ok(n) => show(&ui, n),
        Err(e) => ui::set_status(&ui.status, &format!("{e} (is NetworkManager running?)"), true),
    });
}

/// Runs a NetworkManager action off the GUI thread, then refreshes.
fn action(ui: &Rc<Ui>, doing: &str, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
    if ui.busy.replace(true) {
        return;
    }
    ui::set_status(&ui.status, doing, false);
    let doing = doing.to_string();
    let u = ui.clone();
    ui::bg(f, move |r| {
        u.busy.set(false);
        match r {
            Ok(()) => {
                ui::set_status(&u.status, "", false);
                ui::log(ui::Event::Ok, &format!("{}: done", doing.trim_end_matches('…')));
            }
            Err(e) => ui::set_status(&u.status, &e, true),
        }
        refresh(&u);
    });
}

fn clear(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

fn dim(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
    l.add_css_class("dim-label");
    l
}

fn show(ui: &Rc<Ui>, n: Net) {
    if ui.last.borrow().as_ref() == Some(&n) {
        return;
    }
    ui.updating.set(true);

    clear(&ui.devices);
    if n.devices.is_empty() {
        ui.devices.append(&dim("No network device found."));
    }
    for d in &n.devices {
        let kind = match d.kind.as_str() {
            "ethernet" => "Wired",
            "wifi" => "WiFi",
            "wireguard" | "tun" => "VPN",
            other => other,
        };
        // status sheet row: device | state (coloured, mono) | connection | action
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.append(&gtk::Label::builder().label(format!("{kind} ({})", d.name)).xalign(0.0).build());
        let connected = d.state.starts_with("connected");
        let dot = gtk::Box::builder().valign(gtk::Align::Center).build();
        dot.add_css_class("dot");
        dot.add_css_class(if connected { "ok" } else if d.state.contains("unavailable") { "error" } else { "warn" });
        row.append(&dot);
        let state = gtk::Label::builder().label(&d.state).xalign(0.0).build();
        state.add_css_class("mono");
        state.add_css_class(if connected { "ok-text" } else { "warning-text" });
        row.append(&state);
        let conn = gtk::Label::builder()
            .label(&d.connection)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        conn.add_css_class("dim-label");
        row.append(&conn);
        if d.state.starts_with("connected") && d.kind != "wireguard" && d.kind != "tun" {
            let b = gtk::Button::with_label("Disconnect");
            b.add_css_class("destructive-action");
            let u = ui.clone();
            let dev = d.name.clone();
            b.connect_clicked(move |_| {
                let dev = dev.clone();
                action(&u, "Disconnecting…", move || net::disconnect(&dev));
            });
            row.append(&b);
        }
        ui.devices.append(&row);
    }

    let has_wifi = n.wifi_device().is_some();
    ui.wifi_group.set_visible(has_wifi);
    ui.wifi_switch.set_active(n.wifi_enabled);
    clear(&ui.networks);
    if has_wifi && !n.wifi_enabled {
        ui.networks.append(&dim("WiFi is off."));
    } else if has_wifi && n.networks.is_empty() {
        ui.networks.append(&dim("No networks found yet."));
    }
    for w in &n.networks {
        ui.networks.append(&network_row(ui, &n, w));
    }

    clear(&ui.vpns);
    let mut any = false;
    for c in n.vpns() {
        any = true;
        let sw = gtk::Switch::builder().active(c.active).build();
        let u = ui.clone();
        let uuid = c.uuid.clone();
        sw.connect_active_notify(move |s| {
            if u.updating.get() {
                return;
            }
            let uuid = uuid.clone();
            if s.is_active() {
                action(&u, "Connecting the VPN…", move || net::up(&uuid));
            } else {
                action(&u, "Disconnecting the VPN…", move || net::down(&uuid));
            }
        });
        let kind = if c.kind == "wireguard" { "WireGuard" } else { "VPN" };
        let row = ui::row(&format!("{} ({kind})", c.name), &sw);
        let forget = gtk::Button::with_label("Remove");
        forget.add_css_class("destructive-action");
        let u = ui.clone();
        let uuid = c.uuid.clone();
        forget.connect_clicked(move |_| {
            let uuid = uuid.clone();
            action(&u, "Removing…", move || net::forget(&uuid));
        });
        row.append(&forget);
        ui.vpns.append(&row);
    }
    if !any {
        ui.vpns.append(&dim("No VPN yet. Import the configuration file from your VPN provider."));
    }

    ui.updating.set(false);
    *ui.last.borrow_mut() = Some(n);
}

fn signal_icon(signal: u32) -> &'static str {
    match signal {
        75.. => "network-wireless-signal-excellent-symbolic",
        50..=74 => "network-wireless-signal-good-symbolic",
        25..=49 => "network-wireless-signal-ok-symbolic",
        _ => "network-wireless-signal-weak-symbolic",
    }
}

fn network_row(ui: &Rc<Ui>, n: &Net, w: &net::Wifi) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let sig = gtk::Image::from_icon_name(signal_icon(w.signal));
    sig.set_tooltip_text(Some(&format!("Signal {} %", w.signal)));
    row.append(&sig);
    let sec = net::security(&w.security);
    let mut name = w.ssid.clone();
    if sec != Security::Open {
        name += &format!("  ({})", w.security);
    }
    let l = gtk::Label::builder()
        .label(name)
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    if w.in_use {
        l.add_css_class("heading");
    }
    row.append(&l);

    let saved = n.saved(&w.ssid).cloned();
    if let Some(c) = &saved {
        let forget = gtk::Button::with_label("Forget");
        forget.add_css_class("destructive-action");
        let u = ui.clone();
        let uuid = c.uuid.clone();
        forget.connect_clicked(move |_| {
            let uuid = uuid.clone();
            action(&u, "Forgetting the network…", move || net::forget(&uuid));
        });
        row.append(&forget);
    }
    let btn = gtk::Button::with_label(if w.in_use { "Disconnect" } else { "Connect" });
    let u = ui.clone();
    let wifi = w.clone();
    let device = n.wifi_device().map(|d| d.name.clone()).unwrap_or_default();
    btn.connect_clicked(move |_| {
        if wifi.in_use {
            let device = device.clone();
            action(&u, "Disconnecting…", move || net::disconnect(&device));
        } else if let Some(c) = &saved {
            let uuid = c.uuid.clone();
            action(&u, &format!("Connecting to {}…", wifi.ssid), move || net::up(&uuid));
        } else {
            match net::security(&wifi.security) {
                Security::Open => {
                    let ssid = wifi.ssid.clone();
                    action(&u, &format!("Connecting to {ssid}…"), move || net::join_open(&ssid));
                }
                Security::Unsupported => ui::set_status(
                    &u.status,
                    "This network needs enterprise login (802.1X) or WEP: use Advanced settings (nmtui).",
                    true,
                ),
                _ => join_dialog(&u, Some(wifi.clone())),
            }
        }
    });
    row.append(&btn);
    row
}

/// Password dialog for a listed network, or SSID + security + password for a hidden one.
fn join_dialog(ui: &Rc<Ui>, network: Option<net::Wifi>) {
    let dialog = gtk::Window::builder()
        .title(match &network {
            Some(w) => format!("Connect to {}", w.ssid),
            None => "Connect to a hidden network".into(),
        })
        .transient_for(&ui.win)
        .modal(true)
        .resizable(false)
        .default_width(380)
        .build();
    let b = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(10)
        .margin_top(16)
        .margin_bottom(16)
        .margin_start(16)
        .margin_end(16)
        .build();
    let ssid = gtk::Entry::builder().placeholder_text("Network name (SSID)").build();
    let kinds = gtk::DropDown::from_strings(&["WPA/WPA2 Personal", "WPA3 Personal", "None (open)"]);
    if network.is_none() {
        b.append(&ssid);
        b.append(&ui::row("Security", &kinds));
    }
    let password = gtk::PasswordEntry::builder()
        .show_peek_icon(true)
        .placeholder_text("Password")
        .activates_default(true)
        .build();
    b.append(&password);
    let buttons = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
    let cancel = gtk::Button::with_label("Cancel");
    let connect = gtk::Button::with_label("Connect");
    connect.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&connect);
    b.append(&buttons);
    dialog.set_child(Some(&b));
    dialog.set_default_widget(Some(&connect));
    {
        let password = password.clone();
        kinds.connect_selected_notify(move |k| password.set_sensitive(k.selected() != 2));
    }
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    let focus: gtk::Widget = if network.is_none() { ssid.clone().upcast() } else { password.clone().upcast() };
    {
        let u = ui.clone();
        let dialog = dialog.clone();
        connect.connect_clicked(move |_| {
            let (name, sec, hidden) = match &network {
                Some(w) => (w.ssid.clone(), net::security(&w.security), false),
                None => {
                    let sec = match kinds.selected() {
                        0 => Security::Personal,
                        1 => Security::Wpa3,
                        _ => Security::Open,
                    };
                    (ssid.text().trim().to_string(), sec, true)
                }
            };
            let pw = password.text().to_string();
            if name.is_empty() {
                return;
            }
            if sec != Security::Open && pw.len() < 8 {
                ui::set_status(&u.status, "A WPA password has at least 8 characters.", true);
                return;
            }
            dialog.close();
            action(&u, &format!("Connecting to {name}…"), move || net::join(&name, sec, &pw, hidden));
        });
    }
    dialog.present();
    focus.grab_focus();
}

fn import_vpn(ui: &Rc<Ui>) {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("VPN configuration (*.conf, *.ovpn)"));
    filter.add_pattern("*.conf");
    filter.add_pattern("*.ovpn");
    let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder()
        .title("Import a VPN configuration")
        .filters(&filters)
        .build();
    let u = ui.clone();
    dialog.open(Some(&ui.win), gtk::gio::Cancellable::NONE, move |r| {
        let Ok(file) = r else { return };
        let Some(path) = file.path().map(|p| p.to_string_lossy().into_owned()) else { return };
        let uu = u.clone();
        ui::set_status(&u.status, "Importing…", false);
        ui::bg(move || net::import_vpn(&path), move |r| {
            match r {
                Ok(msg) => ui::set_status(&uu.status, &msg, false),
                Err(e) => ui::set_status(&uu.status, &e, true),
            }
            refresh(&uu);
        });
    });
}
