mod actions;
mod dashboard;
mod destinations;
mod editor;
mod screen;
mod toast;
mod tray;
mod ui;
mod uploader;

use std::cell::OnceCell;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

fn main() -> glib::ExitCode {
    if std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland") {
        eprintln!("XFCE Capture requires an X11 login session.");
        return glib::ExitCode::FAILURE;
    }
    glib::set_application_name("XFCE Capture");
    gdk::set_allowed_backends("x11");
    let app = gtk::Application::builder()
        .application_id("io.github.xfce_capture")
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    for (name, description) in [
        ("region", "Capture a region"),
        ("fullscreen", "Capture the entire desktop"),
        ("tray", "Start in the panel without opening the window"),
    ] {
        app.add_main_option(
            name,
            glib::Char(0),
            glib::OptionFlags::NONE,
            glib::OptionArg::None,
            description,
            None,
        );
    }
    app.connect_startup(|_| {
        let display = gdk::Display::default()
            .and_downcast::<gdk_x11::X11Display>()
            .expect("GTK must be running on X11");
        display.set_surface_scale(1);
        gtk::Window::set_default_icon_name("camera-photo");
        let style = gtk::CssProvider::new();
        style.load_from_data(include_str!("style.css"));
        gtk::style_context_add_provider_for_display(
            &display,
            &style,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    });
    let dashboard = OnceCell::new();
    app.connect_command_line(move |app, command| {
        let options = command.options_dict();
        let region = options.contains("region");
        let fullscreen = options.contains("fullscreen");
        let tray = options.contains("tray");
        if [region, fullscreen, tray]
            .iter()
            .filter(|&&set| set)
            .count()
            > 1
            || command.arguments().len() > 1
        {
            eprintln!("Usage: xfce-capture [--region | --fullscreen | --tray]");
            return glib::ExitCode::FAILURE;
        }
        if dashboard.get().is_none() {
            let settings = match actions::Settings::load() {
                Ok(settings) => settings,
                Err(error) => {
                    eprintln!("Cannot read settings: {error}");
                    return glib::ExitCode::FAILURE;
                }
            };
            dashboard.get_or_init(|| dashboard::Dashboard::new(app, settings));
        }
        let action = if region {
            "region"
        } else if fullscreen {
            "fullscreen"
        } else if tray {
            "tray"
        } else {
            "dashboard"
        };
        app.activate_action(action, None);
        glib::ExitCode::SUCCESS
    });
    app.run()
}
