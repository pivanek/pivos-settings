//! Keyboard page: layouts and how to switch them, Caps Lock and Compose keys,
//! key repeat and NumLock. Layouts and options go to labwc's environment.d,
//! repeat and NumLock to rc.xml; Apply reloads labwc, so it works at once.

use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use super::Page;
use crate::{labwc, ui, xkb};

pub const PAGE: Page = Page {
    id: "keyboard",
    title: "Keyboard",
    section: super::Section::Input,
    icon: "input-keyboard-symbolic",
    keywords: &[
        "Layout", "Language", "Input", "Switch layout", "Alt+Shift", "Caps Lock", "Compose",
        "Repeat", "Repeat delay", "Repeat rate", "NumLock", "QWERTY", "QWERTZ", "US", "Czech",
        "Klávesnice", "Rozložení", "Přepínání", "Opakování", "Česká", "Anglická",
    ],
    available: super::always,
    build,
};

const MAX_LAYOUTS: usize = 4; // xkb limit
const SWITCH: &[(&str, &str)] = &[
    ("grp:alt_shift_toggle", "Alt+Shift"),
    ("grp:win_space_toggle", "Super+Space"),
    ("grp:ctrl_shift_toggle", "Ctrl+Shift"),
    ("grp:caps_toggle", "Caps Lock"),
    ("grp:toggle", "Right Alt"),
];
const CAPS: &[(&str, &str)] = &[("", "Caps Lock"), ("ctrl:nocaps", "Extra Ctrl"), ("caps:escape", "Escape")];
const COMPOSE: &[(&str, &str)] = &[("", "None"), ("compose:ralt", "Right Alt"), ("compose:menu", "Menu key")];

struct Ui {
    xkb: xkb::Xkb,
    layouts: RefCell<Vec<(String, String)>>,
    /// options we don't manage, kept as they were
    other_options: RefCell<Vec<String>>,
    list: gtk::ListBox,
    add: gtk::Button,
    switch: gtk::DropDown,
    caps: gtk::DropDown,
    compose: gtk::DropDown,
    delay: gtk::SpinButton,
    rate: gtk::SpinButton,
    numlock: gtk::Switch,
    status: gtk::Label,
}

fn dropdown(items: &[(&str, &str)]) -> gtk::DropDown {
    let names: Vec<&str> = items.iter().map(|(_, n)| *n).collect();
    gtk::DropDown::from_strings(&names)
}

fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page) = ui::page(
        "Keyboard",
        "Layouts and keys. Apply takes effect at once in all applications.",
    );
    let ui = Rc::new(Ui {
        xkb: xkb::Xkb::load(),
        layouts: RefCell::new(Vec::new()),
        other_options: RefCell::new(Vec::new()),
        list: gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build(),
        add: gtk::Button::with_label("Add layout…"),
        switch: dropdown(SWITCH),
        caps: dropdown(CAPS),
        compose: dropdown(COMPOSE),
        delay: gtk::SpinButton::with_range(150.0, 1000.0, 10.0),
        rate: gtk::SpinButton::with_range(1.0, 60.0, 1.0),
        numlock: gtk::Switch::new(),
        status: gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).build(),
    });

    let (g, inner) = ui::group("Layouts");
    let hint = gtk::Label::builder()
        .label("The first layout is used after login.")
        .xalign(0.0)
        .build();
    hint.add_css_class("dim-label");
    inner.append(&ui.list);
    ui.add.set_halign(gtk::Align::Start);
    inner.append(&ui.add);
    inner.append(&hint);
    inner.append(&ui::row("Switch layouts with", &ui.switch));
    page.append(&g);

    let (g, inner) = ui::group("Keys");
    inner.append(&ui::row("Caps Lock key works as", &ui.caps));
    inner.append(&ui::row("Compose key (type special characters)", &ui.compose));
    inner.append(&ui::row("NumLock on after login", &ui.numlock));
    page.append(&g);

    let (g, inner) = ui::group("Typing");
    inner.append(&ui::row("Repeat delay (ms)", &ui.delay));
    inner.append(&ui::row("Repeat rate (characters per second)", &ui.rate));
    let test = gtk::Entry::builder()
        .placeholder_text("Type here to test the layout and repeat")
        .hexpand(true)
        .build();
    inner.append(&test);
    page.append(&g);

    let buttons = ui::footer();
    let apply = gtk::Button::with_label("Apply");
    apply.add_css_class("suggested-action");
    let reload = gtk::Button::with_label("Reload");
    buttons.append(&reload);
    buttons.append(&apply);
    buttons.append(&ui.status);

    load(&ui);
    {
        let ui = ui.clone();
        reload.connect_clicked(move |_| {
            load(&ui);
            ui::set_status(&ui.status, "", false);
        });
    }
    {
        let ui = ui.clone();
        apply.connect_clicked(move |_| save(&ui));
    }
    {
        let ui = ui.clone();
        let win = win.clone();
        ui.add.clone().connect_clicked(move |_| add_dialog(&ui, &win));
    }
    ui::with_footer(&scroll, &buttons)
}

