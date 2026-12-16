//! The GUI around and inside the pages, in parts:
//! - window: the application, its main window and the CSS
//! - sidebar: search and the list of pages on the left
//! - activity: the column on the right, what happened in this session
//! - widgets: the building blocks of a page (page, group, row, texts, buttons)
//! - status: the status line in a page's footer
//! - dialogs: windows over the main one
//! - tasks: work that must not block the window, other programs
//!
//! Pages use all of it as `ui::name`; the list below says which part each name is in.

mod activity;
mod dialogs;
mod sidebar;
mod status;
mod tasks;
mod widgets;
mod window;

pub use activity::{log, Event};
pub use dialogs::picker;
pub use status::{set_status, status_label};
pub use tasks::{bg, open_terminal, watch};
pub use widgets::{
    button, clear, dim, footer, group, note, notice, page, page_header, row, table, value, with_footer, ButtonKind,
};
pub use window::{reload_theme, run};
