use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{Orientation, gio, glib};

use crate::dashboard::Dashboard;
use crate::screen::Result;
use crate::uploader::{Fields, Host};

fn column() -> gtk::Box {
    gtk::Box::new(Orientation::Vertical, 4)
}

fn row() -> gtk::Box {
    gtk::Box::new(Orientation::Horizontal, 8)
}

fn label(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(0.0).build()
}

fn field(parent: &gtk::Box, title: &str, widget: &impl IsA<gtk::Widget>) {
    let caption = label(title);
    caption.set_mnemonic_widget(Some(widget));
    parent.append(&caption);
    parent.append(widget);
}

fn entry(parent: &gtk::Box, title: &str, value: &str) -> gtk::Entry {
    let input = gtk::Entry::builder()
        .text(value)
        .hexpand(true)
        .width_chars(8)
        .build();
    field(parent, title, &input);
    input
}

fn choices(parent: &gtk::Box, title: &str, options: &[&str], selected: usize) -> gtk::DropDown {
    let menu = gtk::DropDown::from_strings(options);
    menu.set_selected(selected as u32);
    menu.set_hexpand(true);
    field(parent, title, &menu);
    menu
}

fn scroll(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .child(child)
        .vexpand(true)
        .hexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build()
}

fn dialog(view: &Dashboard, title: &str, width: i32, height: i32) -> gtk::Window {
    let window = gtk::Window::builder()
        .title(format!("XFCE Capture - {title}"))
        .transient_for(&view.window)
        .modal(true)
        .default_width(width)
        .default_height(height)
        .build();
    window.add_css_class("classic");
    window
}

fn status() -> gtk::Label {
    let output = label("");
    output.set_hexpand(true);
    output.set_selectable(true);
    output.set_wrap(true);
    output.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    output.set_max_width_chars(65);
    output
}

fn pairs(parent: &gtk::Box, title: &str, data: &Fields, secret: bool) -> gtk::ListBox {
    let group = column();
    group.set_vexpand(true);
    let controls = row();
    let heading = label(title);
    heading.set_hexpand(true);
    controls.append(&heading);
    let add = gtk::Button::with_label("+");
    add.set_tooltip_text(Some(&format!("Add {title}")));
    controls.append(&add);
    group.append(&controls);
    let table = gtk::ListBox::new();
    table.set_selection_mode(gtk::SelectionMode::None);
    let pane = scroll(&table);
    pane.set_min_content_height(66);
    group.append(&pane);
    parent.append(&group);
    for (name, value) in data {
        pair(&table, name, value, secret);
    }
    pair(&table, "", "", secret);
    let list = table.clone();
    add.connect_clicked(move |_| pair(&list, "", "", secret));
    table
}

fn pair(table: &gtk::ListBox, key: &str, value: &str, secret: bool) {
    let line = gtk::Box::new(Orientation::Horizontal, 1);
    let name = gtk::Entry::builder()
        .text(key)
        .placeholder_text("Name")
        .width_chars(7)
        .hexpand(true)
        .build();
    let data = gtk::Entry::builder()
        .text(value)
        .placeholder_text("Value")
        .width_chars(10)
        .visibility(!secret)
        .hexpand(true)
        .build();
    if secret {
        data.set_icon_from_icon_name(
            gtk::EntryIconPosition::Secondary,
            Some("view-reveal-symbolic"),
        );
        data.connect_icon_press(|entry, _| {
            entry.set_visibility(!gtk::prelude::EntryExt::is_visible(entry))
        });
    }
    let remove = gtk::Button::with_label("−");
    remove.set_tooltip_text(Some("Remove row"));
    line.append(&name);
    line.append(&data);
    line.append(&remove);
    table.append(&line);
    let weak = table.downgrade();
    remove.connect_clicked(move |button| {
        if let Some(table) = weak.upgrade()
            && let Some(row) = button.ancestor(gtk::ListBoxRow::static_type())
        {
            table.remove(&row);
        }
    });
}

