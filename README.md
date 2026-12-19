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
install -Dm644 icons/xfce-capture.png ~/.local/share/icons/hicolor/256x256/apps/xfce-capture.png
install -Dm644 xfce-capture.desktop ~/.local/share/applications/xfce-capture.desktop
```

## Launch XFCE Capture

| Command | What it opens |
| --- | --- |
| `xfce-capture` | Screenshot history, capture settings, and upload hosts |
| `xfce-capture --region` | A selection overlay with rectangle, ellipse, and freehand tools |
| `xfce-capture --fullscreen` | The editor with the entire desktop selected |

To capture a region with **Print Screen**, open **Settings → Keyboard → Application Shortcuts**
in XFCE and bind the key to `xfce-capture --region`.

With the XFCE **Status Tray** plugin enabled, closing the main window leaves
the app running in the panel. Left-click the icon to reopen your history.
Right-click it to start a capture or quit.

## Actions after capture

You can combine any of the four actions in the sidebar. Only **Copy to
clipboard** is enabled by default.

| Action | What it does |
| --- | --- |
| **Save to file** | Saves a PNG in the directory you choose under **Save folder**. |
| **Upload to host** | Sends the PNG to the selected host and shows the returned link in your history. |
| **Copy to clipboard** | Copies the image so you can paste it into a chat or image editor. |
| **Copy file** | Copies a file reference so you can paste the PNG into a file manager such as Thunar. |

When both clipboard actions are enabled, the receiving app chooses the format.
If **Save to file** is off, **Copy file** points to the cached screenshot.

XFCE Capture keeps the last 30 screenshots and their upload links in
`~/.cache/xfce-capture/history/`, even when **Save to file** is off.
**Clear history** removes these cached copies. Files saved separately stay in
your chosen folder.

### Add an upload host

1. Click **Add host**. Enter a name, the HTTP POST endpoint, and the name of the file field in the `multipart/form-data` request. The default field is `file`.
2. If the host requires authentication, enter the HTTP header name and value specified by the provider.
3. Leave **JSON URL path** blank if the server returns a plain URL or a top-level JSON field named `url`. For a response like `{"data":{"url":"https://example.org/image.png"}}`, enter `data.url`.
4. Click **Save and select host**, then enable **Upload to host**. Use the **Upload host** dropdown to switch servers for future captures.

The app stores settings, including authentication headers, in plain text in
`~/.config/xfce-capture/settings.json` with file permissions `0600`.
It respects `XDG_CONFIG_HOME` and `XDG_CACHE_HOME` for settings and history.

## Capture shortcuts

| Shortcut | Action |
| --- | --- |
| Hold Shift while releasing the mouse button | Keep the selection open for editing |
| Enter | Run the selected capture actions |
| Ctrl+C / Ctrl+S | Copy the image / open the PNG save dialog |
| Tab / Ctrl+A | Return to rectangle selection / select the entire desktop |
| Ctrl+Z / Ctrl+Y | Undo / redo an annotation |
| R / E / L / A / F | Rectangle / ellipse / line / arrow / freehand |
| T / N / H | Text / numbered step / highlight |
| B / P / M | Blur / pixelate / cursor magnifier |
| Esc / right-click | Cancel the current drag or close the overlay |

To keep the selection open after every drag, open the gear menu and turn off
**Run actions on mouse release**.

Some toolbar tools are still disabled, including selecting existing annotations,
inserting images, stickers, cursor stamps, and the smart eraser.

## License and credits

XFCE Capture is licensed under the GNU General Public License, version 3 or
later (`GPL-3.0-or-later`). ShareX © 2007–2026 ShareX Team. Yusuke Kamiyamane
created the Fugue icons.

When distributing binaries, include the license and copyright notices and
make the complete corresponding source available under section 6 of GPLv3.
For GitHub releases, provide a source archive matching the binary, including
the required dependencies and build instructions.

[Full license](LICENSE) · [Credits, asset sources, and changes dated December 19, 2026](NOTICE.md)
