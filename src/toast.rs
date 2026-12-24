use std::cell::Cell;
use std::path::Path;
use std::time::Duration;

use gtk::gdk_pixbuf::{InterpType, Pixbuf};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use crate::screen::{self, Result};

const WIDTH: f64 = 400.0;
const HEIGHT: f64 = 300.0;
const TICK: u64 = 30;
const FADE: u64 = 700;
const LIFETIME: u64 = 5000;

/// Shows a finished capture in the corner of the screen. The preview can be dragged
/// into other applications as a file and fades out unless the pointer is on it.
pub fn show(app: &gtk::Application, image: &Pixbuf, file: &Path) -> Result<gtk::Window> {
    let (width, height) = (f64::from(image.width()), f64::from(image.height()));
    let scale = (WIDTH / width).min(HEIGHT / height).min(1.0);
    let thumbnail = image
        .scale_simple(
            ((width * scale) as i32).max(1),
            ((height * scale) as i32).max(1),
            InterpType::Bilinear,
        )
        .ok_or("Not enough memory for the preview")?;
    let texture = gdk::Texture::for_pixbuf(&thumbnail);
    let picture = gtk::Picture::for_paintable(&texture);
    picture.set_can_shrink(false);
    picture.set_content_fit(gtk::ContentFit::ScaleDown);
    picture.set_size_request(96, 64);
    picture.set_cursor_from_name(Some("grab"));

    let window = gtk::Window::builder()
        .application(app)
        .title("Screenshot preview")
        .decorated(false)
        .resizable(false)
        .focusable(false)
        .child(&picture)
        .build();
    window.add_css_class("capture-toast");

    let drag = gtk::DragSource::new();
    drag.set_actions(gdk::DragAction::COPY);
    let files = gdk::FileList::from_array(&[gio::File::for_path(file)]);
    drag.set_content(Some(&gdk::ContentProvider::for_value(&files.to_value())));
    let icon = gtk::IconTheme::for_display(&WidgetExt::display(&window)).lookup_icon(
        "image-x-generic",
        &["image-x-generic-symbolic"],
        32,
        1,
        gtk::TextDirection::None,
        gtk::IconLookupFlags::empty(),
    );
    // A negative hotspot keeps the icon beside the pointer, not under it.
    drag.set_icon(Some(&icon), -10, -10);
    picture.add_controller(drag.clone());
    let motion = gtk::EventControllerMotion::new();
    picture.add_controller(motion.clone());

    screen::place_in_corner(&window)?;
    window.present();

    let weak = window.downgrade();
    let age = Cell::new(0);
    glib::timeout_add_local(Duration::from_millis(TICK), move || {
        let Some(window) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        // Closing the window would abort a drag that is still in progress.
        age.set(if motion.contains_pointer() || drag.drag().is_some() {
            0
        } else {
            age.get() + TICK
        });
        if age.get() >= LIFETIME {
            window.close();
            return glib::ControlFlow::Break;
        }
        window.set_opacity(((LIFETIME - age.get()) as f64 / FADE as f64).min(1.0));
        glib::ControlFlow::Continue
    });
    Ok(window)
}
