//! Appearance page: pick the system theme (dark, light or your own palette) and
//! make your own palettes. Apply recolours the whole PivOS desktop at once.

use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use super::Page;
use crate::theme::{self, Palette, Rgb, Tokens, ROLES};
use crate::ui;

pub const PAGE: Page = Page {
    id: "appearance",
    title: "Appearance",
    section: super::Section::Desktop,
    icon: "preferences-color-symbolic",
    keywords: &[
        "Theme", "Dark", "Light", "Dark mode", "Colours", "Colors", "Palette", "Accent",
        "Background colour", "Custom theme", "Window colours", "Panel", "Terminal colours",
        "Vzhled", "Motiv", "Tmavý", "Světlý", "Barvy", "Paleta", "Barva pozadí", "Vlastní",
    ],
    available: super::always,
    build,
};

struct Ui {
    win: gtk::ApplicationWindow,
    palettes: RefCell<Vec<(Palette, bool)>>, // (palette, is custom)
    selected: RefCell<String>,
    applied: RefCell<String>,
    cards: gtk::FlowBox,
    edit: gtk::Button,
    delete: gtk::Button,
    status: gtk::Label,
    hint: gtk::Label,
}

fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page) = ui::page(
        "Appearance",
        "One palette colours the whole PivOS desktop: windows, panel, launcher, terminal, \
         background and this app. Other applications follow light or dark and the nearest accent.",
    );
    let ui = Rc::new(Ui {
        win: win.clone(),
        palettes: RefCell::new(Vec::new()),
        selected: RefCell::new(String::new()),
        applied: RefCell::new(String::new()),
        cards: gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .column_spacing(12)
            .row_spacing(12)
            .homogeneous(true)
            .min_children_per_line(2)
            .max_children_per_line(4)
            .build(),
        edit: gtk::Button::with_label("Edit…"),
        delete: gtk::Button::with_label("Delete"),
        status: gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).visible(false).build(),
        hint: gtk::Label::builder().xalign(0.0).wrap(true).build(),
    });
    ui.hint.add_css_class("warning-text");

    let (g, inner) = ui::group("Theme");
    inner.append(&ui.cards);
    inner.append(&ui.hint);
    let tools = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let new = gtk::Button::with_label("New palette…");
    new.set_tooltip_text(Some("Start from the selected palette"));
    tools.append(&new);
    tools.append(&ui.edit);
    let import = gtk::Button::with_label("Import…");
    import.set_tooltip_text(Some("Add a palette from a .json file"));
    let export = gtk::Button::with_label("Export…");
    export.set_tooltip_text(Some("Save the selected palette as a .json file to share it"));
    tools.append(&import);
    tools.append(&export);
    ui.delete.add_css_class("destructive-action");
    ui.delete.set_margin_start(24);
    tools.append(&ui.delete);
    inner.append(&tools);
    page.append(&g);

    let footer = ui::footer();
    let apply = gtk::Button::with_label("Apply");
    apply.add_css_class("suggested-action");
    footer.append(&apply);
    footer.append(&ui.status);

    *ui.applied.borrow_mut() = theme::current().name;
    *ui.selected.borrow_mut() = ui.applied.borrow().clone();
    load(&ui);

    {
        let ui = ui.clone();
        import.connect_clicked(move |_| import_dialog(&ui));
    }
    {
        let ui = ui.clone();
        export.connect_clicked(move |_| export_dialog(&ui));
    }
    {
        let ui = ui.clone();
        new.connect_clicked(move |_| {
            let mut p = selected_palette(&ui);
            p.name = unique_name(&ui, &format!("{} copy", p.name));
            editor(&ui, p, None);
        });
    }
    {
        let ui = ui.clone();
        ui.edit.clone().connect_clicked(move |_| {
            let p = selected_palette(&ui);
            let old = p.name.clone();
            editor(&ui, p, Some(old));
        });
    }
    {
        let ui = ui.clone();
        ui.delete.clone().connect_clicked(move |_| {
            let name = ui.selected.borrow().clone();
            match theme::delete_custom(&name) {
                Ok(()) => {
                    ui::log(ui::Event::Warn, &format!("Palette \"{name}\" deleted"));
                    *ui.selected.borrow_mut() = ui.applied.borrow().clone();
                    load(&ui);
                }
                Err(e) => ui::set_status(&ui.status, &e, true),
            }
        });
    }
    {
        let ui = ui.clone();
        apply.connect_clicked(move |b| {
            let p = selected_palette(&ui);
            b.set_sensitive(false);
            ui::set_status(&ui.status, "Applying…", false);
            let (u, b) = (ui.clone(), b.clone());
            let name = p.name.clone();
            ui::bg(move || theme::apply(&p), move |r| {
                b.set_sensitive(true);
                match r {
                    Ok(notes) => {
                        ui::reload_theme();
                        u.win.queue_draw();
                        *u.applied.borrow_mut() = name.clone();
                        ui::set_status(&u.status, "", false);
                        ui::log(ui::Event::Ok, &format!("Theme \"{name}\" applied to the desktop"));
                        for n in notes {
                            ui::log(ui::Event::Warn, &n);
                        }
                        load(&u);
                    }
                    Err(e) => ui::set_status(&u.status, &e, true),
                }
            });
        });
    }
    ui::with_footer(&scroll, &footer)
}

