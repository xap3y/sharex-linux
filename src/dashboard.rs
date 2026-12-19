use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{Orientation, gdk, gio, glib};

use crate::actions::{self, Host, Settings};
use crate::screen::Result;
use crate::{tray, ui};

pub struct Dashboard {
    window: gtk::ApplicationWindow,
    settings: RefCell<Settings>,
    hosts: gtk::DropDown,
    folder: gtk::Button,
    status: gtk::Label,
    history: gtk::ListBox,
    tray: RefCell<Option<ksni::blocking::Handle<tray::Tray>>>,
    capturing: Cell<bool>,
    updating: Cell<bool>,
    checks: Vec<gtk::CheckButton>,
}

fn heading(text: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.add_css_class("section-heading");
    label
}

fn button(icon: &str, title: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.set_tooltip_text(Some(title));
    button.update_property(&[gtk::accessible::Property::Label(title)]);
    button
}

fn row(label: &str, icon: &str) -> gtk::Button {
    let line = gtk::Box::new(Orientation::Horizontal, 10);
    line.append(&gtk::Image::from_icon_name(icon));
    line.append(&gtk::Label::new(Some(label)));
    gtk::Button::builder().child(&line).build()
}

impl Dashboard {
    pub fn new(app: &gtk::Application, settings: Settings) -> Rc<Self> {
        let window = gtk::ApplicationWindow::builder()
            .title("XFCE Capture")
            .default_width(930)
            .default_height(610)
            .icon_name("xfce-capture")
            .build();
        window.add_css_class("dashboard");
        let layout = gtk::Box::new(Orientation::Horizontal, 0);
        window.set_child(Some(&layout));
        let sidebar = gtk::Box::new(Orientation::Vertical, 5);
        sidebar.add_css_class("sidebar");
        sidebar.set_width_request(245);
        layout.append(&sidebar);

        let brand = gtk::Box::new(Orientation::Horizontal, 10);
        let logo = gdk::Texture::from_bytes(&glib::Bytes::from_static(include_bytes!(
            "../icons/xfce-capture.png"
        )))
        .expect("embedded app icon");
        let image = gtk::Image::from_paintable(Some(&logo));
        image.set_pixel_size(28);
        brand.append(&image);
        brand.append(&heading("XFCE Capture"));
        sidebar.append(&brand);
        let region = row("Capture region", "edit-select-all-symbolic");
        region.add_css_class("primary");
        region.set_action_name(Some("app.region"));
        sidebar.append(&region);
        let fullscreen = row("Capture fullscreen", "view-fullscreen-symbolic");
        fullscreen.set_action_name(Some("app.fullscreen"));
        sidebar.append(&fullscreen);

        sidebar.append(&gtk::Separator::new(Orientation::Horizontal));
        sidebar.append(&heading("Actions after capture"));
        let checks = [
            "Save to file",
            "Upload to host",
            "Copy to clipboard",
            "Copy file",
        ]
        .map(gtk::CheckButton::with_label);
        for check in &checks {
            sidebar.append(check);
        }
        checks[3].set_tooltip_text(Some(
            "Paste a file into a file manager. Uses the history copy when saving is off.",
        ));
        let folder = row("Save folder…", "folder-symbolic");
        sidebar.append(&folder);
        sidebar.append(&gtk::Separator::new(Orientation::Horizontal));
        sidebar.append(&heading("Upload host"));
        let hosts = gtk::DropDown::from_strings(&[]);
        hosts.update_property(&[gtk::accessible::Property::Label("Active upload host")]);
        sidebar.append(&hosts);
        let manage = gtk::Box::new(Orientation::Horizontal, 4);
        let add = row("Add host", "list-add-symbolic");
        let edit = button("document-edit-symbolic", "Edit selected host");
        let remove = button("user-trash-symbolic", "Remove selected host");
        manage.append(&add);
        manage.append(&edit);
        manage.append(&remove);
        sidebar.append(&manage);

        let space = gtk::Box::new(Orientation::Vertical, 0);
        space.set_vexpand(true);
        sidebar.append(&space);
        let quit = row("Quit", "application-exit-symbolic");
        quit.set_action_name(Some("app.quit"));
        sidebar.append(&quit);

        let content = gtk::Box::new(Orientation::Vertical, 12);
        content.add_css_class("dashboard-content");
        content.set_hexpand(true);
        layout.append(&content);
        let header = gtk::Box::new(Orientation::Horizontal, 8);
        let title = heading("Recent screenshots");
        title.set_hexpand(true);
        header.append(&title);
        let clear = gtk::Button::with_label("Clear history");
        header.append(&clear);
        content.append(&header);
        let history = gtk::ListBox::new();
        history.set_selection_mode(gtk::SelectionMode::None);
        history.add_css_class("history");
        let empty = gtk::Label::new(Some("No screenshots yet"));
        empty.add_css_class("dim-label");
        history.set_placeholder(Some(&empty));
        let scroll = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&history)
            .build();
        content.append(&scroll);
        let status = gtk::Label::new(None);
        status.set_xalign(0.0);
        status.set_wrap(true);
        status.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        status.set_selectable(true);
        status.set_max_width_chars(65);
        status.add_css_class("status");
        content.append(&status);

