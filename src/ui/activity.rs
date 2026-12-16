//! The activity column on the right: what happened in this session, newest first. Pages
//! add a line with `log`; `Status` (status.rs) does it for them.

use gtk::glib;
use gtk::prelude::*;

/// How a line in the activity column went, shown by the colour of its dot (also used
/// for other states with a dot, see `ui::dot`).
#[derive(Clone, Copy)]
pub enum Event {
    /// green: done
    Ok,
    /// blue: for information
    Info,
    /// orange: done, but worth a look
    Warn,
    /// red: failed
    Error,
}

impl Event {
    /// The style class of its colour (style.css: `.dot.ok`, ...).
    pub(super) fn css_class(self) -> &'static str {
        match self {
            Event::Ok => "ok",
            Event::Info => "info",
            Event::Warn => "warn",
            Event::Error => "error",
        }
    }
}

thread_local! {
    static ACTIVITY: std::cell::RefCell<Option<(gtk::ListBox, gtk::Stack)>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn activity_panel(stack: &gtk::Stack) -> gtk::Box {
    let b = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .width_request(260)
        .build();
    b.add_css_class("activity");
    let title = gtk::Label::builder()
        .label("ACTIVITY")
        .xalign(0.0)
        .margin_top(20)
        .margin_bottom(8)
        .margin_start(16)
        .build();
    title.add_css_class("section-title");
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    let scroll = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    b.append(&title);
    b.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    b.append(&scroll);
    ACTIVITY.with(|a| *a.borrow_mut() = Some((list, stack.clone())));
    b
}

/// Adds a line to the activity column, tagged with the page it came from.
pub fn log(kind: Event, text: &str) {
    ACTIVITY.with(|a| {
        let a = a.borrow();
        let Some((list, stack)) = a.as_ref() else { return };
        let page = stack
            .visible_child()
            .map(|c| stack.page(&c).title().map(|t| t.to_string()).unwrap_or_default())
            .unwrap_or_default();
        let time = glib::DateTime::now_local()
            .and_then(|d| d.format("%H:%M:%S"))
            .map(|s| s.to_string())
            .unwrap_or_default();
        let row = gtk::Box::builder()
            .spacing(10)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(16)
            .margin_end(16)
            .build();
        let dot = super::widgets::dot(kind);
        // next to the first line of a message that may wrap
        dot.set_valign(gtk::Align::Start);
        dot.set_margin_top(6);
        let texts = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let msg = gtk::Label::builder()
            .label(text)
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .max_width_chars(28)
            .selectable(true)
            .build();
        let meta = gtk::Label::builder()
            .label(if page.is_empty() { time } else { format!("{time}  {page}") })
            .xalign(0.0)
            .build();
        meta.add_css_class("time");
        meta.add_css_class("mono");
        texts.append(&msg);
        texts.append(&meta);
        row.append(&dot);
        row.append(&texts);
        list.prepend(&row);
        // keep the column short
        while let Some(last) = list.row_at_index(80) {
            list.remove(&last);
        }
    });
}
