//! Building blocks of a page: the scrolled page with its header and footer, groups of
//! rows, texts and buttons. Every page is made of these, so all pages look the same.

use gtk::prelude::*;

use super::activity::Event;

/// Standard scrolled page with margins; returns (scroller, content box, header). The page
/// returns the scroller; tools such as Refresh go in the header (see `page_header`).
pub fn page(title: &str, subtitle: &str) -> (gtk::ScrolledWindow, gtk::Box, gtk::Box) {
    let (content, header) = page_content(title, subtitle);
    let scroll = gtk::ScrolledWindow::builder()
        .child(&content)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .build();
    (scroll, content, header)
}

/// The same page without the scroller, for a page whose parts scroll themselves
/// (Diagnostics); returns (content box, header).
pub fn page_content(title: &str, subtitle: &str) -> (gtk::Box, gtk::Box) {
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(20)
        .margin_top(20)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .build();
    let header = page_header(title, subtitle);
    content.append(&header);
    (content, header)
}

/// Page header used by all pages: title and subtitle on the left. The page's tools
/// (Refresh, Copy) can be appended to the returned box; they end up on the right.
fn page_header(title: &str, subtitle: &str) -> gtk::Box {
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let title_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let main_title = gtk::Label::builder().label(title).xalign(0.0).build();
    main_title.add_css_class("page-title");

    let subtitle = gtk::Label::builder().label(subtitle).xalign(0.0).wrap(true).build();
    subtitle.add_css_class("dim-label");

    title_box.append(&main_title);
    title_box.append(&subtitle);
    title_box.set_hexpand(true);

    header.append(&title_box);
    header
}

/// Bar for a page's actions, pinned under its scrolled content (same on every page).
pub fn footer() -> gtk::Box {
    gtk::Box::builder()
        .spacing(8)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(24)
        .margin_end(24)
        .build()
}

/// Scrolled page above a seam and its footer bar.
pub fn with_footer(scroll: &impl IsA<gtk::Widget>, footer: &gtk::Box) -> gtk::Widget {
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    scroll.as_ref().set_vexpand(true);
    outer.append(scroll);
    outer.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    outer.append(footer);
    outer.upcast()
}

/// A titled group of settings: heading and a framed box for the rows.
pub fn group(title: &str) -> (gtk::Box, gtk::Box) {
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let t = gtk::Label::builder().label(title.to_uppercase()).xalign(0.0).build();
    t.add_css_class("section-title");
    outer.append(&t);
    let inner = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(12)
        .margin_end(12)
        .build();
    let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
    frame.add_css_class("group-frame");
    frame.append(&inner);
    outer.append(&frame);
    (outer, inner)
}

/// One row: label on the left, control on the right.
pub fn row(label: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let l = gtk::Label::builder().label(label).xalign(0.0).hexpand(true).wrap(true).build();
    b.append(&l);
    control.as_ref().set_valign(gtk::Align::Center);
    b.append(control);
    b
}

/// A group that explains a problem and offers the one action that fixes it: `text`,
/// then the button under it. Returns the group (shown only while the problem is there)
/// and the button (to connect).
pub fn notice(title: &str, text: &str, action: &str, kind: ButtonKind) -> (gtk::Box, gtk::Button) {
    let (outer, inner) = group(title);
    let button = styled_button(action, kind);
    button.set_halign(gtk::Align::Start);
    inner.append(&dim(text));
    inner.append(&button);
    (outer, button)
}

/// Read-only name/value table (About), e.g. inside a `group`: names on the left,
/// selectable values on the right, figures in the number style.
pub fn table(rows: &[(String, String)]) -> gtk::Widget {
    let grid = gtk::Grid::builder().row_spacing(6).column_spacing(18).build();

    for (i, (k, v)) in rows.iter().enumerate() {
        attach_table_row(k, v, i, &grid);
    }
    grid.upcast()
}

/// One row of `table`: the name dimmed on the left, the value selectable on the right.
fn attach_table_row(key: &str, val: &str, index: usize, grid: &gtk::Grid) {
    let k_label = gtk::Label::builder().label(key).xalign(0.0).yalign(0.0).width_chars(18).build();
    k_label.add_css_class("dim-label");
    let v_label = gtk::Label::builder()
        .label(val)
        .xalign(1.0)
        .justify(gtk::Justification::Right)
        .wrap(true)
        .selectable(true)
        .hexpand(true)
        .build();
    // figures (sizes, counts, frequencies, times) read as data
    if val.starts_with(|c: char| c.is_ascii_digit()) {
        v_label.add_css_class("value");
        v_label.add_css_class("number");
    }

    grid.attach(&k_label, 0, index as i32, 1, 1);
    grid.attach(&v_label, 1, index as i32, 1, 1);
}

/// Dimmed text, left-aligned and wrapped: explanations and states ("Not installed").
pub fn dim(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
    l.add_css_class("dim-label");
    l
}

/// Small dimmed text: a note under a group (where a setting is saved, what a choice
/// means) or a line under the name of a list item (description, version, state).
pub fn note(text: &str) -> gtk::Label {
    let l = dim(text);
    l.add_css_class("caption");
    l
}

/// The texts of an item in a list (an app, a package, a password): `title`, and under
/// it small dimmed lines (`note`). The box takes the free width, so the item's buttons
/// stay on the right; a line with its own look can be appended to it.
pub fn item_texts(title: &str, lines: &[&str]) -> gtk::Box {
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).build();
    texts.append(&gtk::Label::builder().label(title).xalign(0.0).wrap(true).build());
    for line in lines {
        texts.append(&note(line));
    }
    texts
}

/// A small round dot in the colour of `kind`, like those in the activity column: the
/// state of a connection or of a protection.
pub fn dot(kind: Event) -> gtk::Box {
    let dot = gtk::Box::builder().valign(gtk::Align::Center).build();
    dot.add_css_class("dot");
    dot.add_css_class(kind.css_class());
    dot
}

/// An empty value label for the right side of a row (figures and names read as data).
pub fn value() -> gtk::Label {
    gtk::Label::builder().xalign(1.0).css_classes(["value"]).build()
}

/// Removes everything in `b`, before it is filled again.
pub fn clear(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

/// How a button looks, by what it does.
pub enum ButtonKind {
    /// plain
    Normal,
    /// accent colour: the main action of the page (Apply)
    Suggested,
    /// red: removes or overwrites something
    Destructive,
}

/// A button with `title` that runs `on_click` when clicked.
pub fn button(title: &str, btn_kind: ButtonKind, on_click: impl Fn(&gtk::Button) + 'static) -> gtk::Button {
    let b = styled_button(title, btn_kind);
    b.connect_clicked(on_click);
    b.set_valign(gtk::Align::Center);
    b
}

/// A button with `title` in the colour of its kind, not connected yet. An underscore
/// marks the Alt key: "_Apply" is Alt+A.
pub fn styled_button(title: &str, kind: ButtonKind) -> gtk::Button {
    let b = gtk::Button::with_mnemonic(title);
    match kind {
        ButtonKind::Normal => {}
        ButtonKind::Suggested => b.add_css_class("suggested-action"),
        ButtonKind::Destructive => b.add_css_class("destructive-action"),
    }
    b
}

/// A flat button with a symbolic icon (Move up, Remove); `tooltip` says what it does.
pub fn icon_button(icon: &str, tooltip: &str) -> gtk::Button {
    let b = gtk::Button::from_icon_name(icon);
    b.set_tooltip_text(Some(tooltip));
    b.add_css_class("flat");
    b.set_valign(gtk::Align::Center);
    b
}
