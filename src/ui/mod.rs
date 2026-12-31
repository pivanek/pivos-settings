//! The GUI around and inside the pages, in parts:
//! - window: the application, its main window and the CSS
//! - sidebar: search and the list of pages on the left
//! - activity: the column on the right, what happened in this session
//! - widgets: the building blocks of a page (page, group, row, texts, buttons)
//! - status: the status line in a page's footer (`Status`)
//! - dialogs: windows over the main one (a form, a list to pick from, files)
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
pub use dialogs::{open_file, picker, save_file, search_dialog, Dialog, FileKind};
pub use status::Status;
pub use tasks::{bg, bg_button, on_return, open_terminal_in, watch};
pub use widgets::{
    button, clear, dim, dot, footer, group, icon_button, item_texts, note, notice, page, page_content, row,
    styled_button, table, value, with_footer, ButtonKind,
};
pub use window::{reload_theme, run};
