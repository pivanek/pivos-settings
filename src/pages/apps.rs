//! Default Apps page: which app opens web links, folders, code, images, ... and which
//! terminal Super+Enter starts. A choice applies at once (nothing here can break the
//! screen), like the other per-item pickers.

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::Page;
use crate::defapps::{self, App, Kind};
use crate::ui;

pub const PAGE: Page = Page {
    id: "apps",
    title: "Default Apps",
    section: super::Section::System,
    icon: "view-app-grid-symbolic",
    keywords: &[
        "Default applications", "Browser", "Web browser", "Terminal", "Console", "Editor",
        "Code editor", "IDE", "File manager", "Files", "Mail", "Email", "Images", "Photos",
        "Video", "Music", "PDF", "Open with", "mimeapps",
        "Výchozí aplikace", "Prohlížeč", "Terminál", "Konzole", "Editor", "Správce souborů",
        "Soubory", "Pošta", "Obrázky", "Fotky", "Hudba", "Otevřít v",
    ],
    available: super::always,
    build,
};

/// Builds the page: a row per kind of file, built again each time the page is shown.
fn build(_win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page, _) = ui::page("Default Apps", "Which app opens links, folders and files of each kind.");
    let (g, inner) = ui::group("Open with");
    page.append(&g);
    let note = ui::note("Saved in ~/.config/mimeapps.list; the terminal in ~/.config/xdg-terminals.list.");
    page.append(&note);

    // rebuilt each time the page is shown, so newly installed apps appear; the icons are
    // kept for the page's life, so showing it again does not decode them again
    let icons: Icons = Rc::default();
    scroll.connect_map(move |_| {
        ui::clear(&inner);
        for (i, k) in defapps::KINDS.iter().enumerate() {
            if i > 0 {
                inner.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            }
            inner.append(&kind_row(k, &icons));
        }
    });
    scroll.upcast()
}

/// A kind with a dropdown of the apps that can open it; picking one saves it at once.
fn kind_row(k: &'static Kind, icons: &Icons) -> gtk::Box {
    let mut apps = defapps::candidates(k);
    let current = defapps::current(k);
    match &current {
        // a default the app does not declare itself still counts
        Some(id) if !apps.iter().any(|a| &a.id == id) => {
            if let Some(info) = gio_unix::DesktopAppInfo::new(id) {
                apps.insert(0, App { id: id.clone(), name: info.display_name().to_string(), icon: info.icon() });
            }
        }
        _ => {}
    }
    let unset = current.as_ref().is_none_or(|c| !apps.iter().any(|a| &a.id == c));
    if unset && !apps.is_empty() {
        apps.insert(0, App { id: String::new(), name: "Not set".into(), icon: None });
    }
    let apps = Rc::new(apps);

    let control: gtk::Widget = if apps.is_empty() {
        let l = gtk::Label::new(Some("No app installed"));
        l.add_css_class("dim-label");
        l.upcast()
    } else {
        let ids: Vec<&str> = apps.iter().map(|a| a.id.as_str()).collect();
        let dd = gtk::DropDown::builder()
            .model(&gtk::StringList::new(&ids))
            .factory(&app_factory(apps.clone(), icons.clone()))
            .width_request(260)
            .build();
        let pos = current.as_ref().and_then(|c| apps.iter().position(|a| &a.id == c)).unwrap_or(0);
        dd.set_selected(pos as u32);
        let apps = apps.clone();
        dd.connect_selected_notify(move |dd| {
            let Some(a) = apps.get(dd.selected() as usize) else { return };
            if a.id.is_empty() {
                return;
            }
            match defapps::set(k, &a.id) {
                Ok(()) => ui::log(ui::Event::Ok, &format!("{}: {}", k.title, a.name)),
                Err(e) => ui::log(ui::Event::Error, &format!("{}: {e}", k.title)),
            }
        });
        dd.upcast()
    };
    let r = ui::row(k.title, &control);
    r.set_margin_top(2);
    r.set_margin_bottom(2);
    r
}

/// Dropdown items: the app's icon and name.
fn app_factory(apps: Rc<Vec<App>>, icons: Icons) -> gtk::SignalListItemFactory {
    let f = gtk::SignalListItemFactory::new();
    f.connect_setup(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let img = gtk::Image::builder().pixel_size(16).build();
        b.append(&img);
        b.append(&gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build());
        item.set_child(Some(&b));
    });
    f.connect_bind(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let Some(a) = apps.get(item.position() as usize) else { return };
        let Some(b) = item.child() else { return };
        let Some(img) = b.first_child().and_downcast::<gtk::Image>() else { return };
        let Some(label) = img.next_sibling().and_downcast::<gtk::Label>() else { return };
        match &a.icon {
            Some(icon) => {
                let p = icons
                    .borrow_mut()
                    .entry(a.id.clone())
                    .or_insert_with(|| small_icon(icon, &img))
                    .clone();
                img.set_paintable(Some(&p));
            }
            None => img.set_icon_name(None),
        }
        label.set_text(&a.name);
        if a.id.is_empty() {
            label.add_css_class("dim-label");
        } else {
            label.remove_css_class("dim-label");
        }
    });
    f
}

/// Icon size in the dropdowns, in pixels.
const ICON: i32 = 16;

