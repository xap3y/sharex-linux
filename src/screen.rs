use std::io;

use gtk::cairo::{Format, ImageSurface};
use gtk::prelude::*;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    self, AtomEnum, ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt, ImageFormat,
    ImageOrder, InputFocus, MapState, StackMode,
};
use x11rb::rust_connection::RustConnection;
use x11rb::{CURRENT_TIME, NONE};

use crate::editor::Region;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct Screen {
    connection: RustConnection,
    pub image: ImageSurface,
    pub windows: Vec<Region>,
    pub toolbar_area: Region,
}

impl Screen {
    pub fn capture() -> Result<Self> {
        let (connection, index) = x11rb::connect(None)?;
        let setup = connection.setup();
        let screen = &setup.roots[index];
        let geometry = connection.get_geometry(screen.root)?.reply()?;
        let (width, height) = (geometry.width, geometry.height);
        let reply = connection
            .get_image(
                ImageFormat::Z_PIXMAP,
                screen.root,
                0,
                0,
                width,
                height,
                u32::MAX,
            )?
            .reply()?;
        let format = setup
            .pixmap_formats
            .iter()
            .find(|format| format.depth == reply.depth)
            .ok_or("X11 did not provide the screenshot pixel format")?;
        let visual = screen
            .allowed_depths
            .iter()
            .flat_map(|depth| &depth.visuals)
            .find(|visual| visual.visual_id == screen.root_visual)
            .ok_or("X11 did not provide the screen visual")?;
        let bits = usize::from(format.bits_per_pixel);
        let pad = usize::from(format.scanline_pad);
        if !matches!(bits, 16 | 24 | 32)
            || pad == 0
            || visual.class != xproto::VisualClass::TRUE_COLOR
        {
            return Err("The X11 screen must use a supported TrueColor visual".into());
        }

        let source_stride = (usize::from(width) * bits).div_ceil(pad) * pad / 8;
        let width = i32::from(width);
        let height = i32::from(height);
        let stride = Format::Rgb24.stride_for_width(width as u32)?;
        let little_endian = setup.image_byte_order == ImageOrder::LSB_FIRST;
        if reply.data.len() < source_stride * height as usize {
            return Err("X11 returned a truncated screenshot".into());
        }

        let mut pixels = vec![0; stride as usize * height as usize];
        let channel = |pixel: u32, mask: u32| {
            let shift = mask.trailing_zeros();
            let maximum = mask >> shift;
            u32::try_from(u64::from((pixel & mask) >> shift) * 255 / u64::from(maximum))
                .expect("normalized channel fits in u32")
        };

        for (source, target) in reply
            .data
            .chunks_exact(source_stride)
            .zip(pixels.chunks_exact_mut(stride as usize))
        {
            for (source, target) in source
                .chunks_exact(bits / 8)
                .zip(target.as_chunks_mut::<4>().0.iter_mut())
                .take(width as usize)
            {
                let mut bytes = [0; 4];
                let pixel = if little_endian {
                    bytes[..source.len()].copy_from_slice(source);
                    u32::from_le_bytes(bytes)
                } else {
                    bytes[4 - source.len()..].copy_from_slice(source);
                    u32::from_be_bytes(bytes)
                };
                let rgb = (channel(pixel, visual.red_mask) << 16)
                    | (channel(pixel, visual.green_mask) << 8)
                    | channel(pixel, visual.blue_mask);
                target.copy_from_slice(&rgb.to_ne_bytes());
            }
        }

        let image = ImageSurface::create_for_data(pixels, Format::Rgb24, width, height, stride)?;
        let bounds = Region::new(0, 0, width, height);
        let windows = desktop_windows(&connection, screen.root, bounds).unwrap_or_default();
        let toolbar_area = toolbar_monitor(&connection, screen.root).unwrap_or(bounds);
        Ok(Self {
            connection,
            image,
            windows,
            toolbar_area,
        })
    }

    pub fn prepare_overlay(&self, window: &gtk::Window) -> Result<()> {
        let area = Region::new(0, 0, self.image.width(), self.image.height());
        place(&self.connection, window, area)
    }

    pub fn focus_overlay(&self, window: &gtk::Window) -> Result<()> {
        let (display, xid) = x11_surface(window)?;
        display.sync();
        self.connection
            .configure_window(xid, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))?
            .check()?;
        self.connection
            .set_input_focus(InputFocus::POINTER_ROOT, xid, CURRENT_TIME)?
            .check()?;
        Ok(())
    }
}

