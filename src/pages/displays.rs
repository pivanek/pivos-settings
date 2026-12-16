//! Displays page: arrange displays by dragging, set mode, rotation, scale, VRR and
//! the X11 primary display. Apply asks for confirmation and reverts after 15 s,
//! so a black screen never sticks; kept changes are saved for the next login.

use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::Page;
use crate::displays::{self, Config, Output, OutputConf, TRANSFORMS};
use crate::{labwc, theme, ui, xprimary};

pub const PAGE: Page = Page {
    id: "displays",
    title: "Displays",
    section: super::Section::Desktop,
    icon: "video-display-symbolic",
    keywords: &[
        "Monitor", "Screen", "Resolution", "Refresh rate", "Hz", "Rotation", "Portrait",
        "Scale", "Zoom", "Position", "Arrange", "Layout", "Adaptive sync", "VRR", "FreeSync",
        "G-Sync", "Primary display for games", "Turn off display",
        "Obrazovka", "Rozlišení", "Obnovovací frekvence", "Otočení", "Na výšku", "Měřítko",
        "Uspořádání", "Hlavní monitor", "Vypnout monitor",
    ],
    available: super::always,
    build,
};

const CONFIRM_SECONDS: u32 = 15;
const SNAP_PX: f64 = 18.0; // snapping distance in screen pixels of the preview
const PREVIEW_PAD: f64 = 24.0;

/// Sets a palette colour (theme.rs) as the cairo source.
fn rgb(cr: &gtk::cairo::Context, c: theme::Rgb, a: f64) {
    cr.set_source_rgba(c.0, c.1, c.2, a);
}

/// Maps layout coordinates to the preview widget.
#[derive(Clone, Copy)]
struct View {
    scale: f64,
    off_x: f64,
    off_y: f64,
}

struct Drag {
    index: usize,
    start_x: i32,
    start_y: i32,
}

#[derive(Default)]
struct State {
    outputs: Vec<Output>,   // hardware, as the compositor reported it
    confs: Vec<OutputConf>, // edited settings, same order as outputs
    selected: usize,
}

/// The widgets and the state that functions other than `build` use, shared through `Rc`.
struct Ui {
    /// For the confirmation dialog over it.
    win: gtk::ApplicationWindow,
    /// The outputs as the compositor reports them and the settings being edited.
    state: RefCell<State>,
    updating: Cell<bool>, // set while the form is filled from the state
    /// How the preview maps the layout to its pixels (for clicks and drags).
    view: Cell<Option<View>>,
    frozen_view: Cell<Option<View>>, // kept while dragging so the preview doesn't rescale
    /// The display being dragged in the preview.
    drag: RefCell<Option<Drag>>,
    /// The resolutions of the selected display, in the order of `resolution`.
    resolutions: RefCell<Vec<(i32, i32)>>,
    /// The refresh rates of the selected resolution, in the order of `refresh`.
    rates: RefCell<Vec<f64>>,

    /// The preview: a rectangle per display, dragged to arrange them (`draw`).
    area: gtk::DrawingArea,
    /// The display the form below edits.
    output: gtk::DropDown,
    enabled: gtk::Switch,
    resolution: gtk::DropDown,
    refresh: gtk::DropDown,
    rotation: gtk::DropDown,
    scale: gtk::SpinButton,
    pos_x: gtk::SpinButton,
    pos_y: gtk::SpinButton,
    vrr: gtk::Switch,
    primary: gtk::Switch,
    /// What is wrong with the layout (overlaps, displays the mouse cannot reach).
    problems: gtk::Label,
    /// Reads the outputs from the compositor again (`load`).
    reload: gtk::Button,
    /// Applies, then asks to keep the settings (`apply`, `confirm`).
    apply: gtk::Button,
    status: ui::Status,
}

