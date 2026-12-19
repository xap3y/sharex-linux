use gtk::prelude::*;
use gtk::{gdk_pixbuf::Pixbuf, gio, glib};
use ksni::blocking::TrayMethods;

pub struct Tray(ksni::Icon);

fn dispatch(action: &'static str) {
    glib::idle_add_once(move || {
        if let Some(app) = gio::Application::default() {
            app.activate_action(action, None);
        }
    });
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "xfce-capture".into()
    }

    fn title(&self) -> String {
        "XFCE Capture".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![self.0.clone()]
    }

    fn activate(&mut self, _: i32, _: i32) {
        dispatch("dashboard");
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        [
            ("Open XFCE Capture", "dashboard"),
            ("Capture region", "region"),
            ("Capture fullscreen", "fullscreen"),
            ("Quit", "quit"),
        ]
        .into_iter()
        .map(|(label, name)| {
            ksni::menu::StandardItem {
                label: label.into(),
                activate: Box::new(move |_| dispatch(name)),
                ..Default::default()
            }
            .into()
        })
        .collect()
    }
}

pub fn start() -> crate::screen::Result<ksni::blocking::Handle<Tray>> {
    let bytes = glib::Bytes::from_static(include_bytes!("../icons/xfce-capture.png"));
    let stream = gio::MemoryInputStream::from_bytes(&bytes);
    let image = Pixbuf::from_stream_at_scale(&stream, 48, 48, true, gio::Cancellable::NONE)?;
    let mut data = image.read_pixel_bytes().to_vec();
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1);
    }
    let tray = Tray(ksni::Icon {
        width: 48,
        height: 48,
        data,
    });
    Ok(tray.spawn()?)
}