fn select(dd: &gtk::DropDown, items: &[(&str, &str)], options: &[String]) {
    let i = items
        .iter()
        .position(|(code, _)| !code.is_empty() && options.iter().any(|o| o == code))
        .unwrap_or(0);
    dd.set_selected(i as u32);
}

fn load(ui: &Rc<Ui>) {
    let layout = labwc::env_value("keyboard", "XKB_DEFAULT_LAYOUT").unwrap_or_else(|| "us".into());
    let variant = labwc::env_value("keyboard", "XKB_DEFAULT_VARIANT").unwrap_or_default();
    let options: Vec<String> = labwc::env_value("keyboard", "XKB_DEFAULT_OPTIONS")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let mut layouts = xkb::split_layouts(&layout, &variant);
    if layouts.is_empty() {
        layouts.push(("us".into(), String::new()));
    }
    *ui.layouts.borrow_mut() = layouts;

    select(&ui.switch, SWITCH, &options);
    select(&ui.caps, CAPS, &options);
    select(&ui.compose, COMPOSE, &options);
    let managed = |o: &String| {
        [SWITCH, CAPS, COMPOSE].iter().any(|list| list.iter().any(|(c, _)| c == o))
    };
    *ui.other_options.borrow_mut() = options.iter().filter(|o| !managed(o)).cloned().collect();

    let num = |tag: &str, default: f64| {
        labwc::rc_keyboard_value(tag).and_then(|v| v.parse().ok()).unwrap_or(default)
    };
    ui.delay.set_value(num("repeatDelay", 600.0));
    ui.rate.set_value(num("repeatRate", 25.0));
    ui.numlock.set_active(labwc::rc_keyboard_value("numlock").as_deref() == Some("on"));
    fill_list(ui);
}

fn fill_list(ui: &Rc<Ui>) {
    while let Some(c) = ui.list.first_child() {
        ui.list.remove(&c);
    }
    let layouts = ui.layouts.borrow().clone();
    let n = layouts.len();
    for (i, (l, v)) in layouts.iter().enumerate() {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let name = gtk::Label::builder()
            .label(ui.xkb.name(l, v))
            .xalign(0.0)
            .hexpand(true)
            .build();
        row.append(&name);
        let btn = |icon: &str, tip: &str, enabled: bool| {
            let b = gtk::Button::from_icon_name(icon);
            b.set_tooltip_text(Some(tip));
            b.set_sensitive(enabled);
            b.add_css_class("flat");
            row.append(&b);
            b
        };
        let up = btn("go-up-symbolic", "Move up", i > 0);
        let down = btn("go-down-symbolic", "Move down", i + 1 < n);
        let remove = btn("list-remove-symbolic", "Remove", n > 1);
        for (b, delta) in [(&up, -1isize), (&down, 1)] {
            let ui = ui.clone();
            b.connect_clicked(move |_| {
                ui.layouts.borrow_mut().swap(i, (i as isize + delta) as usize);
                fill_list(&ui);
            });
        }
        let ui2 = ui.clone();
        remove.connect_clicked(move |_| {
            ui2.layouts.borrow_mut().remove(i);
            fill_list(&ui2);
        });
        ui.list.append(&row);
    }
    ui.add.set_sensitive(n < MAX_LAYOUTS);
    ui.switch.set_sensitive(n > 1);
}