/// Builds the page: the preview, the form of the selected display, the footer.
fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let page = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(20)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .build();
    page.append(&ui::page_header(
        "Displays",
        "Drag the displays to arrange them, click one to change its settings. Apply asks for \
         confirmation and goes back after 15 seconds; kept settings are used at every login.",
    ));

    let area = gtk::DrawingArea::builder().content_height(220).hexpand(true).build();
    let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
    frame.add_css_class("group-frame");
    frame.set_overflow(gtk::Overflow::Hidden);
    frame.append(&area);
    page.append(&frame);

    let problems = gtk::Label::builder().xalign(0.0).wrap(true).visible(false).build();
    problems.add_css_class("warning-text");
    page.append(&problems);

    let spin = |min: f64, max: f64, step: f64, digits: u32| {
        let s = gtk::SpinButton::with_range(min, max, step);
        s.set_digits(digits);
        s
    };
    let rotation_names: Vec<&str> = TRANSFORMS.iter().map(|(_, n)| *n).collect();
    let ui = Rc::new(Ui {
        win: win.clone(),
        state: RefCell::new(State::default()),
        updating: Cell::new(false),
        view: Cell::new(None),
        frozen_view: Cell::new(None),
        drag: RefCell::new(None),
        resolutions: RefCell::new(Vec::new()),
        rates: RefCell::new(Vec::new()),
        area: area.clone(),
        output: gtk::DropDown::from_strings(&[]),
        enabled: gtk::Switch::builder().halign(gtk::Align::Start).build(),
        resolution: gtk::DropDown::from_strings(&[]),
        refresh: gtk::DropDown::from_strings(&[]),
        rotation: gtk::DropDown::from_strings(&rotation_names),
        scale: spin(0.5, 4.0, 0.25, 2),
        pos_x: spin(-16384.0, 16384.0, 10.0, 0),
        pos_y: spin(-16384.0, 16384.0, 10.0, 0),
        vrr: gtk::Switch::builder().halign(gtk::Align::Start).build(),
        primary: gtk::Switch::builder().halign(gtk::Align::Start).build(),
        problems,
        reload: gtk::Button::with_mnemonic("_Reload"),
        apply: ui::styled_button("_Apply", ui::ButtonKind::Suggested),
        status: ui::Status::new(),
    });

    // ---- form ----
    let grid = gtk::Grid::builder().row_spacing(8).column_spacing(24).hexpand(true).build();
    let mut row = 0;
    let mut add = |label: &str, w: &gtk::Widget| {
        let l = gtk::Label::builder().label(label).xalign(0.0).hexpand(true).build();
        grid.attach(&l, 0, row, 1, 1);
        grid.attach(w, 1, row, 1, 1);
        row += 1;
    };
    add("Display", ui.output.upcast_ref());
    add("On", ui.enabled.upcast_ref());
    add("Resolution", ui.resolution.upcast_ref());
    add("Refresh rate", ui.refresh.upcast_ref());
    add("Rotation", ui.rotation.upcast_ref());
    add("Scale", ui.scale.upcast_ref());
    let pos = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    pos.append(&gtk::Label::new(Some("X")));
    pos.append(&ui.pos_x);
    pos.append(&gtk::Label::new(Some("Y")));
    pos.append(&ui.pos_y);
    add("Position", pos.upcast_ref());
    add("Adaptive sync (VRR)", ui.vrr.upcast_ref());
    add("Primary display for games (X11)", ui.primary.upcast_ref());
    // measurements read as data
    for w in [ui.resolution.upcast_ref::<gtk::Widget>(), ui.refresh.upcast_ref()] {
        w.add_css_class("value");
    }
    let (g, inner) = ui::group("Selected display");
    inner.append(&grid);
    page.append(&g);

    let footer = ui::footer();
    footer.append(&ui.reload);
    footer.append(&ui.apply);
    footer.append(ui.status.widget());

    connect(&ui);
    load(&ui);

    let scroll = gtk::ScrolledWindow::builder()
        .child(&page)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .build();
    ui::with_footer(&scroll, &footer)
}