fn read_pairs(table: &gtk::ListBox) -> Result<Fields> {
    let mut fields = Fields::new();
    let mut index = 0;
    while let Some(row) = table.row_at_index(index) {
        index += 1;
        let line = row.child().expect("field row");
        let key = line
            .first_child()
            .and_downcast::<gtk::Entry>()
            .expect("name");
        let value = key
            .next_sibling()
            .and_downcast::<gtk::Entry>()
            .expect("value")
            .text();
        let name = key.text().trim().to_owned();
        if name.is_empty() && value.is_empty() {
            continue;
        }
        if name.is_empty() || fields.insert(name, value.to_string()).is_some() {
            return Err("Each row needs a unique name.".into());
        }
    }
    Ok(fields)
}

const METHODS: [&str; 3] = ["POST", "PUT", "PATCH"];
const TYPES: [&str; 3] = [
    "ImageUploader",
    "FileUploader",
    "ImageUploader, FileUploader",
];

struct Form {
    preset: Option<String>,
    panel: gtk::Box,
    name: gtk::Entry,
    kind: gtk::DropDown,
    method: gtk::DropDown,
    url: gtk::Entry,
    parameters: gtk::ListBox,
    headers: gtk::ListBox,
    body: gtk::DropDown,
    arguments: gtk::ListBox,
    file: gtk::Entry,
    response: gtk::Entry,
    thumbnail: gtk::Entry,
    deletion: gtk::Entry,
    error: gtk::Entry,
}

impl Form {
    fn new(host: &Host) -> Self {
        let panel = column();
        let top = row();
        top.set_homogeneous(true);
        let left = column();
        let right = column();
        let name = entry(&left, "Name:", &host.name);
        let selected = match host.destination_type.as_str() {
            "ImageUploader" => 0,
            "FileUploader" => 1,
            _ => 2,
        };
        let kind = choices(
            &right,
            "Destination type:",
            &["Image uploader", "File uploader", "Image and file uploader"],
            selected,
        );
        top.append(&left);
        top.append(&right);
        panel.append(&top);

        let request = row();
        let method_box = column();
        let selected = METHODS
            .iter()
            .position(|m| *m == host.request_method)
            .unwrap_or(0);
        let method = choices(&method_box, "Method:", &METHODS, selected);
        method.set_hexpand(false);
        request.append(&method_box);
        let url_box = column();
        let url = entry(&url_box, "Request URL:", &host.url);
        url.set_placeholder_text(Some("https://example.org/upload"));
        request.append(&url_box);
        panel.append(&request);

        let middle = row();
        middle.set_homogeneous(true);
        let left = column();
        let right = column();
        let parameters = pairs(&left, "URL parameters:", &host.parameters, false);
        let headers = pairs(&left, "Headers:", &host.headers, true);
        let body = choices(
            &right,
            "Body:",
            &["Multipart form data", "Binary"],
            usize::from(host.body == "Binary"),
        );
        let multipart = column();
        let arguments = pairs(&multipart, "Arguments:", &host.arguments, false);
        let file = entry(&multipart, "File form name:", &host.file_form_name);
        multipart.set_sensitive(body.selected() == 0);
        right.append(&multipart);
        body.connect_selected_notify(move |body| multipart.set_sensitive(body.selected() == 0));
        middle.append(&left);
        middle.append(&right);
        panel.append(&middle);
        let result = row();
        let url_group = column();
        let response = entry(&url_group, "URL:", &host.response);
        response.set_placeholder_text(Some("{response} or {json:data.url}"));
        result.append(&url_group);
        let syntax = gtk::Button::with_label("Test…");
        syntax.set_valign(gtk::Align::End);
        syntax.set_tooltip_text(Some("Test response parsing locally"));
        result.append(&syntax);
        panel.append(&result);
        let thumbnail = entry(&panel, "Thumbnail URL:", &host.thumbnail);
        let deletion = entry(&panel, "Deletion URL:", &host.deletion);
        let error = entry(&panel, "Error message:", &host.error_message);
        let fields = [
            response.clone(),
            thumbnail.clone(),
            deletion.clone(),
            error.clone(),
        ];
        syntax.connect_clicked(move |button| {
            let Some(parent) = button.root().and_downcast::<gtk::Window>() else {
                return;
            };
            let window = gtk::Window::builder()
                .transient_for(&parent)
                .modal(true)
                .title("Test response syntax")
                .default_width(510)
                .default_height(320)
                .build();
            window.add_css_class("classic");
            let layout = column();
            layout.add_css_class("inset");
            let input = gtk::TextView::new();
            field(&layout, "Sample response:", &scroll(&input));
            let test = gtk::Button::with_label("Test");
            let output = status();
            layout.append(&test);
            layout.append(&output);
            let host = Host::default();
            let mut parser = host;
            parser.response = fields[0].text().to_string();
            parser.thumbnail = fields[1].text().to_string();
            parser.deletion = fields[2].text().to_string();
            parser.error_message = fields[3].text().to_string();
            test.connect_clicked(move |_| {
                let buffer = input.buffer();
                let (start, end) = buffer.bounds();
                let text = buffer.text(&start, &end, false);
                match parser.parse_response(&text) {
                    Ok(upload) => output.set_label(&format!(
                        "URL: {}\nThumbnail URL: {}\nDeletion URL: {}",
                        upload.url, upload.thumbnail, upload.deletion
                    )),
                    Err(error) => output.set_label(&error.to_string()),
                }
            });
            window.set_child(Some(&layout));
            window.present();
        });
        Self {
            preset: host.preset.clone(),
            panel,
            name,
            kind,
            method,
            url,
            parameters,
            headers,
            body,
            arguments,
            file,
            response,
            thumbnail,
            deletion,
            error,
        }
    }

