use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{Orientation, gdk, gio, glib};

use crate::actions::{self, Settings};
use crate::destinations;
use crate::screen::Result;
use crate::uploader::Host;
use crate::{toast, tray, ui};

pub struct Dashboard {
    pub(crate) window: gtk::ApplicationWindow,
    preview: gtk::Picture,
    gallery: gtk::FlowBox,
    stack: gtk::Stack,
    files: RefCell<Vec<std::path::PathBuf>>,
    pub(crate) settings: RefCell<Settings>,
    hosts: gtk::DropDown,
    folder: gtk::Button,
    status: gtk::Label,
    history: gtk::ListBox,
    tray: RefCell<Option<ksni::blocking::Handle<tray::Tray>>>,
    capturing: Cell<bool>,
    updating: Cell<bool>,
    checks: Vec<gtk::CheckButton>,
    toast: glib::WeakRef<gtk::Window>,
}

const THUMBNAIL: (i32, i32) = (196, 128);

fn heading(text: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.add_css_class("section-heading");
    label
}

fn item(text: &str, data: &[u8], arrow: bool) -> gtk::Box {
    let line = gtk::Box::new(Orientation::Horizontal, 7);
    let texture = gdk::Texture::from_bytes(&glib::Bytes::from(data)).expect("menu icon");
    let icon = gtk::Image::from_paintable(Some(&texture));
    icon.set_pixel_size(16);
    line.append(&icon);
    let label = gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .hexpand(true)
        .build();
    line.append(&label);
    if arrow {
        line.append(&gtk::Image::from_icon_name("pan-end-symbolic"));
    }
    line
}

macro_rules! art {
    ($name:literal) => {
        include_bytes!(concat!("../icons/", $name, ".png"))
    };
}

fn command(sidebar: &gtk::Box, text: &str, data: &[u8]) -> gtk::Button {
    let button = gtk::Button::builder()
        .child(&item(text, data, false))
        .build();
    sidebar.append(&button);
    button
}

fn menu(sidebar: &gtk::Box, title: &str, data: &[u8]) -> gtk::Box {
    let popover = gtk::Popover::new();
    popover.set_has_arrow(false);
    popover.set_position(gtk::PositionType::Right);
    let options = gtk::Box::new(Orientation::Vertical, 0);
    options.add_css_class("options");
    popover.set_child(Some(&options));
    let button = gtk::MenuButton::builder()
        .child(&item(title, data, true))
        .direction(gtk::ArrowType::Right)
        .popover(&popover)
        .build();
    sidebar.append(&button);
    options
}

fn option(menu: &gtk::Box, label: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .child(&gtk::Label::builder().label(label).xalign(0.0).build())
        .build();
    button.connect_clicked(dismiss_menus);
    menu.append(&button);
    button
}

fn dismiss_menus(button: &gtk::Button) {
    let mut widget = button.parent();
    while let Some(current) = widget {
        if let Some(popover) = current.downcast_ref::<gtk::Popover>() {
            popover.popdown();
        }
        widget = current.parent();
    }
}

fn open_url(url: &str) {
    gtk::UriLauncher::new(url).launch(None::<&gtk::Window>, gio::Cancellable::NONE, |result| {
        if let Err(error) = result {
            eprintln!("Cannot open URL: {error}");
        }
    });
}