/// Reads the outputs from the compositor; the primary flag from the saved
/// layout, or from Xwayland when nothing is saved.
fn load(ui: &Rc<Ui>) {
    let outputs = match displays::query() {
        Ok(o) => o,
        Err(e) => {
            ui.status.error(&e);
            Vec::new()
        }
    };
    let mut confs: Vec<OutputConf> = outputs.iter().map(Output::to_conf).collect();
    let saved_primary = displays::load_config()
        .ok()
        .flatten()
        .and_then(|cfg| {
            let (matched, _) = displays::match_saved(&cfg.outputs, &outputs);
            matched.into_iter().find(|c| c.primary).map(|c| c.name)
        });
    let primary = saved_primary.or_else(|| xprimary::get().ok().and_then(|(p, _)| p));
    for c in &mut confs {
        c.primary = primary.as_deref() == Some(c.name.as_str());
    }
    {
        let mut st = ui.state.borrow_mut();
        st.selected = st.selected.min(outputs.len().saturating_sub(1));
        st.outputs = outputs;
        st.confs = confs;
    }
    let names: Vec<String> = ui.state.borrow().outputs.iter().map(Output::label).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    ui.updating.set(true);
    ui.output.set_model(Some(&gtk::StringList::new(&names)));
    ui.updating.set(false);
    fill_form(ui);
}

/// Fills the form from the selected output.
fn fill_form(ui: &Rc<Ui>) {
    ui.updating.set(true);
    let st = ui.state.borrow();
    let has = !st.outputs.is_empty();
    for w in [
        ui.output.upcast_ref::<gtk::Widget>(),
        ui.enabled.upcast_ref(),
        ui.resolution.upcast_ref(),
        ui.refresh.upcast_ref(),
        ui.rotation.upcast_ref(),
        ui.scale.upcast_ref(),
        ui.pos_x.upcast_ref(),
        ui.pos_y.upcast_ref(),
        ui.vrr.upcast_ref(),
        ui.primary.upcast_ref(),
        ui.apply.upcast_ref(),
    ] {
        w.set_sensitive(has);
    }
    if has {
        let i = st.selected;
        let o = &st.outputs[i];
        let c = &st.confs[i];
        ui.output.set_selected(i as u32);
        ui.enabled.set_active(c.enabled);

        // resolutions in the compositor's order (preferred first), without duplicates
        let mut res: Vec<(i32, i32)> = Vec::new();
        for m in &o.modes {
            if !res.contains(&(m.width, m.height)) {
                res.push((m.width, m.height));
            }
        }
        let pref = o.preferred_mode().map(|m| (m.width, m.height));
        let labels: Vec<String> = res
            .iter()
            .map(|&(w, h)| {
                if Some((w, h)) == pref {
                    format!("{w} × {h} (native)")
                } else {
                    format!("{w} × {h}")
                }
            })
            .collect();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        ui.resolution.set_model(Some(&gtk::StringList::new(&labels)));
        if let Some(p) = res.iter().position(|&r| r == (c.width, c.height)) {
            ui.resolution.set_selected(p as u32);
        }
        *ui.resolutions.borrow_mut() = res;
        drop(st);
        fill_rates(ui);
        let st = ui.state.borrow();
        let c = &st.confs[i];

        let t = TRANSFORMS.iter().position(|(t, _)| *t == c.transform).unwrap_or(0);
        ui.rotation.set_selected(t as u32);
        ui.scale.set_value(c.scale);
        ui.pos_x.set_value(c.x as f64);
        ui.pos_y.set_value(c.y as f64);
        ui.vrr.set_active(c.adaptive_sync);
        ui.primary.set_active(c.primary);
        for w in [
            ui.resolution.upcast_ref::<gtk::Widget>(),
            ui.refresh.upcast_ref(),
            ui.rotation.upcast_ref(),
            ui.scale.upcast_ref(),
            ui.pos_x.upcast_ref(),
            ui.pos_y.upcast_ref(),
            ui.vrr.upcast_ref(),
            ui.primary.upcast_ref(),
        ] {
            w.set_sensitive(c.enabled);
        }
    }
    ui.updating.set(false);
    changed(ui);
}

/// Refresh rates of the selected resolution, highest first.
fn fill_rates(ui: &Rc<Ui>) {
    let st = ui.state.borrow();
    let i = st.selected;
    let c = &st.confs[i];
    let mut rates: Vec<f64> = st.outputs[i]
        .modes
        .iter()
        .filter(|m| m.width == c.width && m.height == c.height)
        .map(|m| m.refresh)
        .collect();
    rates.sort_by(|a, b| b.total_cmp(a));
    let labels: Vec<String> = rates.iter().map(|r| format!("{r:.2} Hz")).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let was = ui.updating.replace(true);
    ui.refresh.set_model(Some(&gtk::StringList::new(&labels)));
    if let Some(p) = rates.iter().position(|r| (r - c.refresh).abs() < 0.01) {
        ui.refresh.set_selected(p as u32);
    }
    ui.updating.set(was);
    *ui.rates.borrow_mut() = rates;
}