    fn read(&self) -> Result<Host> {
        let mut host = Host::default();
        host.preset = self.preset.clone();
        host.name = self.name.text().trim().into();
        host.destination_type = TYPES[self.kind.selected() as usize].into();
        host.url = self.url.text().trim().into();
        host.request_method = METHODS[self.method.selected() as usize].into();
        host.parameters = read_pairs(&self.parameters)?;
        host.headers = read_pairs(&self.headers)?;
        host.arguments = read_pairs(&self.arguments)?;
        host.body = if self.body.selected() == 0 {
            "MultipartFormData"
        } else {
            "Binary"
        }
        .into();
        host.file_form_name = self.file.text().trim().into();
        host.response = self.response.text().trim().into();
        host.thumbnail = self.thumbnail.text().trim().into();
        host.deletion = self.deletion.text().trim().into();
        host.error_message = self.error.text().trim().into();
        Ok(host)
    }
}

struct Editor {
    forms: RefCell<Vec<Form>>,
    list: gtk::ListBox,
    stack: gtk::Stack,
    active: gtk::DropDown,
    names: gtk::StringList,
    status: gtk::Label,
}

impl Editor {
    fn add(&self, host: Host) {
        let form = Form::new(&host);
        let name = label(&host.name);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        self.list.append(&name);
        self.stack.add_child(&form.panel);
        let row = name
            .parent()
            .and_downcast::<gtk::ListBoxRow>()
            .expect("uploader row");
        self.names.append(&host.name);
        let names = self.names.clone();
        let item = row.downgrade();
        let active = self.active.downgrade();
        form.name.connect_changed(move |entry| {
            let Some(item) = item.upgrade() else { return };
            let Some(menu) = active.upgrade() else { return };
            let index = item.index();
            if index < 0 {
                return;
            }
            let selected = menu.selected();
            let text = entry.text();
            name.set_label(&text);
            names.splice(index as u32, 1, &[&text]);
            menu.set_selected(selected);
        });
        self.forms.borrow_mut().push(form);
        self.list.select_row(Some(&row));
    }

    fn current(&self) -> Result<Host> {
        let row = self
            .list
            .selected_row()
            .ok_or("Select an uploader first.")?;
        self.forms.borrow()[row.index() as usize].read()
    }

    fn remove(&self) {
        let Some(row) = self.list.selected_row() else {
            return;
        };
        let index = row.index() as usize;
        let active = self.active.selected();
        let form = self.forms.borrow_mut().remove(index);
        self.stack.remove(&form.panel);
        self.list.remove(&row);
        self.names.remove(index as u32);
        if active == index as u32 {
            self.active.set_selected(gtk::INVALID_LIST_POSITION);
            self.status
                .set_label("Select a replacement or save to disable automatic uploads.");
        }
        let next = index.min(self.forms.borrow().len().saturating_sub(1));
        self.list
            .select_row(self.list.row_at_index(next as i32).as_ref());
    }

