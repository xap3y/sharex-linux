use gtk::prelude::*;
use gtk::{gio, glib};
use ksni::blocking::TrayMethods;

pub struct Tray;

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

    fn icon_name(&self) -> String {
        "camera-photo".into()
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

/// With `wait_for_panel`, a missing panel is not an error: the icon appears once the panel starts.
pub fn start(wait_for_panel: bool) -> crate::screen::Result<ksni::blocking::Handle<Tray>> {
    Ok(Tray.assume_sni_available(wait_for_panel).spawn()?)
}
