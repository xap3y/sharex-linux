use crate::uploader::Host;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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
    pub copy_url: bool,
    pub open_url: bool,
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
            copy_url: false,
            open_url: false,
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
        let mut settings: Self = serde_json::from_slice(&data)?;
        for host in &mut settings.hosts {
            host.migrate();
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

/// Moves a cached screenshot to the trash together with its upload link.
pub fn forget(file: &Path) -> Result<()> {
    gio::File::for_path(file).trash(gio::Cancellable::NONE)?;
    let link = file.with_extension("url");
    if link.try_exists()? {
        fs::remove_file(link)?;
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
    copy_bytes(mime, data)
}

pub fn copy_text(text: &str) -> Result<()> {
    copy_bytes("UTF8_STRING", text.as_bytes())
}

fn copy_bytes(mime: &str, data: &[u8]) -> Result<()> {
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
