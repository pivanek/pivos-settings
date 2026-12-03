//! About page: the parameters of this computer (device, system, CPU, memory,
//! graphics, storage, network). Collected off the GUI thread when first shown.

use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::Page;
use crate::{sysinfo, ui};

pub const PAGE: Page = Page {
    id: "about",
    title: "About",
    section: super::Section::System,
    icon: "computer-symbolic",
    keywords: &[
        "Device", "Computer", "Hostname", "Model", "Motherboard", "BIOS", "Firmware", "UEFI",
        "System", "Version", "Kernel", "Uptime", "Processor", "CPU", "Cores", "Threads",
        "Frequency", "x86-64-v3", "Memory", "RAM", "Swap", "Graphics", "GPU", "Driver",
        "NVIDIA", "Storage", "Disk", "SSD", "Free space", "Network", "IP address", "Battery",
        "Zařízení", "Počítač", "Název", "Základní deska", "Verze", "Jádro", "Procesor",
        "Jádra", "Paměť", "Grafika", "Grafická karta", "Ovladač", "Disk", "Úložiště",
        "Volné místo", "Síť", "Baterie", "Informace", "O systému",
    ],
    available: super::always,
    build,
};

fn build(_win: &gtk::ApplicationWindow) -> gtk::Widget {
    let page = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(14)
        .margin_top(20)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .build();
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let header = ui::page_header("About this computer", "Hardware and system parameters.");
    header.set_hexpand(true);
    let copy = gtk::Button::with_label("Copy");
    let refresh = gtk::Button::with_label("Refresh");
    copy.set_valign(gtk::Align::Center);
    refresh.set_valign(gtk::Align::Center);
    head.append(&header);
    head.append(&refresh);
    head.append(&copy);
    page.append(&head);

    let groups = gtk::Box::new(gtk::Orientation::Vertical, 14);
    page.append(&groups);
    let text = Rc::new(RefCell::new(String::new()));

    let load = {
        let groups = groups.clone();
        let text = text.clone();
        let refresh = refresh.clone();
        move || {
            refresh.set_sensitive(false);
            let groups = groups.clone();
            let text = text.clone();
            let refresh = refresh.clone();
            let task = gtk::gio::spawn_blocking(sysinfo::collect);
            glib::spawn_future_local(async move {
                let info = task.await.unwrap_or_default();
                *text.borrow_mut() = sysinfo::as_text(&info);
                while let Some(child) = groups.first_child() {
                    groups.remove(&child);
                }
                for (title, rows) in &info {
                    groups.append(&group(title, rows));
                }
                refresh.set_sensitive(true);
            });
        }
    };
    let loaded = Rc::new(Cell::new(false));
    {
        let load = load.clone();
        page.connect_map(move |_| {
            if !loaded.replace(true) {
                load();
            }
        });
    }
    refresh.connect_clicked(move |_| load());
    copy.connect_clicked(move |b| b.clipboard().set_text(&text.borrow()));

    gtk::ScrolledWindow::builder()
        .child(&page)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build()
        .upcast()
}

/// One titled group: names on the left, selectable values on the right.
fn group(title: &str, rows: &[(String, String)]) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let t = gtk::Label::builder().label(title.to_uppercase()).xalign(0.0).build();
    t.add_css_class("section-title");
    b.append(&t);
    let grid = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(18)
        .margin_start(12)
        .margin_end(12)
        .margin_top(10)
        .margin_bottom(10)
        .build();
    for (i, (k, v)) in rows.iter().enumerate() {
        let key = gtk::Label::builder().label(k).xalign(0.0).yalign(0.0).width_chars(18).build();
        key.add_css_class("dim-label");
        let val = gtk::Label::builder()
            .label(v)
            .xalign(1.0)
            .justify(gtk::Justification::Right)
            .wrap(true)
            .selectable(true)
            .hexpand(true)
            .build();
        // figures (sizes, counts, frequencies, times) read as data
        if v.starts_with(|c: char| c.is_ascii_digit()) {
            val.add_css_class("value");
            val.add_css_class("number");
        }
        grid.attach(&key, 0, i as i32, 1, 1);
        grid.attach(&val, 1, i as i32, 1, 1);
    }
    let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
    frame.add_css_class("group-frame");
    frame.append(&grid);
    b.append(&frame);
    b.upcast()
}