    fn save(&self, view: &Dashboard) -> Result<()> {
        let mut hosts: Vec<Host> = Vec::new();
        for form in self.forms.borrow().iter() {
            let host = form.read()?;
            host.validate()
                .map_err(|error| format!("{}: {error}", host.name))?;
            if hosts
                .iter()
                .any(|other| other.name.eq_ignore_ascii_case(&host.name))
            {
                return Err("Uploader names must be unique.".into());
            }
            hosts.push(host);
        }
        let active = self.active.selected() as usize;
        if !view.change(|settings| {
            settings.hosts = hosts;
            if active >= settings.hosts.len() {
                settings.upload = false;
                settings.active = 0;
            } else {
                settings.active = active;
            }
        }) {
            return Err("Could not save settings.".into());
        }
        Ok(())
    }
}

fn test_upload(host: Host, output: &gtk::Label, test: &gtk::Button) {
    let output = output.clone();
    let test = test.clone();
    test.set_sensitive(false);
    output.set_label("Uploading test image…");
    glib::spawn_future_local(async move {
        let result = gio::spawn_blocking(move || {
            host.send(
                "test.png",
                include_bytes!("../icons/legacy/camera.png").to_vec(),
            )
            .map_err(|error| error.to_string())
        })
        .await;
        match result {
            Ok(Ok(upload)) => output.set_label(&upload.url),
            Ok(Err(error)) => output.set_label(&error),
            Err(_) => output.set_label("Test failed"),
        }
        test.set_sensitive(true);
    });
}