/// After any edit: redraw and re-check the layout.
fn changed(ui: &Rc<Ui>) {
    ui.area.queue_draw();
    let problems = displays::layout_problems(&ui.state.borrow().confs);
    ui.problems.set_visible(!problems.is_empty());
    ui.problems.set_text(&problems.iter().map(|p| format!("⚠ {p}")).collect::<Vec<_>>().join("\n"));
}

/// Edits the selected output's settings from a form handler.
fn edit(ui: &Rc<Ui>, f: impl FnOnce(&mut OutputConf)) {
    if ui.updating.get() {
        return;
    }
    {
        let mut st = ui.state.borrow_mut();
        let i = st.selected;
        if let Some(c) = st.confs.get_mut(i) {
            f(c);
        }
    }
    changed(ui);
}

/// What the page does: each form control edits the selected display (`edit`), Reload,
/// Apply, and drawing and dragging in the preview.
fn connect(ui: &Rc<Ui>) {
    let u = ui.clone();
    ui.output.connect_selected_notify(move |dd| {
        if u.updating.get() || dd.selected() == gtk::INVALID_LIST_POSITION {
            return;
        }
        u.state.borrow_mut().selected = dd.selected() as usize;
        fill_form(&u);
    });
    let u = ui.clone();
    ui.enabled.connect_active_notify(move |s| {
        let on = s.is_active();
        edit(&u, |c| c.enabled = on);
        if !u.updating.get() {
            fill_form(&u); // enable/disable the other controls
        }
    });
    let u = ui.clone();
    ui.resolution.connect_selected_notify(move |dd| {
        let Some(&(w, h)) = u.resolutions.borrow().get(dd.selected() as usize) else {
            return;
        };
        if u.updating.get() {
            return;
        }
        // new resolution: its highest refresh rate
        let max = {
            let st = u.state.borrow();
            st.outputs[st.selected].max_refresh(w, h).unwrap_or(60.0)
        };
        edit(&u, |c| {
            c.width = w;
            c.height = h;
            c.refresh = max;
        });
        fill_rates(&u);
    });
    let u = ui.clone();
    ui.refresh.connect_selected_notify(move |dd| {
        let Some(&r) = u.rates.borrow().get(dd.selected() as usize) else {
            return;
        };
        edit(&u, |c| c.refresh = r);
    });
    let u = ui.clone();
    ui.rotation.connect_selected_notify(move |dd| {
        let Some((t, _)) = TRANSFORMS.get(dd.selected() as usize) else {
            return;
        };
        edit(&u, |c| c.transform = t.to_string());
    });
    let u = ui.clone();
    ui.scale.connect_value_changed(move |s| {
        let v = s.value();
        edit(&u, |c| c.scale = v);
    });
    let u = ui.clone();
    ui.pos_x.connect_value_changed(move |s| {
        let v = s.value() as i32;
        edit(&u, |c| c.x = v);
    });
    let u = ui.clone();
    ui.pos_y.connect_value_changed(move |s| {
        let v = s.value() as i32;
        edit(&u, |c| c.y = v);
    });
    let u = ui.clone();
    ui.vrr.connect_active_notify(move |s| {
        let v = s.is_active();
        edit(&u, |c| c.adaptive_sync = v);
    });
    let u = ui.clone();
    ui.primary.connect_active_notify(move |b| {
        if u.updating.get() {
            return;
        }
        // only one primary display
        let on = b.is_active();
        let mut st = u.state.borrow_mut();
        let sel = st.selected;
        for (i, c) in st.confs.iter_mut().enumerate() {
            c.primary = on && i == sel;
        }
        drop(st);
        changed(&u);
    });

    let u = ui.clone();
    ui.reload.connect_clicked(move |_| {
        u.status.clear();
        load(&u);
    });
    let u = ui.clone();
    ui.apply.connect_clicked(move |_| apply(&u));

    // ---- preview ----
    let u = ui.clone();
    ui.area.set_draw_func(move |area, cr, w, h| draw(&u, area, cr, w as f64, h as f64));

    let drag = gtk::GestureDrag::new();
    let u = ui.clone();
    drag.connect_drag_begin(move |_, x, y| drag_begin(&u, x, y));
    let u = ui.clone();
    drag.connect_drag_update(move |_, dx, dy| drag_update(&u, dx, dy));
    let u = ui.clone();
    drag.connect_drag_end(move |_, _, _| {
        u.drag.borrow_mut().take();
        u.frozen_view.set(None);
        changed(&u);
    });
    ui.area.add_controller(drag);
}

