use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use curl::easy::{Easy, Form, List};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use serde::{Deserialize, Serialize};

use crate::screen::Result;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub save: bool,
    pub upload: bool,
    pub copy_image: bool,
    pub copy_file: bool,
    pub folder: PathBuf,
    pub hosts: Vec<Host>,
    pub active: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            save: false,
            upload: false,
            copy_image: true,
            copy_file: false,
            folder: glib::user_special_dir(glib::UserDirectory::Pictures)
                .unwrap_or_else(glib::home_dir)
                .join("Screenshots"),
            hosts: Vec::new(),
            active: 0,
        }
    }
}

fn config() -> PathBuf {
    glib::user_config_dir().join("xfce-capture/settings.json")
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path.parent().ok_or("Missing parent folder")?)?;
    gio::File::for_path(path).replace_contents(
        bytes,
        None,
        false,
        gio::FileCreateFlags::PRIVATE | gio::FileCreateFlags::REPLACE_DESTINATION,
        gio::Cancellable::NONE,
    )?;
    Ok(())
}

impl Settings {
    pub fn load() -> Result<Self> {
        let data = match fs::read(config()) {
            Ok(data) => data,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(error.into()),
        };
        let settings: Self = serde_json::from_slice(&data)?;
        for host in &settings.hosts {
            host.validate()?;
        }
        Ok(settings)
    }

    pub fn persist(&self) -> Result<()> {
        write_private(&config(), &serde_json::to_vec_pretty(self)?)
    }

    pub fn host(&self) -> Option<&Host> {
        self.hosts.get(self.active)
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Host {
    pub name: String,
    pub url: String,
    pub field: String,
    pub header: String,
    pub value: String,
    pub response_path: String,
}

fn web_url(url: &str) -> bool {
    glib::Uri::parse(url, glib::UriFlags::NONE).is_ok_and(|uri| {
        matches!(uri.scheme().as_str(), "http" | "https")
            && uri.host().is_some_and(|host| !host.is_empty())
            && uri.userinfo().is_none()
            && !url.contains(['\r', '\n', '\\', ' '])
    })
}

impl Host {
    pub fn validate(&self) -> Result<()> {
        if self.name.is_empty() || !web_url(&self.url) {
            return Err("Enter a host name and a valid HTTP or HTTPS upload URL.".into());
        }
        if self.field.is_empty() || self.field.contains(['"', '\r', '\n']) {
            return Err("Enter the multipart file field name.".into());
        }
        if self.header.is_empty() != self.value.is_empty()
            || !self
                .header
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || self.value.contains(['\r', '\n'])
        {
            return Err(
                "Enter both the HTTP header name and its value, or leave both blank.".into(),
            );
        }
        Ok(())
    }

    pub fn send(&self, name: &str, png: Vec<u8>) -> Result<String> {
        self.validate()?;
        let mut client = Easy::new();
        client.url(&self.url)?;
        client.connect_timeout(Duration::from_secs(10))?;
        client.timeout(Duration::from_secs(60))?;
        if !self.header.is_empty() {
            let mut headers = List::new();
            headers.append(&format!("{}: {}", self.header, self.value))?;
            client.http_headers(headers)?;
        }
        let mut form = Form::new();
        form.part(&self.field)
            .buffer(name, png)
            .content_type("image/png")
            .add()?;
        client.httppost(form)?;
        let mut response = Vec::new();
        {
            let mut transfer = client.transfer();
            transfer.write_function(|chunk| {
                if response.len() + chunk.len() > 1024 * 1024 {
                    return Ok(0);
                }
                response.extend_from_slice(chunk);
                Ok(chunk.len())
            })?;
            transfer.perform()?;
        }
        let code = client.response_code()?;
        if !(200..300).contains(&code) {
            return Err(format!("HTTP {code}").into());
        }
        let body = std::str::from_utf8(&response)?.trim();
        if self.response_path.is_empty() && web_url(body) {
            return Ok(body.to_owned());
        }
        let json: serde_json::Value =
            serde_json::from_str(body).map_err(|_| "Upload accepted, but no URL was returned.")?;
        let path = if self.response_path.is_empty() {
            "url"
        } else {
            &self.response_path
        };
        path.split('.')
            .try_fold(&json, |value, key| value.get(key))
            .and_then(|value| value.as_str())
            .filter(|url| web_url(url))
            .map(str::to_owned)
            .ok_or_else(|| format!("Upload accepted, but no URL was found at {path}.").into())
    }
}

pub fn recent() -> Result<Vec<PathBuf>> {
    let dir = glib::user_cache_dir().join("xfce-capture/history");
    if !dir.try_exists()? {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_file()
            && entry
                .file_name()
                .to_string_lossy()
                .starts_with("Screenshot_")
            && path.extension().is_some_and(|ext| ext == "png")
        {
            files.push(path);
        }
    }
    files.sort_unstable_by(|a, b| b.cmp(a));
    Ok(files)
}

pub fn clear_history(keep: usize) -> Result<()> {
    for file in recent()?.into_iter().skip(keep) {
        let link = file.with_extension("url");
        if link.try_exists()? {
            fs::remove_file(link)?;
        }
        fs::remove_file(file)?;
    }
    Ok(())
}

pub fn remember(name: &str, data: &[u8]) -> Result<PathBuf> {
    let path = glib::user_cache_dir()
        .join("xfce-capture/history")
        .join(name);
    write_private(&path, data)?;
    clear_history(30)?;
    Ok(path)
}

pub fn remember_url(file: &Path, url: &str) -> Result<()> {
    if file.exists() {
        write_private(&file.with_extension("url"), url.as_bytes())?;
    }
    Ok(())
}

pub fn save(folder: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let path = folder.join(name);
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    if let Err(error) = output.write_all(bytes) {
        let _ = fs::remove_file(&path);
        return Err(error.into());
    }
    Ok(path)
}

pub fn copy(png: Option<&[u8]>, file: Option<&Path>) -> Result<()> {
    let uri = file.map(|path| format!("{}\r\n", gio::File::for_path(path).uri()));
    let (mime, data) = match (png, uri.as_deref()) {
        (Some(image), Some(uri)) => {
            let clipboard = gdk::Display::default().ok_or("No display")?.clipboard();
            let content = gdk::ContentProvider::new_union(&[
                gdk::ContentProvider::for_bytes("image/png", &glib::Bytes::from(image)),
                gdk::ContentProvider::for_bytes(
                    "text/uri-list",
                    &glib::Bytes::from(uri.as_bytes()),
                ),
            ]);
            clipboard.set_content(Some(&content))?;
            // X11 needs a live selection owner until the next copy.
            let app = gio::Application::default().ok_or("No application")?;
            let hold = app.hold();
            content.add_weak_ref_notify_local(move || drop(hold));
            return Ok(());
        }
        (Some(image), None) => ("image/png", image),
        (None, Some(uri)) => ("text/uri-list", uri.as_bytes()),
        (None, None) => return Ok(()),
    };
    let mut child = Command::new("xclip")
        .args(["-selection", "clipboard", "-t", mime, "-in"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()?;
    let result = child.stdin.take().expect("piped stdin").write_all(data);
    let status = child.wait()?;
    result?;
    if !status.success() {
        return Err(format!("xclip exited with {status}").into());
    }
    Ok(())
}