pub fn custom(view: &Rc<Dashboard>) {
    let window = dialog(view, "Custom uploader settings", 984, 660);
    let layout = row();
    layout.add_css_class("inset");
    let sidebar = column();
    sidebar.set_width_request(275);
    layout.append(&sidebar);
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::Single);
    let names = gtk::StringList::new(&[]);
    let active = gtk::DropDown::new(Some(names.clone()), None::<gtk::Expression>);
    let stack = gtk::Stack::new();
    let editor = Rc::new(Editor {
        forms: RefCell::new(Vec::new()),
        list,
        stack,
        active,
        names,
        status: status(),
    });
    let placeholder = label("Select New or Import to add an uploader.");
    editor.stack.add_child(&placeholder);
    let weak = Rc::downgrade(&editor);
    editor.list.connect_row_selected(move |_, row| {
        let Some(editor) = weak.upgrade() else { return };
        let forms = editor.forms.borrow();
        if let Some(form) = row.and_then(|row| forms.get(row.index() as usize)) {
            editor.stack.set_visible_child(&form.panel);
        } else {
            editor.stack.set_visible_child(&placeholder);
        }
    });
    sidebar.append(&label("Uploaders:"));
    let buttons = row();
    buttons.set_homogeneous(true);
    let new = gtk::Button::with_label("New");
    let remove = gtk::Button::with_label("Remove");
    let duplicate = gtk::Button::with_label("Duplicate");
    buttons.append(&new);
    buttons.append(&remove);
    buttons.append(&duplicate);
    sidebar.append(&buttons);
    sidebar.append(&scroll(&editor.list));
    let buttons = row();
    let import = gtk::Button::with_label("Import…");
    let export = gtk::Button::with_label("Export…");
    buttons.append(&import);
    buttons.append(&export);
    sidebar.append(&buttons);
    field(&sidebar, "Image uploader:", &editor.active);
    let test = gtk::Button::with_label("Test image upload");
    test.set_tooltip_text(Some(
        "Send a sample camera icon to the chosen image uploader",
    ));
    sidebar.append(&test);
    editor.status.set_max_width_chars(32);
    sidebar.append(&editor.status);
    let buttons = row();
    let save = gtk::Button::with_label("Save");
    let cancel = gtk::Button::with_label("Cancel");
    buttons.append(&save);
    buttons.append(&cancel);
    sidebar.append(&buttons);
    let pane = scroll(&editor.stack);
    pane.set_min_content_width(430);
    layout.append(&pane);
    window.set_child(Some(&layout));

    let settings = view.settings.borrow();
    for host in &settings.hosts {
        editor.add(host.clone());
    }
    editor.active.set_selected(settings.active as u32);
    editor
        .list
        .select_row(editor.list.row_at_index(settings.active as i32).as_ref());
    let state = editor.clone();
    new.connect_clicked(move |_| {
        let mut host = Host::default();
        host.name = "New uploader".into();
        state.add(host);
    });
    let state = editor.clone();
    remove.connect_clicked(move |_| state.remove());
    let state = editor.clone();
    duplicate.connect_clicked(move |_| match state.current() {
        Ok(mut host) => {
            host.name.push_str(" (copy)");
            host.preset = None;
            state.add(host);
        }
        Err(error) => state.status.set_label(&error.to_string()),
    });
    let state = editor.clone();
    let parent = window.downgrade();
    import.connect_clicked(move |_| {
        let Some(parent) = parent.upgrade() else {
            return;
        };
        let state = state.clone();
        let picker = gtk::FileDialog::builder()
            .title("Import ShareX uploader (.sxcu)")
            .build();
        picker.open(Some(&parent), gio::Cancellable::NONE, move |result| {
            if let Ok(file) = result {
                let result = file
                    .load_contents(gio::Cancellable::NONE)
                    .map_err(Into::into)
                    .and_then(|(bytes, _)| Host::import(&bytes));
                match result {
                    Ok(host) => state.add(host),
                    Err(error) => state.status.set_label(&error.to_string()),
                }
            }
        });
    });
    let state = editor.clone();
    let parent = window.downgrade();
    export.connect_clicked(move |_| {
        let Some(parent) = parent.upgrade() else {
            return;
        };
        let state = state.clone();
        let bytes = match state.current().and_then(|host| host.export()) {
            Ok(bytes) => bytes,
            Err(error) => {
                state.status.set_label(&error.to_string());
                return;
            }
        };
        let picker = gtk::FileDialog::builder()
            .title("Export uploader including credentials")
            .initial_name("uploader.sxcu")
            .build();
        picker.save(Some(&parent), gio::Cancellable::NONE, move |result| {
            if let Ok(file) = result {
                let result = file.replace_contents(
                    &bytes,
                    None,
                    false,
                    gio::FileCreateFlags::PRIVATE | gio::FileCreateFlags::REPLACE_DESTINATION,
                    gio::Cancellable::NONE,
                );
                if let Err(error) = result {
                    state.status.set_label(&error.to_string());
                }
            }
        });
    });
    let state = editor.clone();
    test.connect_clicked(move |test| {
        let forms = state.forms.borrow();
        let Some(form) = forms.get(state.active.selected() as usize) else {
            state.status.set_label("Select an image uploader first.");
            return;
        };
        match form.read() {
            Ok(host) => test_upload(host, &state.status, test),
            Err(error) => state.status.set_label(&error.to_string()),
        }
    });
    let parent = window.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(window) = parent.upgrade() {
            window.close();
        }
    });
    let parent = window.downgrade();
    let view = view.clone();
    save.connect_clicked(move |_| match editor.save(&view) {
        Ok(()) => {
            if let Some(window) = parent.upgrade() {
                window.close();
            }
        }
        Err(error) => editor.status.set_label(&error.to_string()),
    });
    window.present();
}