// ---- preview drawing and dragging ----

/// Where `c` is in the layout and how big: (x, y, width, height) in logical pixels.
fn rect(c: &OutputConf) -> (f64, f64, f64, f64) {
    let (w, h) = c.logical_size();
    (c.x as f64, c.y as f64, w as f64, h as f64)
}

/// The scale and offset that fit all displays that are on into a preview of `w` × `h`.
fn compute_view(confs: &[OutputConf], w: f64, h: f64) -> Option<View> {
    let on: Vec<_> = confs.iter().filter(|c| c.enabled).map(rect).collect();
    if on.is_empty() {
        return None;
    }
    let min_x = on.iter().map(|r| r.0).fold(f64::MAX, f64::min);
    let min_y = on.iter().map(|r| r.1).fold(f64::MAX, f64::min);
    let max_x = on.iter().map(|r| r.0 + r.2).fold(f64::MIN, f64::max);
    let max_y = on.iter().map(|r| r.1 + r.3).fold(f64::MIN, f64::max);
    let (bw, bh) = ((max_x - min_x).max(1.0), (max_y - min_y).max(1.0));
    let scale = ((w - 2.0 * PREVIEW_PAD) / bw).min((h - 2.0 * PREVIEW_PAD) / bh).max(0.001);
    Some(View {
        scale,
        off_x: (w - bw * scale) / 2.0 - min_x * scale,
        off_y: (h - bh * scale) / 2.0 - min_y * scale,
    })
}

/// Draws the preview: a rectangle per display, the selected one highlighted.
fn draw(ui: &Rc<Ui>, area: &gtk::DrawingArea, cr: &gtk::cairo::Context, w: f64, h: f64) {
    let st = ui.state.borrow();
    let view = ui.frozen_view.get().or_else(|| compute_view(&st.confs, w, h));
    ui.view.set(view);
    let _ = area;
    let t = theme::tokens();
    // the layout canvas: ground with a 1 px dot grid every 24 px
    rgb(cr, t.ground, 1.0);
    let _ = cr.paint();
    rgb(cr, t.seam, 1.0);
    let mut gx = 12.0;
    while gx < w {
        let mut gy = 12.0;
        while gy < h {
            cr.rectangle(gx, gy, 1.0, 1.0);
            gy += 24.0;
        }
        gx += 24.0;
    }
    let _ = cr.fill();
    let Some(v) = view else {
        rgb(cr, t.muted, 1.0);
        cr.select_font_face("Adwaita Sans", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Normal);
        cr.set_font_size(13.0);
        cr.move_to(PREVIEW_PAD, h / 2.0);
        let _ = cr.show_text(if st.outputs.is_empty() { "No displays found" } else { "All displays are off" });
        return;
    };
    for (i, c) in st.confs.iter().enumerate().filter(|(_, c)| c.enabled) {
        let (x, y, rw, rh) = rect(c);
        let (sx, sy, sw, sh) = (v.off_x + x * v.scale, v.off_y + y * v.scale, rw * v.scale, rh * v.scale);
        let selected = i == st.selected;
        rgb(cr, if selected { t.elevated } else { t.panel }, 1.0);
        cr.rectangle(sx + 1.0, sy + 1.0, sw - 2.0, sh - 2.0);
        let _ = cr.fill_preserve();
        rgb(cr, if selected { t.keyword } else { t.seam_hi }, 1.0);
        cr.set_line_width(if selected { 2.0 } else { 1.0 });
        let _ = cr.stroke();

        // labels, centered
        let lines = [
            c.name.clone(),
            format!("{}×{}", c.width, c.height),
            format!("{:.0} Hz", c.refresh),
            if c.primary { "primary for games".into() } else { String::new() },
        ];
        cr.select_font_face("Adwaita Mono", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Bold);
        let mut ty = sy + sh / 2.0 - 22.0;
        for (n, line) in lines.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
            let size = if n == 0 { 14.0 } else { 11.0 };
            cr.set_font_size(size);
            // shrink to fit narrow (portrait) displays
            if let Ok(ext) = cr.text_extents(line) {
                if ext.width() > sw - 8.0 {
                    cr.set_font_size((size * (sw - 8.0) / ext.width()).max(9.0));
                }
            }
            // name in text colour (keyword blue when selected), mode muted, primary in green
            match n {
                0 => rgb(cr, if selected { t.keyword } else { t.text }, 1.0),
                1 | 2 => rgb(cr, t.muted, 1.0),
                _ => rgb(cr, t.success, 1.0),
            }
            if let Ok(ext) = cr.text_extents(line) {
                cr.move_to(sx + (sw - ext.width()) / 2.0, ty);
                let _ = cr.show_text(line);
            }
            ty += 17.0;
            cr.select_font_face("Adwaita Mono", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Normal);
        }
    }
}

