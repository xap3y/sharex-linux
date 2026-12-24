# ShareX Linux · XFCE Capture

XFCE Capture is an unofficial screenshot tool inspired by ShareX. It runs on
XFCE under X11 and uses Rust and GTK 4.

**To copy a screenshot**, run `xfce-capture --region`, drag over the area you
want, then release the left mouse button. Press **Ctrl+V** to paste the image.

**To annotate it first**, hold **Shift** as you release the mouse button.
Use the toolbar at the top of the screen to add an arrow, highlight text, or
pixelate part of the image. Press **Enter** to run your selected actions.

## Build on Arch Linux

You'll need an X11 session, GTK 4.10 or later, and a Rust toolchain that
supports the 2024 edition.

```bash
sudo pacman -S --needed base-devel git rust gtk4 curl xclip
git clone https://github.com/xap3y/sharex-linux.git
cd sharex-linux
cargo build --release --locked
./target/release/xfce-capture
```

To add XFCE Capture to your application menu, run these commands from the
project directory. Make sure your desktop session includes `~/.local/bin`
in its `PATH`.

```bash
install -Dm755 target/release/xfce-capture ~/.local/bin/xfce-capture
install -Dm644 xfce-capture.desktop ~/.local/share/applications/xfce-capture.desktop
```

## Launch XFCE Capture

| Command | What it opens |
| --- | --- |
| `xfce-capture` | Screenshot history, capture settings, and upload hosts |
| `xfce-capture --region` | A selection overlay with rectangle, ellipse, and freehand tools |
| `xfce-capture --fullscreen` | The editor with the entire desktop selected |
| `xfce-capture --tray` | Only the panel icon, without a window |

To capture a region with **Print Screen**, open **Settings → Keyboard → Application Shortcuts**
in XFCE and bind the key to `xfce-capture --region`.

With the XFCE **Status Tray** plugin enabled, closing the main window leaves
the app running in the panel. Left-click the icon to reopen your history.
Right-click it to start a capture or quit.

To start the app in the panel at login, open **Settings → Session and Startup →
Application Autostart** and add the command `xfce-capture --tray`.

## Capture and upload tasks

Open **After capture tasks** in the sidebar to choose what happens after a
capture. **Copy image to clipboard** is enabled by default.

| Action | What it does |
| --- | --- |
| **Save image to file** | Saves a PNG to the folder configured under **Application settings → Paths**. |
| **Upload image to host** | Uses the image uploader chosen under **Destinations**. |
| **Copy image to clipboard** | Copies PNG pixels for pasting into chats or editors. |
| **Copy file to clipboard** | Copies a reference for pasting into a file manager. Uses the cached screenshot when file saving is off. |

When both clipboard actions are enabled, the receiving app chooses the format.
**After upload tasks** can open the returned URL or copy it to the clipboard.
Copying the URL replaces the earlier clipboard contents when the upload finishes.

After each capture, a preview appears in the bottom-right corner. Drag it into
any application that accepts files. It fades out after a few seconds, stays while
the pointer is on it, and disappears when you start another capture.

The main window shows thumbnails of the last 30 screenshots in
`~/.cache/xfce-capture/history/`. Double-click one to open it, or right-click it to
open, copy, upload, or delete it. **Remove from list** (Del) moves the cached copy
to the trash. **Delete file locally** (Shift+Del) permanently deletes the cached copy
and the copy in your screenshots folder. Use **History** for the list view or
**Tools → Clear history** to remove cached copies.

## Upload destinations

- **Destination settings** includes Imgur with a user-supplied Client ID,
  Chevereto with a server URL and API key, and vgy.me with an optional user key.
- **Custom uploader settings** manages profiles and imports or exports compatible
  ShareX `.sxcu` files. It supports POST, PUT, and PATCH with multipart or raw
  PNG bodies, along with URL parameters and HTTP headers.
- **Destinations → Image uploader** selects the profile used for new captures
  and manual uploads.

A custom profile can use `{response}` for a plain-text URL or
`{json:data.url}` to read a URL from a JSON response. **Test…** previews
response parsing locally. **Test image upload** sends a sample PNG to the
selected endpoint.

Existing XFCE Capture profiles load automatically. Settings and exported
profiles contain authentication values in plain text. The application stores
settings at `~/.config/xfce-capture/settings.json` with file permissions
`0600`. It respects `XDG_CONFIG_HOME` and `XDG_CACHE_HOME`.

## Capture shortcuts

| Shortcut | Action |
| --- | --- |
| Hold Shift while releasing the mouse button | Keep the selection open for editing |
| Enter | Run the selected capture actions |
| Ctrl+C / Ctrl+S | Copy the image / open the PNG save dialog |
| Tab / Ctrl+A | Return to rectangle selection / select the entire desktop |
| Ctrl+Z / Ctrl+Y | Undo / redo an annotation |
| V | Select, move, or resize an annotation |
| Delete | Remove the selected annotation |
| R / E / L / A / F | Rectangle / ellipse / line / arrow / freehand |
| T / O / N / H | Text / speech balloon / numbered step / highlight |
| B / P / M | Blur / pixelate / cursor magnifier |
| Esc / right-click | Cancel the current drag or close the overlay |

To keep the selection open after every drag, open the gear menu and turn off
**Run actions on mouse release**.

A new annotation shows its handles right away. Drag the handle at the tip of a
speech balloon to point its tail somewhere else. Moving a blur, pixelate, or magnify
area applies the effect to its new position.

Some toolbar tools are still disabled, including inserting images, stickers, cursor stamps, and the smart eraser.

## License and credits

XFCE Capture is licensed under the GNU General Public License, version 3 or
later (`GPL-3.0-or-later`). ShareX © 2007–2026 ShareX Team. Yusuke Kamiyamane
created the Fugue icons.

When distributing binaries, include the license and copyright notices and
make the complete corresponding source available under section 6 of GPLv3.
For GitHub releases, provide a source archive matching the binary, including
the required dependencies and build instructions.

[Full license](LICENSE) · [Credits, asset sources, and changes dated December 19, 2026](NOTICE.md)