fn add_dialog(ui: &Rc<Ui>, win: &gtk::ApplicationWindow) {
    let dialog = gtk::Window::builder()
        .title("Add a keyboard layout")
        .transient_for(win)
        .modal(true)
        .default_width(440)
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
    let search = gtk::SearchEntry::builder().placeholder_text("Search layouts").build();
    let list = gtk::ListBox::new();
    let all = Rc::new(ui.xkb.all());
    for (l, v, d) in all.iter() {
        let label = gtk::Label::builder().label(d).xalign(0.0).build();
        if !v.is_empty() {
            label.set_margin_start(18);
        }
        let row = gtk::ListBoxRow::builder().child(&label).build();
        row.set_tooltip_text(Some(&if v.is_empty() { l.clone() } else { format!("{l} ({v})") }));
        list.append(&row);
    }
    {
        let all = all.clone();
        let search = search.clone();
        list.set_filter_func(move |row| {
            let q = crate::search::fold(&search.text());
            let (l, v, d) = &all[row.index() as usize];
            q.split_whitespace()
                .all(|t| crate::search::fold(d).contains(t) || l == t || v == t)
        });
    }
    {
        let list = list.clone();
        search.connect_search_changed(move |_| list.invalidate_filter());
    }
    let scroll = gtk::ScrolledWindow::builder().child(&list).vexpand(true).build();
    b.append(&search);
    b.append(&scroll);
    dialog.set_child(Some(&b));
    {
        let ui = ui.clone();
        let dialog = dialog.clone();
        list.connect_row_activated(move |_, row| {
            let (l, v, _) = &all[row.index() as usize];
            let mut layouts = ui.layouts.borrow_mut();
            if !layouts.iter().any(|(a, b)| a == l && b == v) && layouts.len() < MAX_LAYOUTS {
                layouts.push((l.clone(), v.clone()));
            }
            drop(layouts);
            fill_list(&ui);
            dialog.close();
        });
    }
    dialog.present();
    search.grab_focus();
}

fn save(ui: &Rc<Ui>) {
    let layouts = ui.layouts.borrow().clone();
    let pick = |dd: &gtk::DropDown, items: &[(&str, &str)]| {
        items.get(dd.selected() as usize).map(|(c, _)| c.to_string()).unwrap_or_default()
    };
    let mut options = ui.other_options.borrow().clone();
    if layouts.len() > 1 {
        options.push(pick(&ui.switch, SWITCH));
    }
    options.push(pick(&ui.caps, CAPS));
    options.push(pick(&ui.compose, COMPOSE));
    options.retain(|o| !o.is_empty());

    let join = |f: fn(&(String, String)) -> &str| layouts.iter().map(f).collect::<Vec<_>>().join(",");
    let vars = [
        ("XKB_DEFAULT_LAYOUT", join(|l| &l.0)),
        ("XKB_DEFAULT_VARIANT", join(|l| &l.1)),
        // written even when empty, so a removed option is cleared on reconfigure
        ("XKB_DEFAULT_OPTIONS", options.join(",")),
    ];
    let result = labwc::write_env("keyboard", &vars)
        .and_then(|()| {
            labwc::set_rc_keyboard(&[
                ("repeatDelay", (ui.delay.value() as i64).to_string()),
                ("repeatRate", (ui.rate.value() as i64).to_string()),
                ("numlock", if ui.numlock.is_active() { "on" } else { "off" }.into()),
            ])
        })
        .and_then(|()| labwc::reconfigure());
    match result {
        Ok(()) => {
            ui::set_status(&ui.status, "", false);
            ui::log(ui::Event::Ok, &format!("Keyboard applied: {}", vars[0].1));
        }
        Err(e) => ui::set_status(&ui.status, &e, true),
    }
}