/// A press in the preview: selects the display under it and starts dragging it.
fn drag_begin(ui: &Rc<Ui>, x: f64, y: f64) {
    let Some(v) = ui.view.get() else { return };
    let hit = {
        let st = ui.state.borrow();
        st.confs.iter().enumerate().filter(|(_, c)| c.enabled).find_map(|(i, c)| {
            let (rx, ry, rw, rh) = rect(c);
            let (sx, sy) = (v.off_x + rx * v.scale, v.off_y + ry * v.scale);
            (x >= sx && x <= sx + rw * v.scale && y >= sy && y <= sy + rh * v.scale).then_some(i)
        })
    };
    let Some(i) = hit else { return };
    let (sx, sy) = {
        let mut st = ui.state.borrow_mut();
        st.selected = i;
        (st.confs[i].x, st.confs[i].y)
    };
    *ui.drag.borrow_mut() = Some(Drag { index: i, start_x: sx, start_y: sy });
    ui.frozen_view.set(Some(v));
    fill_form(ui);
}

/// Moves the dragged display, snapped to the edges of the others.
fn drag_update(ui: &Rc<Ui>, dx: f64, dy: f64) {
    let Some(v) = ui.frozen_view.get() else { return };
    let (i, nx, ny) = {
        let d = ui.drag.borrow();
        let Some(d) = d.as_ref() else { return };
        let st = ui.state.borrow();
        let x = d.start_x as f64 + dx / v.scale;
        let y = d.start_y as f64 + dy / v.scale;
        let (x, y) = snap(&st.confs, d.index, x, y, SNAP_PX / v.scale);
        (d.index, x.round() as i32, y.round() as i32)
    };
    {
        let mut st = ui.state.borrow_mut();
        st.confs[i].x = nx;
        st.confs[i].y = ny;
    }
    ui.updating.set(true);
    ui.pos_x.set_value(nx as f64);
    ui.pos_y.set_value(ny as f64);
    ui.updating.set(false);
    changed(ui);
}

/// Snaps a dragged display to the edges of the others (side by side or aligned).
fn snap(confs: &[OutputConf], index: usize, x: f64, y: f64, threshold: f64) -> (f64, f64) {
    let (_, _, w, h) = rect(&confs[index]);
    let (mut best_x, mut best_dx) = (x, threshold);
    let (mut best_y, mut best_dy) = (y, threshold);
    for (j, c) in confs.iter().enumerate() {
        if j == index || !c.enabled {
            continue;
        }
        let (ox, oy, ow, oh) = rect(c);
        for cand in [ox - w, ox + ow, ox, ox + ow - w] {
            if (cand - x).abs() < best_dx {
                best_dx = (cand - x).abs();
                best_x = cand;
            }
        }
        for cand in [oy - h, oy + oh, oy, oy + oh - h] {
            if (cand - y).abs() < best_dy {
                best_dy = (cand - y).abs();
                best_y = cand;
            }
        }
    }
    (best_x, best_y)
}

// ---- apply with confirmation ----