impl Dashboard {
    pub fn new(app: &gtk::Application, settings: Settings) -> Rc<Self> {
        let window = gtk::ApplicationWindow::builder()
            .title("XFCE Capture")
            .default_width(935)
            .default_height(555)
            .icon_name("camera-photo")
            .build();
        window.add_css_class("classic");
        let layout = gtk::Box::new(Orientation::Horizontal, 0);
        window.set_child(Some(&layout));
        let sidebar = gtk::Box::new(Orientation::Vertical, 0);
        sidebar.add_css_class("sidebar");
        sidebar.set_width_request(195);
        layout.append(&sidebar);

        let capture = menu(&sidebar, "Capture", art!("legacy/camera"));
        option(&capture, "Fullscreen").set_action_name(Some("app.fullscreen"));
        option(&capture, "Region").set_action_name(Some("app.region"));
        let upload = menu(&sidebar, "Upload", art!("menu/arrow-090"));
        let upload_file = option(&upload, "Upload image file…");
        let upload_selected = option(&upload, "Upload selected screenshot");
        let workflows = menu(&sidebar, "Workflows", art!("menu/categories"));
        option(&workflows, "Capture region").set_action_name(Some("app.region"));
        option(&workflows, "Capture full screen").set_action_name(Some("app.fullscreen"));
        let tools = menu(&sidebar, "Tools", art!("menu/toolbox"));
        let open = option(&tools, "Image viewer");
        let copy = option(&tools, "Copy image");
        let copy_file = option(&tools, "Copy file");
        let copy_url = option(&tools, "Copy URL");
        let clear = option(&tools, "Clear history…");

        sidebar.append(&gtk::Separator::new(Orientation::Horizontal));
        let after = menu(&sidebar, "After capture tasks", art!("menu/image-export"));
        let after_upload = menu(&sidebar, "After upload tasks", art!("menu/upload-cloud"));
        let checks = [
            "Save image to file",
            "Upload image to host",
            "Copy image to clipboard",
            "Copy file to clipboard",
            "Copy URL to clipboard",
            "Open URL",
        ]
        .map(gtk::CheckButton::with_label);
        for index in [2, 0, 3, 1] {
            after.append(&checks[index]);
        }
        after_upload.append(&checks[4]);
        after_upload.append(&checks[5]);
        let destinations = menu(&sidebar, "Destinations", art!("menu/drive-globe"));
        let title = heading("Image uploader");
        destinations.append(&title);
        let hosts = gtk::DropDown::from_strings(&[]);
        hosts.update_property(&[gtk::accessible::Property::Label("Image uploader")]);
        destinations.append(&hosts);
        let manage = option(&destinations, "Custom uploader settings…");

        sidebar.append(&gtk::Separator::new(Orientation::Horizontal));
        let application = command(
            &sidebar,
            "Application settings…",
            art!("legacy/wrench-screwdriver"),
        );
        let tasks = command(&sidebar, "Task settings…", art!("legacy/gear"));
        let hotkeys = command(&sidebar, "Hotkey settings…", art!("menu/keyboard"));
        let providers = command(&sidebar, "Destination settings…", art!("menu/drive-globe"));
        let custom = command(
            &sidebar,
            "Custom uploader settings…",
            art!("menu/network-cloud"),
        );
        sidebar.append(&gtk::Separator::new(Orientation::Horizontal));
        let directory = command(
            &sidebar,
            "Screenshots folder…",
            art!("legacy/folder-open-image"),
        );
        let history_view = command(&sidebar, "History…", art!("menu/application-blog"));
        let images = command(
            &sidebar,
            "Image history…",
            art!("menu/application-icon-large"),
        );
        sidebar.append(&gtk::Separator::new(Orientation::Horizontal));
        let debug = menu(&sidebar, "Debug", art!("menu/traffic-cone"));
        let config = option(&debug, "Open configuration folder");
        let about = command(&sidebar, "About…", art!("menu/crown"));
        let quit = command(&sidebar, "Exit", art!("legacy/cross"));
        quit.set_action_name(Some("app.quit"));

        let content = gtk::Box::new(Orientation::Vertical, 0);
        content.set_hexpand(true);
        layout.append(&content);
        let history = gtk::ListBox::new();
        history.set_selection_mode(gtk::SelectionMode::Single);
        history.add_css_class("history");
        let split = gtk::Paned::new(Orientation::Horizontal);
        split.set_position(360);
        let list = gtk::Box::new(Orientation::Vertical, 0);
        let headings = gtk::Box::new(Orientation::Horizontal, 0);
        headings.add_css_class("table-head");
        for (text, width) in [("Filename", 184), ("Status", 74), ("URL", 60)] {
            let cell = gtk::Label::builder()
                .label(text)
                .xalign(0.0)
                .width_request(width)
                .build();
            headings.append(&cell);
        }
        list.append(&headings);
        let scroll = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&history)
            .build();
        list.append(&scroll);
        split.set_start_child(Some(&list));
        let preview = gtk::Picture::new();
        preview.set_can_shrink(true);
        let frame = gtk::Box::new(Orientation::Vertical, 0);
        let actions = gtk::Box::new(Orientation::Horizontal, 4);
        actions.add_css_class("quick-actions");
        for (label, target) in [
            ("Open", &open),
            ("Copy image", &copy),
            ("Copy file", &copy_file),
            ("Copy URL", &copy_url),
        ] {
            let button = gtk::Button::with_label(label);
            let target = target.clone();
            button.connect_clicked(move |_| target.emit_clicked());
            actions.append(&button);
        }
        preview.set_vexpand(true);
        frame.append(&preview);
        frame.append(&actions);
        split.set_end_child(Some(&frame));
        let stack = gtk::Stack::new();
        stack.set_vexpand(true);
        stack.add_named(&split, Some("list"));
        let gallery = gtk::FlowBox::new();
        gallery.set_valign(gtk::Align::Start);
        gallery.add_css_class("gallery");
        gallery.set_activate_on_single_click(false);
        gallery.set_homogeneous(true);
        gallery.set_row_spacing(6);
        gallery.set_column_spacing(6);
        let grid = gtk::ScrolledWindow::builder()
            .child(&gallery)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        stack.add_named(&grid, Some("grid"));
        stack.set_visible_child(&grid);
        let empty = gtk::Box::new(Orientation::Vertical, 12);
        empty.set_halign(gtk::Align::Center);
        empty.set_valign(gtk::Align::Center);
        for (text, action) in [
            ("Capture region", "app.region"),
            ("Capture entire screen", "app.fullscreen"),
        ] {
            let button = gtk::Button::with_label(text);
            button.set_action_name(Some(action));
            empty.append(&button);
        }
        stack.add_named(&empty, Some("empty"));
        content.append(&stack);
        let status = gtk::Label::new(None);
        status.set_xalign(0.0);
        status.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        status.set_selectable(true);
        status.add_css_class("status");
        content.append(&status);
        let folder = gtk::Button::with_label("Browse…");
        let dashboard = Rc::new(Self {
            window,
            hosts,
            folder,
            status,
            history,
            preview,
            stack,
            gallery,
            files: RefCell::new(Vec::new()),
            settings: RefCell::new(settings),
            tray: RefCell::new(None),
            capturing: Cell::new(false),
            updating: Cell::new(false),
            checks: checks.into(),
            toast: glib::WeakRef::new(),
        });
        dashboard.sync_settings(true);
        dashboard.bind(app);
        macro_rules! click {
            ($button:expr, $view:ident, $body:expr) => {{
                let weak = Rc::downgrade(&dashboard);
                $button.connect_clicked(move |_| {
                    if let Some($view) = weak.upgrade() {
                        $body;
                    }
                });
            }};
        }
        click!(custom, view, destinations::custom(&view));
        click!(manage, view, destinations::custom(&view));
        click!(providers, view, destinations::providers(&view));
        click!(application, view, view.preferences(false));
        click!(tasks, view, view.preferences(true));
        click!(hotkeys, view, {
            if let Err(error) = std::process::Command::new("xfce4-keyboard-settings").spawn() {
                view.problem(&error.to_string());
            }
        });
        click!(
            directory,
            view,
            view.open_folder(view.settings.borrow().folder.clone())
        );
        click!(
            config,
            view,
            view.open_folder(glib::user_config_dir().join("xfce-capture"))
        );
        click!(history_view, view, view.show_mode("list"));
        click!(images, view, view.show_mode("grid"));
        click!(open, view, view.file_action("open"));
        click!(copy, view, view.file_action("image"));
        click!(copy_file, view, view.file_action("file"));
        click!(copy_url, view, view.file_action("url"));
        click!(upload_selected, view, view.file_action("upload"));
        click!(upload_file, view, view.pick_upload());
        click!(about, view, {
            gtk::AboutDialog::builder()
                .transient_for(&view.window)
                .modal(true)
                .program_name("XFCE Capture")
                .version(env!("CARGO_PKG_VERSION"))
                .logo_icon_name("camera-photo")
                .license_type(gtk::License::Gpl30)
                .website("https://github.com/xap3y/sharex-linux")
                .comments("Screenshot capture for XFCE on X11")
                .copyright(
                    "ShareX artwork © 2007–2026 ShareX Team · Fugue icons by Yusuke Kamiyamane",
                )
                .build()
                .present();
        });
        let weak = Rc::downgrade(&dashboard);
        dashboard.history.connect_row_selected(move |_, row| {
            if let Some(view) = weak.upgrade() {
                let files = view.files.borrow();
                let file = row.and_then(|row| files.get(row.index() as usize));
                view.preview.set_filename(file);
                drop(files);
                if let Some(row) = row
                    && let Some(tile) = view.gallery.child_at_index(row.index())
                {
                    view.gallery.select_child(&tile);
                }
            }
        });
        let weak = Rc::downgrade(&dashboard);
        dashboard.history.connect_row_activated(move |_, _| {
            if let Some(view) = weak.upgrade() {
                view.file_action("open");
            }
        });
        let weak = Rc::downgrade(&dashboard);
        dashboard
            .gallery
            .connect_selected_children_changed(move |gallery| {
                if let Some(view) = weak.upgrade()
                    && let Some(tile) = gallery.selected_children().first()
                {
                    view.history
                        .select_row(view.history.row_at_index(tile.index()).as_ref());
                }
            });
        let weak = Rc::downgrade(&dashboard);
        dashboard.gallery.connect_child_activated(move |_, _| {
            if let Some(view) = weak.upgrade() {
                view.file_action("open");
            }
        });
        dashboard.bind_context_menu();
        let weak = Rc::downgrade(&dashboard);
        clear.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.clear_history();
            }
        });
        dashboard
    }

    fn clear_history(self: &Rc<Self>) {
        self.confirm(
            "Clear cached screenshots and links? Saved files will be kept.",
            "Clear",
            move |view| {
                let result = actions::clear_history(0);
                view.refresh();
                view.report(result, "History cleared");
            },
        );
    }

    fn bind_context_menu(self: &Rc<Self>) {
        for list in [
            self.gallery.upcast_ref::<gtk::Widget>(),
            self.history.upcast_ref(),
        ] {
            let click = gtk::GestureClick::new();
            click.set_button(gdk::BUTTON_SECONDARY);
            let weak = Rc::downgrade(self);
            click.connect_pressed(move |click, _, x, y| {
                let (Some(view), Some(list)) = (weak.upgrade(), click.widget()) else {
                    return;
                };
                let row = if list == view.gallery {
                    view.gallery
                        .child_at_pos(x as i32, y as i32)
                        .and_then(|tile| view.history.row_at_index(tile.index()))
                } else {
                    view.history.row_at_y(y as i32)
                };
                let point = gtk::graphene::Point::new(x as f32, y as f32);
                if let Some(row) = row
                    && let Some(point) = list.compute_point(&view.stack, &point)
                {
                    view.history.select_row(Some(&row));
                    view.context_menu(point.x() as i32, point.y() as i32);
                }
            });
            list.add_controller(click);
        }

        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let Some(view) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let ctrl = modifiers.contains(gdk::ModifierType::CONTROL_MASK);
            let shift = modifiers.contains(gdk::ModifierType::SHIFT_MASK);
            view.file_action(match (ctrl, shift, key.to_lower()) {
                (true, false, gdk::Key::u) => "upload",
                (true, false, gdk::Key::c) => "image",
                (false, false, gdk::Key::Delete) => "remove",
                (false, true, gdk::Key::Delete) => "delete",
                _ => return glib::Propagation::Proceed,
            });
            glib::Propagation::Stop
        });
        self.window.add_controller(keys);
    }

    fn context_menu(self: &Rc<Self>, x: i32, y: i32) {
        let popover = gtk::Popover::new();
        popover.set_has_arrow(false);
        popover.set_position(gtk::PositionType::Bottom);
        popover.set_halign(gtk::Align::Start);
        popover.set_pointing_to(Some(&gdk::Rectangle::new(x, y, 1, 1)));
        popover.set_parent(&self.stack);
        let options = gtk::Box::new(Orientation::Vertical, 0);
        options.add_css_class("options");
        popover.set_child(Some(&options));

        let add = |menu: &gtk::Box, label: &str, icon: &[u8], shortcut: &str, action| {
            let button = command(menu, label, icon);
            if !shortcut.is_empty() {
                let hint = gtk::Label::new(Some(shortcut));
                hint.add_css_class("shortcut");
                button
                    .child()
                    .and_downcast::<gtk::Box>()
                    .expect("menu item box")
                    .append(&hint);
            }
            button.connect_clicked(dismiss_menus);
            let weak = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(view) = weak.upgrade() {
                    view.file_action(action);
                }
            });
            button
        };
        let uploaded = self
            .selected_file()
            .is_some_and(|file| file.with_extension("url").exists());
        let open = menu(&options, "Open", art!("legacy/folder-open-image"));
        add(&open, "File", art!("legacy/monitor-image"), "", "open");
        add(
            &open,
            "Folder",
            art!("legacy/folder-open-image"),
            "",
            "folder",
        );
        add(&open, "URL", art!("menu/drive-globe"), "", "open-url").set_sensitive(uploaded);
        let copy = menu(&options, "Copy", art!("legacy/clipboard"));
        add(
            &copy,
            "Image",
            art!("legacy/monitor-image"),
            "Ctrl+C",
            "image",
        );
        add(&copy, "File", art!("legacy/disk-black"), "", "file");
        add(
            &copy,
            "File path",
            art!("legacy/folder-open-image"),
            "",
            "path",
        );
        add(&copy, "URL", art!("menu/drive-globe"), "", "url").set_sensitive(uploaded);
        add(
            &options,
            "Upload",
            art!("menu/arrow-090"),
            "Ctrl+U",
            "upload",
        );
        add(
            &options,
            "Remove from list",
            art!("legacy/cross"),
            "Del",
            "remove",
        );
        add(
            &options,
            "Delete file locally…",
            art!("legacy/disk-black"),
            "Shift+Del",
            "delete",
        );
        add(
            &options,
            "Clear history…",
            art!("legacy/eraser"),
            "",
            "clear",
        );
        options.append(&gtk::Separator::new(Orientation::Horizontal));
        if self.stack.visible_child_name().as_deref() == Some("list") {
            let icon = art!("menu/application-icon-large");
            add(&options, "Switch to thumbnail view", icon, "", "grid");
        } else {
            let icon = art!("menu/application-blog");
            add(&options, "Switch to list view", icon, "", "list");
        }

        popover.connect_closed(|popover| {
            let popover = popover.clone();
            glib::idle_add_local_once(move || popover.unparent());
        });
        popover.popup();
    }

    fn selected_file(&self) -> Option<std::path::PathBuf> {
        let row = self.history.selected_row()?;
        self.files.borrow().get(row.index() as usize).cloned()
    }

    fn delete_local(self: &Rc<Self>, file: std::path::PathBuf) {
        let name = file.file_name().unwrap_or_default().to_owned();
        let saved = self.settings.borrow().folder.join(&name);
        self.confirm(
            &format!("Permanently delete {}?", name.to_string_lossy()),
            "Delete",
            move |view| {
                let result = [&saved, &file, &file.with_extension("url")]
                    .into_iter()
                    .try_for_each(|path| match std::fs::remove_file(path) {
                        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                        _ => Ok(()),
                    });
                view.refresh();
                view.report(result.map_err(Into::into), "Screenshot deleted");
            },
        );
    }

    fn bind(self: &Rc<Self>, app: &gtk::Application) {
        for name in ["dashboard", "tray", "region", "fullscreen", "quit"] {
            let action = gio::SimpleAction::new(name, None);
            let weak = Rc::downgrade(self);
            let application = app.downgrade();
            action.connect_activate(move |_, _| {
                let (Some(view), Some(app)) = (weak.upgrade(), application.upgrade()) else {
                    return;
                };
                match name {
                    "dashboard" => view.open(&app),
                    "tray" => view.start_tray(&app, true),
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
                    view.message(
                        "Configure an image uploader first, then enable Upload image to host.",
                    );
                    destinations::custom(&view);
                    return;
                }
                view.change(|settings| match index {
                    0 => settings.save = enabled,
                    1 => settings.upload = enabled,
                    2 => settings.copy_image = enabled,
                    3 => settings.copy_file = enabled,
                    4 => settings.copy_url = enabled,
                    _ => settings.open_url = enabled,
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
            settings.copy_url,
            settings.open_url,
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

    pub(crate) fn change(&self, edit: impl FnOnce(&mut Settings)) -> bool {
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

    fn open(&self, app: &gtk::Application) {
        if self.capturing.get() {
            return;
        }
        self.start_tray(app, false);
        self.window.present();
        self.refresh();
    }

    fn start_tray(&self, app: &gtk::Application, wait_for_panel: bool) {
        // The attached window keeps the application running while it is hidden.
        self.window.set_application(Some(app));
        if self.tray.borrow().is_none() {
            match tray::start(wait_for_panel) {
                Ok(handle) => {
                    self.window.set_hide_on_close(true);
                    self.tray.replace(Some(handle));
                }
                Err(error) => self.message(&format!("Panel icon unavailable: {error}")),
            }
        }
    }

    fn capture(self: &Rc<Self>, app: &gtk::Application, fullscreen: bool) {
        if self.capturing.replace(true) {
            return;
        }
        let visible = self.window.is_visible();
        if visible {
            self.window.set_visible(false);
        }
        // The previous preview must be off the screen before the next capture.
        let toast = self.toast.upgrade();
        if let Some(toast) = &toast {
            toast.close();
        }
        let hold = app.hold();
        let app = app.clone();
        let state = self.clone();
        let delay = if visible || toast.is_some() { 160 } else { 0 };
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
        if let Some(file) = &cached
            && let Some(app) = gio::Application::default().and_downcast::<gtk::Application>()
        {
            match toast::show(&app, &result.image, file) {
                Ok(window) => self.toast.set(Some(&window)),
                Err(error) => errors.push(format!("Preview: {error}")),
            }
        }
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
        let copy_url = self.settings.borrow().copy_url;
        let open_url = self.settings.borrow().open_url;
        let state = self.clone();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                host.send(&name, data).map_err(|error| error.to_string())
            })
            .await;
            match result {
                Ok(Ok(upload)) => {
                    let url = upload.url;
                    if copy_url && let Err(error) = actions::copy_text(&url) {
                        state.problem(&format!("Cannot copy upload URL: {error}"));
                    }
                    if open_url {
                        self::open_url(&url);
                    }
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

    fn preferences(self: &Rc<Self>, tasks: bool) {
        let title = if tasks {
            "Task settings"
        } else {
            "Application settings"
        };
        let window = gtk::Window::builder()
            .title(format!("XFCE Capture - {title}"))
            .transient_for(&self.window)
            .modal(true)
            .default_width(605)
            .default_height(360)
            .build();
        window.add_css_class("classic");
        let body = gtk::Box::new(Orientation::Horizontal, 12);
        body.add_css_class("inset");
        let pages = gtk::Stack::new();
        pages.set_hexpand(true);
        let side = gtk::StackSidebar::new();
        side.set_stack(&pages);
        side.set_width_request(165);
        body.append(&side);
        body.append(&pages);
        let paths = gtk::Box::new(Orientation::Vertical, 8);
        let browse = gtk::Button::with_label("Browse…");
        let weak = Rc::downgrade(self);
        browse.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.folder.emit_clicked();
            }
        });
        paths.append(&heading("Screenshots folder"));
        let location = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .selectable(true)
            .build();
        self.folder
            .bind_property("tooltip-text", &location, "label")
            .sync_create()
            .build();
        paths.append(&location);
        paths.append(&browse);
        if !tasks {
            pages.add_titled(&paths, Some("paths"), "Paths");
        }
        for (start, end, title) in [(0, 4, "After capture tasks"), (4, 6, "After upload tasks")] {
            let group = gtk::Box::new(Orientation::Vertical, 8);
            group.append(&heading(title));
            for check in &self.checks[start..end] {
                let mirror =
                    gtk::CheckButton::with_label(check.label().as_deref().unwrap_or_default());
                check
                    .bind_property("active", &mirror, "active")
                    .bidirectional()
                    .sync_create()
                    .build();
                group.append(&mirror);
            }
            pages.add_titled(&group, Some(title), title);
        }
        if tasks {
            pages.add_titled(&paths, Some("paths"), "Paths");
        }
        window.set_child(Some(&body));
        window.present();
    }

    fn show_mode(&self, mode: &str) {
        self.stack
            .set_visible_child_name(if self.files.borrow().is_empty() {
                "empty"
            } else {
                mode
            });
    }

    fn open_folder(&self, folder: std::path::PathBuf) {
        if let Err(error) = std::fs::create_dir_all(&folder) {
            self.problem(&error.to_string());
            return;
        }
        self.launch(&folder);
    }

    fn launch(&self, path: &Path) {
        let status = self.status.downgrade();
        gtk::FileLauncher::new(Some(&gio::File::for_path(path))).launch(
            Some(&self.window),
            gio::Cancellable::NONE,
            move |result| {
                if let Err(error) = result
                    && let Some(status) = status.upgrade()
                {
                    status.set_label(&error.to_string());
                }
            },
        );
    }

    fn file_action(self: &Rc<Self>, action: &str) {
        let Some(file) = self.selected_file() else {
            self.message("Select a screenshot first.");
            return;
        };
        let result = match action {
            "open" => return self.launch(&file),
            "folder" => return self.launch(file.parent().unwrap_or(&file)),
            "clear" => return self.clear_history(),
            "grid" | "list" => return self.show_mode(action),
            "delete" => return self.delete_local(file),
            "remove" => {
                let result = actions::forget(&file);
                self.refresh();
                return self.report(result, "Moved to trash");
            }
            "path" => actions::copy_text(&file.to_string_lossy()),
            "upload" => return self.upload_file(&file, true),
            "file" => actions::copy(None, Some(&file)),
            "image" => std::fs::read(&file)
                .map_err(Into::into)
                .and_then(|bytes| actions::copy(Some(&bytes), None)),
            _ => match std::fs::read_to_string(file.with_extension("url")) {
                Ok(url) if action == "open-url" => return open_url(&url),
                Ok(url) => actions::copy_text(&url),
                Err(_) => Err("This screenshot has no upload URL.".into()),
            },
        };
        self.report(result, "Copied to clipboard");
    }

    fn pick_upload(self: &Rc<Self>) {
        let dialog = gtk::FileDialog::builder().title("Upload PNG image").build();
        let weak = Rc::downgrade(self);
        dialog.open(Some(&self.window), gio::Cancellable::NONE, move |result| {
            if let Some(view) = weak.upgrade()
                && let Ok(file) = result
                && let Some(path) = file.path()
            {
                view.upload_file(&path, false);
            }
        });
    }

    fn upload_file(self: &Rc<Self>, file: &Path, cached: bool) {
        let Some(host) = self.settings.borrow().host().cloned() else {
            self.message("Configure an image uploader first.");
            return;
        };
        let bytes = match std::fs::read(file) {
            Ok(bytes) if bytes.starts_with(b"\x89PNG\r\n\x1a\n") => bytes,
            _ => {
                self.message("Choose a readable PNG file.");
                return;
            }
        };
        let name = file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        self.message(&format!("Uploading to {}…", host.name));
        self.upload(host, name, bytes, cached.then(|| file.to_owned()));
    }

    fn refresh(&self) {
        if !self.window.is_visible() {
            return;
        }
        let files = match actions::recent() {
            Ok(files) => files,
            Err(error) => {
                self.message(&error.to_string());
                return;
            }
        };
        let list = self.stack.visible_child_name().as_deref() == Some("list");
        while let Some(row) = self.history.row_at_index(0) {
            self.history.remove(&row);
        }
        while let Some(child) = self.gallery.child_at_index(0) {
            self.gallery.remove(&child);
        }
        for file in &files {
            let line = gtk::Box::new(Orientation::Horizontal, 0);
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let url = std::fs::read_to_string(file.with_extension("url")).unwrap_or_default();
            let state = if url.is_empty() {
                "Captured"
            } else {
                "Uploaded"
            };
            for (text, width) in [(name.as_ref(), 184), (state, 74), (url.as_str(), 60)] {
                let cell = gtk::Label::builder()
                    .label(text)
                    .width_request(width)
                    .max_width_chars(1)
                    .ellipsize(gtk::pango::EllipsizeMode::Middle)
                    .xalign(0.0)
                    .hexpand(width == 60)
                    .tooltip_text(text)
                    .build();
                line.append(&cell);
            }
            self.history.append(&line);
            let preview = gtk::Picture::new();
            preview.set_size_request(THUMBNAIL.0, THUMBNAIL.1);
            if let Ok(image) =
                gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(file, THUMBNAIL.0, THUMBNAIL.1, true)
            {
                preview.set_pixbuf(Some(&image));
            }
            let title = gtk::Label::builder()
                .label(name.as_ref())
                .max_width_chars(1)
                .hexpand(true)
                .ellipsize(gtk::pango::EllipsizeMode::Middle)
                .build();
            title.add_css_class("tile-name");
            let tile = gtk::Box::new(Orientation::Vertical, 0);
            tile.set_tooltip_text(Some(name.as_ref()));
            tile.append(&title);
            tile.append(&preview);
            self.gallery.insert(&tile, -1);
        }
        self.files.replace(files);
        self.history
            .select_row(self.history.row_at_index(0).as_ref());
        self.show_mode(if list { "list" } else { "grid" });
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