/// Takes the window away from the window manager, so it neither moves nor gets focus.
fn place(connection: &RustConnection, window: &gtk::Window, area: Region) -> Result<()> {
    WidgetExt::realize(window);
    let (display, xid) = x11_surface(window)?;
    display.sync();
    connection
        .change_window_attributes(xid, &ChangeWindowAttributesAux::new().override_redirect(1))?
        .check()?;
    connection
        .configure_window(
            xid,
            &ConfigureWindowAux::new()
                .x(area.x)
                .y(area.y)
                .width(area.width as u32)
                .height(area.height as u32),
        )?
        .check()?;
    Ok(())
}

/// Puts the window at the bottom right of the monitor with the pointer, clear of panels.
pub fn place_in_corner(window: &gtk::Window) -> Result<()> {
    const MARGIN: i32 = 12;
    let (connection, index) = x11rb::connect(None)?;
    let root = connection.setup().roots[index].root;
    let pointer = connection.query_pointer(root)?.reply()?;
    let (x, y) = (i32::from(pointer.root_x), i32::from(pointer.root_y));
    let monitors: Vec<_> = WidgetExt::display(window)
        .monitors()
        .iter::<gtk::gdk::Monitor>()
        .flatten()
        .filter_map(|monitor| monitor.downcast::<gdk_x11::X11Monitor>().ok())
        .collect();
    let area = monitors
        .iter()
        .find(|monitor| monitor.geometry().contains_point(x, y))
        .or(monitors.first())
        .ok_or("No monitor found")?
        .workarea();
    let (_, width, _, _) = window.measure(gtk::Orientation::Horizontal, -1);
    let (_, height, _, _) = window.measure(gtk::Orientation::Vertical, width);
    place(
        &connection,
        window,
        Region::new(
            area.x() + area.width() - width - MARGIN,
            area.y() + area.height() - height - MARGIN,
            width,
            height,
        ),
    )
}

fn x11_surface(window: &gtk::Window) -> Result<(gtk::gdk::Display, u32)> {
    let surface = window
        .surface()
        .and_downcast::<gdk_x11::X11Surface>()
        .ok_or_else(|| io::Error::other("GTK is not running on X11"))?;
    Ok((surface.display(), surface.xid() as u32))
}

fn desktop_windows(connection: &RustConnection, root: u32, bounds: Region) -> Result<Vec<Region>> {
    let atom = connection
        .intern_atom(true, b"_NET_CLIENT_LIST_STACKING")?
        .reply()?
        .atom;
    let mut windows = Vec::new();
    if atom == NONE {
        return Ok(windows);
    }
    let reply = connection
        .get_property(false, root, atom, AtomEnum::WINDOW, 0, 4096)?
        .reply()?;
    if let Some(ids) = reply.value32() {
        for id in ids.collect::<Vec<_>>().into_iter().rev() {
            let Ok(attributes) = connection.get_window_attributes(id)?.reply() else {
                continue;
            };
            if attributes.map_state != MapState::VIEWABLE {
                continue;
            }
            let Ok(geometry) = connection.get_geometry(id)?.reply() else {
                continue;
            };
            let Ok(position) = connection.translate_coordinates(id, root, 0, 0)?.reply() else {
                continue;
            };
            let region = Region::new(
                i32::from(position.dst_x),
                i32::from(position.dst_y),
                i32::from(geometry.width),
                i32::from(geometry.height),
            );
            if let Some(region) = region.intersection(bounds) {
                windows.push(region);
            }
        }
    }
    Ok(windows)
}

fn toolbar_monitor(connection: &RustConnection, root: u32) -> Option<Region> {
    use x11rb::protocol::randr::ConnectionExt as _;

    let pointer = connection.query_pointer(root).ok()?.reply().ok()?;
    let monitors = connection
        .randr_get_monitors(root, true)
        .ok()?
        .reply()
        .ok()?;
    monitors
        .monitors
        .into_iter()
        .map(|monitor| {
            Region::new(
                i32::from(monitor.x),
                i32::from(monitor.y),
                i32::from(monitor.width),
                i32::from(monitor.height),
            )
        })
        .find(|region| region.contains((f64::from(pointer.root_x), f64::from(pointer.root_y))))
}