        let dashboard = Rc::new(Self {
            window,
            hosts,
            folder,
            status,
            history,
            settings: RefCell::new(settings),
            tray: RefCell::new(None),
            capturing: Cell::new(false),
            updating: Cell::new(false),
            checks: checks.into(),
        });
        dashboard.sync_settings(true);
        dashboard.bind(app);
        let weak = Rc::downgrade(&dashboard);
        add.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.edit_host(None);
            }
        });
        let weak = Rc::downgrade(&dashboard);
        edit.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                let active = view.settings.borrow().active;
                view.edit_host(Some(active));
            }
        });
        let weak = Rc::downgrade(&dashboard);
        remove.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.remove_host();
            }
        });
        let weak = Rc::downgrade(&dashboard);
        clear.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.confirm(
                    "Clear cached screenshots and links? Saved files will be kept.",
                    "Clear",
                    move |view| {
                        let result = actions::clear_history(0);
                        view.refresh();
                        view.report(result, "History cleared");
                    },
                );
            }
        });
        dashboard
    }

    fn bind(self: &Rc<Self>, app: &gtk::Application) {
        for name in ["dashboard", "region", "fullscreen", "quit"] {
            let action = gio::SimpleAction::new(name, None);
            let weak = Rc::downgrade(self);
            let application = app.downgrade();
            action.connect_activate(move |_, _| {
                let (Some(view), Some(app)) = (weak.upgrade(), application.upgrade()) else {
                    return;
                };
                match name {
                    "dashboard" => view.open(&app),
                    "quit" => app.quit(),
                    _ => view.capture(&app, name == "fullscreen"),
                }
            });
            app.add_action(&action);
        }
        for (index, check) in self.checks.iter().enumerate() {
            let weak = Rc::downgrade(self);
            check.connect_toggled(move |check| {
                let Some(view) = weak.upgrade() else { return };
                if view.updating.get() {
                    return;
                }
                let enabled = check.is_active();
                if index == 1 && enabled && view.settings.borrow().host().is_none() {
                    view.sync_settings(false);
                    view.message("Add an upload host first, then enable Upload to host.");
                    view.edit_host(None);
                    return;
                }
                view.change(|settings| match index {
                    0 => settings.save = enabled,
                    1 => settings.upload = enabled,
                    2 => settings.copy_image = enabled,
                    _ => settings.copy_file = enabled,
                });
            });
        }
        let weak = Rc::downgrade(self);
        self.hosts.connect_selected_notify(move |hosts| {
            let Some(view) = weak.upgrade() else { return };
            let index = hosts.selected() as usize;
            if !view.updating.get()
                && index < view.settings.borrow().hosts.len()
                && index != view.settings.borrow().active
            {
                view.change(|settings| settings.active = index);
            }
        });
        let weak = Rc::downgrade(self);
        self.folder.connect_clicked(move |_| {
            let Some(view) = weak.upgrade() else { return };
            let dialog = gtk::FileDialog::builder()
                .title("Save screenshots in")
                .build();
            let folder = view.settings.borrow().folder.clone();
            if folder.is_dir() {
                dialog.set_initial_folder(Some(&gio::File::for_path(folder)));
            }
            let weak = Rc::downgrade(&view);
            dialog.select_folder(Some(&view.window), gio::Cancellable::NONE, move |result| {
                let Some(view) = weak.upgrade() else { return };
                match result {
                    Ok(file) => {
                        if let Some(path) = file.path() {
                            view.change(|settings| settings.folder = path);
                        } else {
                            view.message("Choose a local folder.");
                        }
                    }
                    Err(error) if !error.matches(gtk::DialogError::Dismissed) => {
                        view.message(&error.to_string())
                    }
                    _ => {}
                }
            });
        });
    }

    fn sync_settings(&self, refresh_hosts: bool) {
        self.updating.set(true);
        let settings = self.settings.borrow();
        for (button, value) in self.checks.iter().zip([
            settings.save,
            settings.upload,
            settings.copy_image,
            settings.copy_file,
        ]) {
            button.set_active(value);
        }
        if refresh_hosts {
            let names: Vec<_> = settings
                .hosts
                .iter()
                .map(|host| host.name.as_str())
                .collect();
            let model = if names.is_empty() {
                gtk::StringList::new(&["No hosts configured"])
            } else {
                gtk::StringList::new(&names)
            };
            self.hosts.set_model(Some(&model));
        }
        self.hosts.set_selected(settings.active as u32);
        self.hosts.set_sensitive(!settings.hosts.is_empty());
        self.folder
            .set_tooltip_text(Some(&settings.folder.display().to_string()));
        self.updating.set(false);
    }

    fn change(&self, edit: impl FnOnce(&mut Settings)) -> bool {
        let mut settings = self.settings.borrow().clone();
        edit(&mut settings);
        let result = settings.persist();
        let saved = result.is_ok();
        let refresh_hosts = saved
            && self
                .settings
                .borrow()
                .hosts
                .iter()
                .map(|h| &h.name)
                .ne(settings.hosts.iter().map(|h| &h.name));
        if saved {
            *self.settings.borrow_mut() = settings;
        }
        self.sync_settings(refresh_hosts);
        self.report(result, "Settings saved");
        saved
    }

    fn confirm(
        self: &Rc<Self>,
        question: &str,
        action: &str,
        callback: impl FnOnce(&Self) + 'static,
    ) {
        let dialog = gtk::AlertDialog::builder()
            .message(question)
            .buttons(["Cancel", action])
            .cancel_button(0)
            .default_button(0)
            .build();
        let weak = Rc::downgrade(self);
        dialog.choose(Some(&self.window), gio::Cancellable::NONE, move |choice| {
            if let Ok(1) = choice
                && let Some(view) = weak.upgrade()
            {
                callback(&view);
            }
        });
    }

    fn remove_host(self: &Rc<Self>) {
        let settings = self.settings.borrow();
        let Some(host) = settings.host() else {
            self.message("No host selected");
            return;
        };
        let index = settings.active;
        self.confirm(
            &format!("Remove {} and disable automatic upload?", host.name),
            "Remove",
            move |view| {
                view.change(|settings| {
                    settings.hosts.remove(index);
                    settings.active = index.min(settings.hosts.len().saturating_sub(1));
                    settings.upload = false;
                });
            },
        );
    }

    fn edit_host(self: &Rc<Self>, index: Option<usize>) {
        let host = match index {
            Some(i) => {
                let Some(host) = self.settings.borrow().hosts.get(i).cloned() else {
                    self.message("Add a host first");
                    return;
                };
                host
            }
            None => Host {
                field: "file".into(),
                ..Host::default()
            },
        };
        let dialog = gtk::Window::builder()
            .title(if index.is_some() {
                "Edit upload host"
            } else {
                "Add upload host"
            })
            .transient_for(&self.window)
            .modal(true)
            .default_width(460)
            .build();
        let form = gtk::Box::new(Orientation::Vertical, 6);
        form.add_css_class("dashboard-content");
        dialog.set_child(Some(&form));
        let input = |label: &str, value: &str, hint: &str| {
            let title = gtk::Label::new(Some(label));
            title.set_xalign(0.0);
            let entry = gtk::Entry::builder()
                .text(value)
                .placeholder_text(hint)
                .build();
            title.set_mnemonic_widget(Some(&entry));
            form.append(&title);
            form.append(&entry);
            entry
        };
        let name = input("Host name", &host.name, "My image host");
        let url = input("Upload URL · POST", &host.url, "https://example.com/upload");
        let field = input("Multipart file field", &host.field, "file");
        let header = input("HTTP header · optional", &host.header, "Authorization");
        let value = input("Header value", &host.value, "Bearer …");
        value.set_visibility(false);
        let path = input(
            "JSON URL path · optional",
            &host.response_path,
            "data.url or blank for plain URL / url",
        );
        let error = gtk::Label::new(None);
        error.set_wrap(true);
        error.add_css_class("error");
        form.append(&error);
        let save = gtk::Button::with_label("Save and select host");
        save.add_css_class("suggested-action");
        form.append(&save);
        let weak = Rc::downgrade(self);
        let modal = dialog.downgrade();
        save.connect_clicked(move |_| {
            let Some(view) = weak.upgrade() else { return };
            let host = Host {
                name: name.text().trim().into(),
                url: url.text().trim().into(),
                field: field.text().trim().into(),
                header: header.text().trim().into(),
                value: value.text().trim().into(),
                response_path: path.text().trim().into(),
            };
            if let Err(problem) = host.validate() {
                error.set_label(&problem.to_string());
                return;
            }
            if view
                .settings
                .borrow()
                .hosts
                .iter()
                .enumerate()
                .any(|(i, other)| Some(i) != index && other.name.eq_ignore_ascii_case(&host.name))
            {
                error.set_label("This host name is already in use.");
                return;
            }
            if view.change(|settings| {
                if let Some(i) = index {
                    settings.hosts[i] = host;
                } else {
                    settings.hosts.push(host);
                    settings.active = settings.hosts.len() - 1;
                }
            }) {
                if let Some(dialog) = modal.upgrade() {
                    dialog.close();
                }
            } else {
                error.set_label(&view.status.text());
            }
        });
        dialog.present();
    }

    fn open(&self, app: &gtk::Application) {
        if self.capturing.get() {
            return;
        }
        self.window.set_application(Some(app));
        if self.tray.borrow().is_none() {
            match tray::start() {
                Ok(handle) => {
                    self.window.set_hide_on_close(true);
                    self.tray.replace(Some(handle));
                }
                Err(error) => self.message(&format!("Panel icon unavailable: {error}")),
            }
        }
        self.window.present();
        self.refresh();
    }

    fn capture(self: &Rc<Self>, app: &gtk::Application, fullscreen: bool) {
        if self.capturing.replace(true) {
            return;
        }
        let visible = self.window.is_visible();
        if visible {
            self.window.set_visible(false);
        }
        let hold = app.hold();
        let app = app.clone();
        let state = self.clone();
        let delay = if visible { 160 } else { 0 };
        glib::timeout_add_local_once(Duration::from_millis(delay), move || {
            let handler = state.clone();
            let completed = Box::new(move |result| handler.process(result));
            match ui::show_capture(&app, fullscreen, completed) {
                Ok(overlay) => {
                    overlay.connect_close_request(move |_| {
                        state.capturing.set(false);
                        if visible {
                            state.window.present();
                        }
                        glib::Propagation::Proceed
                    });
                }
                Err(error) => {
                    state.capturing.set(false);
                    if visible {
                        state.window.present();
                    }
                    state.problem(&format!("Capture failed: {error}"));
                }
            }
            drop(hold);
        });
    }

    fn process(self: &Rc<Self>, result: ui::CaptureResult) {
        let data = match ui::png(&result.image) {
            Ok(data) => data,
            Err(error) => {
                self.problem(&error.to_string());
                return;
            }
        };
        let name = glib::DateTime::now_local()
            .and_then(|now| now.format("Screenshot_%Y-%m-%d_%H-%M-%S_%f.png"))
            .map(|name| name.to_string())
            .unwrap_or_else(|_| format!("Screenshot_{}.png", glib::real_time()));
        let mut errors = Vec::new();
        let mut messages = Vec::new();
        let cached = actions::remember(&name, &data)
            .map_err(|error| {
                errors.push(format!("History: {error}"));
            })
            .ok();
        self.refresh();
        match result.output {
            ui::Output::Saved(file) => messages.push(file.parse_name().to_string()),
            ui::Output::Copied => messages.push("Image copied".into()),
            ui::Output::Automatic => {
                let settings = self.settings.borrow().clone();
                let mut saved = None;
                if settings.save {
                    match actions::save(&settings.folder, &name, &data) {
                        Ok(path) => {
                            messages.push(format!("Saved to {}", path.display()));
                            saved = Some(path);
                        }
                        Err(error) => errors.push(format!("Save: {error}")),
                    }
                }
                let file = if settings.copy_file {
                    let path = saved.as_deref().or(cached.as_deref());
                    if path.is_none() {
                        errors.push("No file available to copy".into());
                    }
                    path
                } else {
                    None
                };
                if settings.copy_image || file.is_some() {
                    let image = settings.copy_image.then_some(data.as_slice());
                    match actions::copy(image, file) {
                        Ok(()) => messages.push(
                            match (image, file) {
                                (Some(_), Some(_)) => "Image and file copied",
                                (Some(_), None) => "Image copied",
                                _ => "File copied",
                            }
                            .into(),
                        ),
                        Err(error) => errors.push(format!("Clipboard: {error}")),
                    }
                }
                if settings.upload {
                    if let Some(host) = settings.host() {
                        messages.push(format!("Uploading to {}…", host.name));
                        self.upload(host.clone(), name, data, cached);
                    } else {
                        errors.push("Select an upload host first".into());
                    }
                }
            }
        }
        if errors.is_empty() {
            self.message(&messages.join("  ·  "));
        } else {
            self.problem(&errors.join("\n"));
        }
    }

    fn upload(
        self: &Rc<Self>,
        host: Host,
        name: String,
        data: Vec<u8>,
        cached: Option<std::path::PathBuf>,
    ) {
        let hold = gio::Application::default()
            .expect("running application")
            .hold();
        let label = host.name.clone();
        let state = self.clone();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                host.send(&name, data).map_err(|error| error.to_string())
            })
            .await;
            match result {
                Ok(Ok(url)) => {
                    state.message(&format!("{label}  ·  {url}"));
                    if let Some(file) = cached {
                        if let Err(error) = actions::remember_url(&file, &url) {
                            state.problem(&format!("Cannot store upload link: {error}"));
                        }
                        state.refresh();
                    }
                }
                Ok(Err(error)) => state.problem(&format!("Upload to {label}: {error}")),
                Err(_) => state.problem("Upload worker stopped"),
            }
            drop(hold);
        });
    }

    fn refresh(&self) {
        if !self.window.is_visible() {
            return;
        }
        while let Some(row) = self.history.row_at_index(0) {
            self.history.remove(&row);
        }
        let files = match actions::recent() {
            Ok(files) => files,
            Err(error) => {
                self.message(&error.to_string());
                return;
            }
        };
        for file in files.iter().take(30) {
            self.history.append(&self.history_row(file));
        }
    }

    fn history_row(&self, file: &Path) -> gtk::Box {
        let line = gtk::Box::new(Orientation::Horizontal, 12);
        let preview = gtk::Picture::new();
        preview.set_size_request(126, 78);
        if let Ok(image) = gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(file, 126, 78, true) {
            preview.set_pixbuf(Some(&image));
        }
        let open = gtk::Button::builder()
            .child(&preview)
            .tooltip_text("Open screenshot")
            .build();
        let source = gio::File::for_path(file);
        let status = self.status.downgrade();
        open.connect_clicked(move |_| {
            let status = status.clone();
            gtk::FileLauncher::new(Some(&source)).launch(
                None::<&gtk::Window>,
                gio::Cancellable::NONE,
                move |result| {
                    if let Err(error) = result
                        && let Some(status) = status.upgrade()
                    {
                        status.set_label(&error.to_string());
                    }
                },
            );
        });
        line.append(&open);
        let details = gtk::Box::new(Orientation::Vertical, 6);
        details.set_valign(gtk::Align::Center);
        details.set_hexpand(true);
        let name = file.file_stem().unwrap_or_default().to_string_lossy();
        let stamp = name.trim_start_matches("Screenshot_");
        let text = if let Some((date, time)) = stamp.split_once('_') {
            format!(
                "{}   {}",
                date,
                time.split('_').next().unwrap_or_default().replace('-', ":")
            )
        } else {
            stamp.to_owned()
        };
        let title = heading(&text);
        details.append(&title);
        line.append(&details);
        if let Ok(url) = std::fs::read_to_string(file.with_extension("url")) {
            let link = gtk::Label::new(Some(&url));
            link.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            link.set_max_width_chars(32);
            link.set_xalign(0.0);
            link.set_selectable(true);
            link.set_tooltip_text(Some(&url));
            link.add_css_class("link-text");
            details.append(&link);
            let copy = gtk::Button::with_label("Copy URL");
            copy.connect_clicked(move |button| button.clipboard().set_text(&url));
            line.append(&copy);
        }
        for (image, icon, label) in [
            (true, "edit-copy-symbolic", "Copy image"),
            (false, "folder-symbolic", "Copy file"),
        ] {
            let copy = button(icon, label);
            let path = file.to_owned();
            let status = self.status.downgrade();
            copy.connect_clicked(move |_| {
                let result = if image {
                    std::fs::read(&path)
                        .map_err(Into::into)
                        .and_then(|data| actions::copy(Some(&data), None))
                } else {
                    actions::copy(None, Some(&path))
                };
                if let Some(status) = status.upgrade() {
                    match result {
                        Ok(()) => {
                            status.set_label(if image { "Image copied" } else { "File copied" })
                        }
                        Err(error) => status.set_label(&error.to_string()),
                    }
                }
            });
            line.append(&copy);
        }
        line
    }

    fn report(&self, result: Result<()>, success: &str) {
        match result {
            Ok(()) => self.message(success),
            Err(error) => self.problem(&error.to_string()),
        }
    }

    fn message(&self, text: &str) {
        self.status.set_label(text);
    }

    fn problem(&self, text: &str) {
        self.message(text);
        eprintln!("{text}");
        if !self.window.is_visible()
            && let Some(app) = gio::Application::default()
        {
            let notification = gio::Notification::new("XFCE Capture");
            notification.set_body(Some(text));
            app.send_notification(None, &notification);
        }
    }
}
