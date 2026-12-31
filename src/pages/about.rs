//! About page: the parameters of this computer (device, system, CPU, memory,
//! graphics, storage, network). Collected off the GUI thread when first shown.

use gtk::prelude::*;
use std::cell::RefCell;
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

/// Loads the text(specs of PC) into GUI by groups
fn load(refresh: &gtk::Button, groups: &gtk::Box, text: &Rc<RefCell<String>>) {
    let groups = groups.clone();
    let text = text.clone();
    ui::bg_button(refresh, sysinfo::collect, move |info| {
        *text.borrow_mut() = sysinfo::as_text(&info);
        ui::clear(&groups);
        for (title, rows) in &info {
            let (outer, inner) = ui::group(title);
            inner.append(&ui::table(rows));
            groups.append(&outer);
        }
    });
}

/// Copy the loaded text to clipboard
fn copy(copy_btn: &gtk::Button, text: &str) {
    copy_btn.clipboard().set_text(text);
}

/// Builds UI
fn build(_win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page, header) = ui::page(
        "About this computer",
        "Hardware and system parameters."
    );

    let text = Rc::new(RefCell::new(String::new()));
    let groups = gtk::Box::new(gtk::Orientation::Vertical, 14);

    let refresh = {
        // the closure gets its own handles; the originals are still used below
        let (groups, text) = (groups.clone(), text.clone());
        ui::button(
            "Refresh",
            ui::ButtonKind::Normal,
            move |b| load(b, &groups, &text))
    };

    header.append(&refresh);
    header.append(&{
        let text = text.clone();
        ui::button("Copy",
        ui::ButtonKind::Normal,
        move |b| copy(b, &text.borrow()))
    });
    page.append(&groups);
    // the page is built when it is first shown: collect now
    load(&refresh, &groups, &text);

    scroll.upcast()
}