fn selected_palette(ui: &Ui) -> Palette {
    let name = ui.selected.borrow().clone();
    ui.palettes
        .borrow()
        .iter()
        .find(|(p, _)| p.name == name)
        .map(|(p, _)| p.clone())
        .unwrap_or_else(theme::current)
}

fn unique_name(ui: &Ui, base: &str) -> String {
    let taken = |n: &str| ui.palettes.borrow().iter().any(|(p, _)| p.name.eq_ignore_ascii_case(n));
    if !taken(base) {
        return base.to_string();
    }
    (2..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).unwrap()
}

fn load(ui: &Rc<Ui>) {
    let mut all: Vec<(Palette, bool)> = theme::builtin().into_iter().map(|p| (p, false)).collect();
    all.extend(theme::custom().into_iter().map(|p| (p, true)));
    // an applied palette that was deleted or edited elsewhere still shows
    let applied = theme::current();
    if !all.iter().any(|(p, _)| p.name == applied.name) {
        all.push((applied, false));
    }
    *ui.palettes.borrow_mut() = all;

    while let Some(c) = ui.cards.first_child() {
        ui.cards.remove(&c);
    }
    let selected = ui.selected.borrow().clone();
    let applied = ui.applied.borrow().clone();
    for (p, _) in ui.palettes.borrow().iter() {
        ui.cards.append(&card(ui, p, p.name == selected, p.name == applied));
    }
    // clicking a card only selects it: say so until Apply
    let never = !theme::is_applied();
    let text = if never {
        "No theme is applied on this system yet: window frames, the panel and the terminal use \
         their own default look. Press Apply to use the selected palette everywhere."
            .to_string()
    } else if selected != applied {
        format!("\"{selected}\" is selected but not in use: press Apply.")
    } else {
        String::new()
    };
    ui.hint.set_text(&text);
    ui.hint.set_visible(!text.is_empty());
    let custom = ui.palettes.borrow().iter().any(|(p, c)| *c && p.name == selected);
    ui.edit.set_sensitive(custom);
    ui.delete.set_sensitive(custom && selected != applied);
    ui.edit.set_tooltip_text(Some(if custom { "Edit this palette" } else { "Built-in palettes cannot be changed: make a new one" }));
}

/// A palette as a small window: ground, a panel, text, an accent button and the state colours.
fn preview(p: &Palette, height: i32) -> gtk::DrawingArea {
    let t = Tokens::from(p);
    let area = gtk::DrawingArea::builder().content_height(height).hexpand(true).build();
    area.set_draw_func(move |_, cr, w, h| {
        let (w, h) = (w as f64, h as f64);
        let set = |c: Rgb| cr.set_source_rgb(c.0, c.1, c.2);
        set(t.ground);
        let _ = cr.paint();
        // active window title bar with its title and close button
        set(t.title_bg);
        cr.rectangle(0.0, 0.0, w, 14.0);
        let _ = cr.fill();
        set(t.title_fg);
        cr.rectangle(w / 2.0 - 18.0, 5.0, 36.0, 4.0);
        let _ = cr.fill();
        cr.rectangle(w - 12.0, 4.0, 6.0, 6.0);
        let _ = cr.fill();
        // panel with two text lines
        set(t.panel);
        cr.rectangle(10.0, 22.0, w - 20.0, h - 56.0);
        let _ = cr.fill();
        set(t.seam);
        cr.set_line_width(1.0);
        cr.rectangle(10.5, 22.5, w - 21.0, h - 57.0);
        let _ = cr.stroke();
        set(t.text);
        cr.rectangle(20.0, 32.0, (w - 40.0) * 0.55, 5.0);
        let _ = cr.fill();
        set(t.muted);
        cr.rectangle(20.0, 44.0, (w - 40.0) * 0.35, 4.0);
        let _ = cr.fill();
        // accent button and value
        set(t.primary);
        cr.rectangle(w - 64.0, 31.0, 44.0, 18.0);
        let _ = cr.fill();
        set(t.on_primary);
        cr.rectangle(w - 54.0, 38.0, 24.0, 4.0);
        let _ = cr.fill();
        // state chips along the bottom
        let chips = [t.success, t.warning, t.danger, t.values, t.keyword];
        for (i, c) in chips.iter().enumerate() {
            set(*c);
            cr.rectangle(10.0 + i as f64 * 22.0, h - 24.0, 16.0, 14.0);
            let _ = cr.fill();
        }
    });
    area
}