/// The icons of the dropdowns by desktop id.
type Icons = Rc<RefCell<HashMap<String, gdk::Paintable>>>;

/// An app's icon at `ICON` px. Some apps ship only a big picture (a 512×512 or 1024×1024
/// PNG in /usr/share/pixmaps), and GTK keeps it at full size: several MB each for a 16 px
/// icon. Those are decoded once and shrunk, the big picture is freed at once. Icons the
/// theme has in a small size, and SVGs (drawn at the size asked for), go to GTK as they are.
fn small_icon(icon: &gio::Icon, widget: &gtk::Image) -> gdk::Paintable {
    let scale = widget.scale_factor().max(1);
    let theme = gtk::IconTheme::for_display(&widget.display());
    // only finds the file: GTK loads the picture when it is drawn
    let found = theme.lookup_by_gicon(icon, ICON, scale, gtk::TextDirection::None, gtk::IconLookupFlags::empty());
    let size = ICON * scale;
    let shrunk = found
        .file()
        .and_then(|f| f.path())
        .filter(|p| png_size(p).is_some_and(|(w, h)| w.max(h) > 2 * size as u32))
        .and_then(|p| gdk::Texture::from_filename(p).ok())
        .map(|t| shrink(&t, size));
    shrunk.unwrap_or_else(|| found.upcast())
}

/// Width and height of a PNG file from its header, without decoding it.
fn png_size(path: &std::path::Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut head = [0u8; 24];
    std::fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
    png_header_size(&head)
}

/// The size in the IHDR chunk of the first 24 bytes of a PNG.
fn png_header_size(head: &[u8; 24]) -> Option<(u32, u32)> {
    if &head[..8] != b"\x89PNG\r\n\x1a\n" || &head[12..16] != b"IHDR" {
        return None;
    }
    let n = |i: usize| u32::from_be_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
    Some((n(16), n(20)))
}

/// `t` scaled down so its longer side is `size` px (box filter on premultiplied RGBA).
fn shrink(t: &gdk::Texture, size: i32) -> gdk::Paintable {
    let mut d = gdk::TextureDownloader::new(t);
    d.set_format(gdk::MemoryFormat::R8g8b8a8Premultiplied);
    let (bytes, stride) = d.download_bytes();
    let (w, h) = (t.width() as usize, t.height() as usize);
    let (pixels, tw, th) = box_scale(&bytes, w, h, stride, size as usize);
    gdk::MemoryTexture::new(
        tw as i32,
        th as i32,
        gdk::MemoryFormat::R8g8b8a8Premultiplied,
        &glib::Bytes::from_owned(pixels),
        tw * 4,
    )
    .upcast()
}

/// RGBA pixels (`w`×`h`, rows `stride` bytes apart) scaled so the longer side is at most
/// `size`: each new pixel is the average of the old pixels it covers. Returns the pixels
/// (rows packed) and the new width and height.
fn box_scale(src: &[u8], w: usize, h: usize, stride: usize, size: usize) -> (Vec<u8>, usize, usize) {
    let longer = w.max(h).max(1);
    let (tw, th) = if longer <= size { (w, h) } else { ((w * size / longer).max(1), (h * size / longer).max(1)) };
    let mut out = vec![0u8; tw * th * 4];
    for ty in 0..th {
        let (y0, y1) = (ty * h / th, ((ty + 1) * h / th).max(ty * h / th + 1));
        for tx in 0..tw {
            let (x0, x1) = (tx * w / tw, ((tx + 1) * w / tw).max(tx * w / tw + 1));
            let mut sum = [0u32; 4];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = y * stride + x * 4;
                    for c in 0..4 {
                        sum[c] += src[i + c] as u32;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            let o = (ty * tw + tx) * 4;
            for c in 0..4 {
                out[o + c] = ((sum[c] + n / 2) / n) as u8;
            }
        }
    }
    (out, tw, th)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_header() {
        let mut head = [0u8; 24];
        head[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        head[12..16].copy_from_slice(b"IHDR");
        head[16..20].copy_from_slice(&512u32.to_be_bytes());
        head[20..24].copy_from_slice(&256u32.to_be_bytes());
        assert_eq!(png_header_size(&head), Some((512, 256)));
        head[1] = b'X';
        assert_eq!(png_header_size(&head), None, "not a PNG");
    }

    #[test]
    fn box_scale_averages() {
        // 4x2: left half white opaque, right half transparent; rows padded to 20 bytes
        let mut src = vec![0u8; 20 * 2];
        for y in 0..2 {
            for x in 0..2 {
                src[y * 20 + x * 4..y * 20 + x * 4 + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let (px, w, h) = box_scale(&src, 4, 2, 20, 2);
        assert_eq!((w, h), (2, 1));
        assert_eq!(px, vec![255, 255, 255, 255, 0, 0, 0, 0]);
        // already small: unchanged size
        let (px, w, h) = box_scale(&src, 4, 2, 20, 16);
        assert_eq!((w, h, px.len()), (4, 2, 32));
        // a big square becomes size x size
        let big = vec![128u8; 512 * 512 * 4];
        let (px, w, h) = box_scale(&big, 512, 512, 512 * 4, 16);
        assert_eq!((w, h), (16, 16));
        assert!(px.iter().all(|&v| v == 128));
    }
}