pub fn providers(view: &Rc<Dashboard>) {
    let window = dialog(view, "Destination settings", 875, 510);
    let layout = row();
    layout.add_css_class("inset");
    let categories = gtk::ListBox::new();
    categories.set_width_request(185);
    for text in ["Image uploaders", "Custom uploaders"] {
        categories.append(&label(text));
    }
    categories.select_row(categories.row_at_index(0).as_ref());
    layout.append(&categories);
    let tabs = gtk::Notebook::new();
    tabs.set_hexpand(true);
    for provider in ["Imgur", "Chevereto", "vgy.me"] {
        let page = column();
        page.add_css_class("inset");
        let settings = view.settings.borrow();
        let existing = settings
            .hosts
            .iter()
            .position(|host| host.preset.as_deref() == Some(provider));
        let saved = existing.map(|index| &settings.hosts[index]);
        let (endpoint, key_label, key) = match provider {
            "Imgur" => (
                "https://api.imgur.com/3/upload",
                "Client ID (anonymous upload):",
                saved
                    .and_then(|host| host.headers.get("Authorization"))
                    .and_then(|value| value.strip_prefix("Client-ID ")),
            ),
            "Chevereto" => (
                saved.map_or("", |host| &host.url),
                "API key:",
                saved
                    .and_then(|host| host.arguments.get("key"))
                    .map(String::as_str),
            ),
            _ => (
                "https://vgy.me/upload",
                "User key (optional):",
                saved
                    .and_then(|host| host.arguments.get("userkey"))
                    .map(String::as_str),
            ),
        };
        let url = entry(&page, "Upload URL:", endpoint);
        url.set_editable(provider == "Chevereto");
        url.set_placeholder_text(Some("https://example.org/api/1/upload"));
        let secret = entry(&page, key_label, key.unwrap_or_default());
        secret.set_visibility(false);
        let direct = gtk::CheckButton::with_label("Use direct link");
        direct.set_active(saved.is_none_or(|host| {
            !host.response.contains("viewer") && !host.response.contains("imgur.com/")
        }));
        if provider != "vgy.me" {
            page.append(&direct);
        }
        let buttons = row();
        let save = gtk::Button::with_label("Save and select");
        let test = gtk::Button::with_label("Test image upload");
        buttons.append(&save);
        buttons.append(&test);
        page.append(&buttons);
        let output = status();
        page.append(&output);
        tabs.append_page(&page, Some(&label(provider)));
        let profile = Rc::new(move || -> Result<Host> {
            let mut host = Host::default();
            host.name = provider.into();
            host.preset = Some(provider.into());
            host.url = url.text().trim().into();
            let key = secret.text().trim().to_owned();
            if key.is_empty() && provider != "vgy.me" {
                return Err("Enter the credentials for this uploader.".into());
            }
            match provider {
                "Imgur" => {
                    host.headers
                        .insert("Authorization".into(), format!("Client-ID {key}"));
                    host.file_form_name = "image".into();
                    host.response = if direct.is_active() {
                        "{json:data.link}"
                    } else {
                        "https://imgur.com/{json:data.id}"
                    }
                    .into();
                }
                "Chevereto" => {
                    host.arguments.insert("key".into(), key);
                    host.file_form_name = "source".into();
                    host.response = if direct.is_active() {
                        "{json:image.url}"
                    } else {
                        "{json:image.url_viewer}"
                    }
                    .into();
                }
                _ => {
                    if !key.is_empty() {
                        host.arguments.insert("userkey".into(), key);
                    }
                    host.response = "{json:image}".into();
                }
            }
            host.validate()?;
            Ok(host)
        });
        let check = profile.clone();
        let feedback = output.clone();
        test.connect_clicked(move |test| match check() {
            Ok(host) => test_upload(host, &feedback, test),
            Err(error) => feedback.set_label(&error.to_string()),
        });
        let weak = window.downgrade();
        let view = view.clone();
        save.connect_clicked(move |_| {
            let host = match profile() {
                Ok(host) => host,
                Err(error) => {
                    output.set_label(&error.to_string());
                    return;
                }
            };
            if view.settings.borrow().hosts.iter().enumerate().any(|(index, other)| {
                Some(index) != existing && other.name.eq_ignore_ascii_case(&host.name)
            }) {
                output.set_label("A custom uploader already uses this name. Rename it in Custom uploader settings first.");
                return;
            }
            let saved = view.change(|settings| {
                if let Some(index) = existing {
                    settings.hosts[index] = host;
                    settings.active = index;
                } else {
                    settings.hosts.push(host);
                    settings.active = settings.hosts.len() - 1;
                }
            });
            if saved && let Some(window) = weak.upgrade() {
                window.close();
            }
        });
    }
    layout.append(&tabs);
    let weak = window.downgrade();
    let view = view.clone();
    categories.connect_row_selected(move |_, selected| {
        if selected.is_some_and(|row| row.index() == 1)
            && let Some(window) = weak.upgrade()
        {
            window.close();
            custom(&view);
        }
    });
    window.set_child(Some(&layout));
    window.present();
}