fn card(ui: &Rc<Ui>, p: &Palette, selected: bool, applied: bool) -> gtk::Button {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
    frame.add_css_class("swatch");
    frame.set_overflow(gtk::Overflow::Hidden);
    frame.append(&preview(p, 96));
    b.append(&frame);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.append(&gtk::Label::builder().label(&p.name).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build());
    let kind = gtk::Label::new(Some(if applied {
        "in use"
    } else if p.dark {
        "dark"
    } else {
        "light"
    }));
    kind.add_css_class("mono");
    kind.add_css_class(if applied { "ok-text" } else { "dim-label" });
    kind.add_css_class("caption");
    row.append(&kind);
    b.append(&row);
    let button = gtk::Button::builder().child(&b).build();
    button.add_css_class("palette-card");
    if selected {
        button.add_css_class("selected");
    }
    button.set_tooltip_text(Some(&format!("{} ({})", p.name, if p.dark { "dark" } else { "light" })));
    let ui = ui.clone();
    let name = p.name.clone();
    button.connect_clicked(move |_| {
        *ui.selected.borrow_mut() = name.clone();
        load(&ui);
    });
    button
}

/// New or edited palette: name, dark/light, a colour per role, preview and contrast checks.
fn editor(ui: &Rc<Ui>, palette: Palette, replaces: Option<String>) {
    let dialog = gtk::Window::builder()
        .title(if replaces.is_some() { "Edit palette" } else { "New palette" })
        .transient_for(&ui.win)
        .modal(true)
        .default_width(460)
        .resizable(false)
        .build();
    let body = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(16)
        .margin_bottom(16)
        .margin_start(16)
        .margin_end(16)
        .build();
    let state = Rc::new(RefCell::new(palette));
    let preview_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    preview_box.add_css_class("swatch");
    preview_box.set_overflow(gtk::Overflow::Hidden);
    let warnings = gtk::Label::builder().xalign(0.0).wrap(true).visible(false).build();
    warnings.add_css_class("warning-text");
    let refresh = {
        let state = state.clone();
        let preview_box = preview_box.clone();
        let warnings = warnings.clone();
        move || {
            while let Some(c) = preview_box.first_child() {
                preview_box.remove(&c);
            }
            let p = state.borrow().clone();
            preview_box.append(&preview(&p, 110));
            let w = Tokens::from(&p).warnings();
            warnings.set_visible(!w.is_empty());
            warnings.set_text(&w.join("\n"));
        }
    };

    let name = gtk::Entry::builder().text(&state.borrow().name).hexpand(true).build();
    body.append(&ui::row("Name", &name));
    let kind = gtk::DropDown::from_strings(&["Dark", "Light"]);
    kind.set_selected(if state.borrow().dark { 0 } else { 1 });
    {
        let state = state.clone();
        let refresh = refresh.clone();
        kind.connect_selected_notify(move |k| {
            state.borrow_mut().dark = k.selected() == 0;
            refresh();
        });
    }
    body.append(&ui::row("Kind (other apps follow it)", &kind));

    // active window title bar: like the background, the accent, or its own colour
    let title_kind = gtk::DropDown::from_strings(&["Background", "Accent", "Own colour"]);
    let title_color = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().with_alpha(false).build()));
    {
        let tb = state.borrow().titlebar.clone();
        title_kind.set_selected(match tb.as_str() {
            "background" => 0,
            "accent" => 1,
            _ => 2,
        });
        let start = if tb.starts_with('#') { tb } else { state.borrow().accent.clone() };
        if let Ok(c) = gtk::gdk::RGBA::parse(&start) {
            title_color.set_rgba(&c);
        }
        title_color.set_visible(title_kind.selected() == 2);
    }
    let set_title = {
        let state = state.clone();
        let refresh = refresh.clone();
        let title_kind = title_kind.clone();
        let title_color = title_color.clone();
        move || {
            title_color.set_visible(title_kind.selected() == 2);
            let c = title_color.rgba();
            state.borrow_mut().titlebar = match title_kind.selected() {
                0 => "background".into(),
                1 => "accent".into(),
                _ => Rgb(c.red() as f64, c.green() as f64, c.blue() as f64).hex(),
            };
            refresh();
        }
    };
    {
        let set_title = set_title.clone();
        title_kind.connect_selected_notify(move |_| set_title());
    }
    title_color.connect_rgba_notify(move |_| set_title());
    let title_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    title_row.append(&title_kind);
    title_row.append(&title_color);
    body.append(&ui::row("Active window title bar", &title_row));

    let grid = gtk::Grid::builder().row_spacing(8).column_spacing(16).build();
    for (i, (role, label)) in ROLES.iter().enumerate() {
        let button = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().with_alpha(false).build()));
        if let Ok(c) = gtk::gdk::RGBA::parse(state.borrow().get(role)) {
            button.set_rgba(&c);
        }
        let state = state.clone();
        let refresh = refresh.clone();
        button.connect_rgba_notify(move |b| {
            let c = b.rgba();
            let hex = Rgb(c.red() as f64, c.green() as f64, c.blue() as f64).hex();
            state.borrow_mut().set(role, hex);
            refresh();
        });
        let l = gtk::Label::builder().label(*label).xalign(0.0).hexpand(true).build();
        let (col, row) = ((i % 2) as i32 * 2, (i / 2) as i32);
        grid.attach(&l, col, row, 1, 1);
        grid.attach(&button, col + 1, row, 1, 1);
    }
    body.append(&grid);
    body.append(&preview_box);
    body.append(&warnings);

    let buttons = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
    let cancel = gtk::Button::with_label("Cancel");
    let save = gtk::Button::with_label("Save");
    save.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&save);
    body.append(&buttons);
    dialog.set_child(Some(&body));
    refresh();

    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    {
        let ui = ui.clone();
        let dialog = dialog.clone();
        save.connect_clicked(move |_| {
            let mut p = state.borrow().clone();
            p.name = name.text().trim().to_string();
            if p.name.is_empty() {
                name.grab_focus();
                return;
            }
            let builtin_name = theme::builtin().iter().any(|b| b.name.eq_ignore_ascii_case(&p.name));
            let clash = replaces.as_deref().map_or(true, |old| !old.eq_ignore_ascii_case(&p.name))
                && ui.palettes.borrow().iter().any(|(q, _)| q.name.eq_ignore_ascii_case(&p.name));
            if builtin_name || clash {
                ui::set_status(&ui.status, &format!("A palette called \"{}\" already exists.", p.name), true);
                return;
            }
            if let Some(old) = &replaces {
                if *old != p.name {
                    let _ = theme::delete_custom(old);
                }
            }
            match theme::save_custom(&p) {
                Ok(()) => {
                    ui::log(ui::Event::Info, &format!("Palette \"{}\" saved; Apply to use it", p.name));
                    *ui.selected.borrow_mut() = p.name.clone();
                    load(&ui);
                    dialog.close();
                }
                Err(e) => ui::set_status(&ui.status, &e, true),
            }
        });
    }
    dialog.present();
}

