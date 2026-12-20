# XFCE Capture — notices and changes

## ShareX

ShareX - A program that allows you to take screenshots and share any file type
Copyright (c) 2007-2026 ShareX Team

This distribution includes the original GNU General Public License, version 3,
in [LICENSE](LICENSE). XFCE Capture is distributed under GPL-3.0-or-later,
without any warranty, including the implied warranties of merchantability
or fitness for a particular purpose.

The following menu and toolbar PNG files were copied unchanged from ShareX.

- [Toolbar artwork](icons/legacy/) retains the original v19.0.0 filenames. [Upstream resources](https://github.com/ShareX/ShareX/tree/v19.0.0/ShareX.ScreenCaptureLib/Resources)
- [Menu artwork](icons/menu/) retains the original v21.0.0 filenames. [Upstream resources](https://github.com/ShareX/ShareX/tree/v21.0.0/ShareX/Resources)

ShareX credits Yusuke Kamiyamane for the icons. The Fugue icon collection
is licensed under Creative Commons Attribution 3.0. [Upstream credits](https://github.com/ShareX/ShareX/blob/v19.0.0/ShareX/Forms/AboutForm.cs) · [Fugue Icons](https://p.yusukekamiyamane.com/) · [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/)

## Changes by xap3y — 2026-12-19

This unofficial Linux implementation uses Rust, GTK 4 and X11. It implements
screen capture and annotation with a toolbar based on the classic ShareX
layout. It adds XFCE panel integration, local screenshot history, configurable
post-capture actions and multipart upload profiles.

## Changes — 2026-12-20

The desktop and tray now use the theme's `camera-photo` icon. The main window
and upload settings follow the classic ShareX v21.0.0 layout. The GTK
implementation adds destination presets and a custom uploader editor.

The Linux source, dependency lockfile, desktop entry and build instructions
are included in [sharex-linux](https://github.com/xap3y/sharex-linux).
Keep these notices and the license with redistributed copies.