/// Apply: tests the settings with the compositor, applies them and asks to keep them.
fn apply(ui: &Rc<Ui>) {
    let new = ui.state.borrow().confs.clone();
    // what the compositor has right now, to go back to
    let before: Vec<OutputConf> = match displays::query() {
        Ok(o) => o.iter().map(Output::to_conf).collect(),
        Err(e) => return ui.status.error(&e),
    };
    if let Err(e) = displays::apply(&new, true) {
        return ui.status.error(&format!("The compositor refused these settings: {e}"));
    }
    if let Err(e) = displays::apply(&new, false) {
        return ui.status.error(&format!("Applying failed: {e}"));
    }
    ui.status.clear();
    confirm(ui, new, before);
}

/// Asks to keep the applied settings; without an answer they go back after `CONFIRM_SECONDS`.
fn confirm(ui: &Rc<Ui>, new: Vec<OutputConf>, before: Vec<OutputConf>) {
    let dialog = ui::Dialog::new(&ui.win, "Keep display settings?", 380);
    let label = gtk::Label::builder().xalign(0.0).build();
    dialog.append(&gtk::Label::builder().label("Keep these display settings?").xalign(0.0).css_classes(["page-title"]).build());
    dialog.append(&label);
    // Revert closes the dialog, which reverts (see close_request below)
    let keep = dialog.buttons("Revert", "Keep changes", ui::ButtonKind::Suggested);

    let left = Rc::new(Cell::new(CONFIRM_SECONDS));
    let done = Rc::new(Cell::new(false));
    let tick: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));
    let set_label = {
        let label = label.clone();
        move |s: u32| label.set_text(&format!("Going back to the previous settings in {s} s."))
    };
    set_label(CONFIRM_SECONDS);

    // finish(keep): runs once, from a button, the countdown or closing the dialog
    let finish = {
        let ui = ui.clone();
        let dialog = dialog.clone();
        let done = done.clone();
        let tick = tick.clone();
        Rc::new(move |keep: bool| {
            if done.replace(true) {
                return;
            }
            if let Some(id) = tick.borrow_mut().take() {
                id.remove();
            }
            dialog.close();
            if keep {
                keep_settings(&ui, &new);
            } else {
                match displays::apply(&before, false) {
                    Ok(()) => {
                        ui.status.clear();
                        ui::log(ui::Event::Warn, "Display settings reverted");
                    }
                    Err(e) => ui.status.error(&format!("Reverting failed: {e}")),
                }
            }
            load(&ui);
        })
    };
    {
        let finish = finish.clone();
        keep.connect_clicked(move |_| finish(true));
    }
    {
        let finish = finish.clone();
        dialog.window().connect_close_request(move |_| {
            finish(false);
            glib::Propagation::Proceed
        });
    }
    {
        let finish = finish.clone();
        let id = glib::timeout_add_seconds_local(1, move || {
            let s = left.get().saturating_sub(1);
            left.set(s);
            set_label(s);
            if s == 0 {
                finish(false);
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
        *tick.borrow_mut() = Some(id);
    }
    dialog.present();
}

/// Keep changes: saves the layout for every login and sets the X11 primary display.
fn keep_settings(ui: &Rc<Ui>, new: &[OutputConf]) {
    let mut outputs = new.to_vec();
    displays::normalize(&mut outputs);
    let mut msgs = Vec::new();
    let mut error = false;
    match displays::save_config(&Config { outputs: outputs.clone() }) {
        Ok(()) => {
            ui::log(ui::Event::Ok, "Display settings kept and saved for every login");
        }
        Err(e) => {
            msgs.push(format!("Not saved: {e}"));
            error = true;
        }
    }
    if let Some(p) = outputs.iter().find(|c| c.primary && c.enabled) {
        if let Err(e) = xprimary::set(&p.name) {
            msgs.push(format!("X11 primary not set: {e}"));
            error = true;
        }
    }
    if !labwc::autostart_has("pivos-settings displays apply") {
        msgs.push(
            "Add \"pivos-settings displays apply &\" to ~/.config/labwc/autostart (and remove other wlr-randr lines) so it is applied at login."
                .into(),
        );
    }
    let text = msgs.join(" ");
    if error {
        ui.status.error(&text);
    } else {
        ui.status.info(&text);
    }
}