fn json_filter() -> gtk::gio::ListStore {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("PivOS palette (*.json)"));
    filter.add_pattern("*.json");
    let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    filters
}

fn import_dialog(ui: &Rc<Ui>) {
    let dialog = gtk::FileDialog::builder()
        .title("Import a palette")
        .filters(&json_filter())
        .build();
    let ui = ui.clone();
    dialog.open(Some(&ui.win.clone()), gtk::gio::Cancellable::NONE, move |r| {
        let Ok(file) = r else { return };
        let Some(path) = file.path() else { return };
        match theme::import(&path) {
            Ok(p) => {
                ui::log(ui::Event::Ok, &format!("Palette \"{}\" imported; Apply to use it", p.name));
                *ui.selected.borrow_mut() = p.name;
                load(&ui);
            }
            Err(e) => ui::set_status(&ui.status, &e, true),
        }
    });
}

fn export_dialog(ui: &Rc<Ui>) {
    let p = selected_palette(ui);
    let file_name = format!(
        "{}.json",
        p.name.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '-' }).collect::<String>()
    );
    let dialog = gtk::FileDialog::builder()
        .title("Export the palette")
        .initial_name(file_name)
        .filters(&json_filter())
        .build();
    let ui = ui.clone();
    dialog.save(Some(&ui.win.clone()), gtk::gio::Cancellable::NONE, move |r| {
        let Ok(file) = r else { return };
        let Some(path) = file.path() else { return };
        match theme::export(&p, &path) {
            Ok(()) => ui::log(ui::Event::Ok, &format!("Palette \"{}\" exported to {}", p.name, path.display())),
            Err(e) => ui::set_status(&ui.status, &e, true),
        }
    });
}
