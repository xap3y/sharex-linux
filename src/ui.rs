use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::gdk::{self, Key, ModifierType};
use gtk::gdk_pixbuf::Pixbuf;
use gtk::glib;
use gtk::prelude::*;
use gtk::{Orientation, gio};

use crate::editor::{Editor, Grip, Mark, Point, Region, SelectionMask, TOOLS, Tool};
use crate::screen::{Result, Screen};

pub struct CaptureResult {
    pub image: Pixbuf,
    pub output: Output,
}

enum Export {
    Automatic,
    Copy,
    SaveAs,
}

pub enum Output {
    Automatic,
    Copied,
    Saved(gio::File),
}

type Completed = Box<dyn Fn(CaptureResult)>;

#[derive(Clone, Copy)]
enum Drag {
    Select {
        start: Point,
        previous: Option<Region>,
        hovered: Option<Region>,
    },
    Move {
        start: Point,
        region: Region,
    },
    Resize {
        anchor: Point,
        previous: Region,
    },
    Draw,
    Edit {
        start: Point,
        grip: Grip,
    },
}

struct Capture {
    screen: Screen,
    editor: RefCell<Editor>,
    drag: Cell<Option<Drag>>,
    editing_text: Cell<bool>,
    saving: Cell<bool>,
    quick_capture: Cell<bool>,
    window: glib::WeakRef<gtk::Window>,
    area: glib::WeakRef<gtk::DrawingArea>,
    status: glib::WeakRef<gtk::Label>,
    tools: RefCell<Vec<(Tool, glib::WeakRef<gtk::ToggleButton>)>>,
    completed: Completed,
}

pub fn show_capture(
    app: &gtk::Application,
    fullscreen: bool,
    completed: Completed,
) -> Result<gtk::Window> {
    let screen = Screen::capture()?;
    let image = screen.image.clone();
    let window = gtk::Window::builder()
        .application(app)
        .title("Region capture")
        .decorated(false)
        .resizable(false)
        .default_width(image.width())
        .default_height(image.height())
        .build();
    window.add_css_class("capture-window");
    let overlay = gtk::Overlay::new();
    // GTK can clamp a default window size to the work area reserved by XFCE.
    // The canvas must cover the entire X11 root, including panels.
    let area = gtk::DrawingArea::builder()
        .content_width(image.width())
        .content_height(image.height())
        .focusable(true)
        .hexpand(true)
        .vexpand(true)
        .build();
    area.set_cursor_from_name(Some("crosshair"));
    overlay.set_child(Some(&area));

    let status = gtk::Label::new(None);
    status.add_css_class("capture-status");
    status.set_wrap(true);
    status.set_max_width_chars(60);
    status.set_halign(gtk::Align::Center);
    status.set_visible(false);

    let capture = Rc::new(Capture {
        screen,
        editor: RefCell::new(Editor::new(image, fullscreen)),
        drag: Cell::new(None),
        editing_text: Cell::new(false),
        saving: Cell::new(false),
        quick_capture: Cell::new(true),
        window: window.downgrade(),
        area: area.downgrade(),
        status: status.downgrade(),
        tools: RefCell::new(Vec::new()),
        completed,
    });

    let tools = build_toolbar(&capture);
    let dock = gtk::Box::new(Orientation::Vertical, 6);
    dock.set_halign(gtk::Align::Start);
    dock.set_valign(gtk::Align::Start);
    let (_, width, _, _) = tools.measure(Orientation::Horizontal, -1);
    let monitor = capture.screen.toolbar_area;
    let desktop = capture.editor.borrow().bounds();
    let left = monitor.x + (monitor.width - width) / 2;
    dock.set_margin_start(left.clamp(0, (desktop.width - width).max(0)));
    dock.set_margin_top(monitor.y.max(0));
    dock.append(&tools);
    dock.append(&status);
    overlay.add_overlay(&dock);
    window.set_child(Some(&overlay));

    let state = capture.clone();
    area.set_draw_func(move |_, cr, _, _| {
        let editor = state.editor.borrow();
        if let Err(error) = editor.draw_overlay(cr) {
            eprintln!("Cannot draw capture: {error}");
        }
    });
    attach_input(&window, &area, &capture);
    capture.screen.prepare_overlay(&window)?;
    let state = capture.clone();
    window.connect_map(move |window| {
        let state = state.clone();
        let window = window.downgrade();
        glib::idle_add_local_once(move || {
            if let Some(window) = window.upgrade()
                && let Err(error) = state.screen.focus_overlay(&window)
            {
                state.message(&format!("Cannot focus the capture window: {error}"));
            }
        });
    });
    window.present();
    area.grab_focus();
    Ok(window)
}

impl Capture {
    fn redraw(&self) {
        if let Some(area) = self.area.upgrade() {
            area.queue_draw();
        }
    }

    fn message(&self, message: &str) {
        if let Some(status) = self.status.upgrade() {
            status.set_label(message);
            status.set_visible(!message.is_empty());
        }
    }

    fn select_tool(&self, tool: Tool) {
        if self.drag.get().is_some() || self.editing_text.get() || self.saving.get() {
            return;
        }
        let mut editor = self.editor.borrow_mut();
        editor.tool = tool;
        editor.hover = None;
        if tool != Tool::Select {
            editor.deselect();
        }
        drop(editor);
        for (item, button) in self.tools.borrow().iter() {
            if let Some(button) = button.upgrade() {
                button.set_active(*item == tool);
            }
        }
        self.message("");
        self.redraw();
    }

    fn point(&self, x: f64, y: f64) -> Point {
        let bounds = self.editor.borrow().bounds();
        (
            x.clamp(0.0, f64::from(bounds.width)),
            y.clamp(0.0, f64::from(bounds.height)),
        )
    }

    fn begin(&self, point: Point) {
        if self.editing_text.get() || self.saving.get() {
            return;
        }
        let mut editor = self.editor.borrow_mut();
        let drag = if let Some((index, grip)) = editor.grip_at(point).ok().flatten() {
            editor.begin_edit(index);
            Drag::Edit { start: point, grip }
        } else if editor.tool == Tool::Select {
            editor.deselect();
            drop(editor);
            self.redraw();
            return;
        } else if !editor.tool.is_region() {
            editor.begin_mark(point);
            Drag::Draw
        } else if let Some(region) = editor.selection {
            let corners = region.corners();
            if let Some(index) = corners.iter().position(|corner| {
                (point.0 - corner.0).abs() <= 7.0 && (point.1 - corner.1).abs() <= 7.0
            }) {
                Drag::Resize {
                    anchor: corners[(index + 2) % 4],
                    previous: region,
                }
            } else if region.contains(point) {
                Drag::Move {
                    start: point,
                    region,
                }
            } else {
                Drag::Select {
                    start: point,
                    previous: Some(region),
                    hovered: None,
                }
            }
        } else {
            Drag::Select {
                start: point,
                previous: None,
                hovered: self.window_at(point),
            }
        };
        if matches!(drag, Drag::Select { .. }) {
            editor.freehand.clear();
            editor.freehand.push(point);
        }
        editor.hover = None;
        self.drag.set(Some(drag));
        self.message("");
    }

    fn window_at(&self, point: Point) -> Option<Region> {
        self.screen
            .windows
            .iter()
            .copied()
            .find(|region| region.contains(point))
    }

    fn update(&self, point: Point) {
        let mut editor = self.editor.borrow_mut();
        editor.pointer = Some(point);
        match self.drag.get() {
            Some(Drag::Select { start, .. }) => {
                if editor.tool == Tool::RegionFreehand {
                    editor.freehand.push(point);
                    let (minimum, maximum) =
                        editor
                            .freehand
                            .iter()
                            .fold((start, start), |(min, max), &(x, y)| {
                                ((min.0.min(x), min.1.min(y)), (max.0.max(x), max.1.max(y)))
                            });
                    editor.selection =
                        Region::between(minimum, maximum).intersection(editor.bounds());
                    editor.draft_mask = editor.selection.map(|region| {
                        SelectionMask::Freehand(
                            editor
                                .freehand
                                .iter()
                                .map(|&(x, y)| {
                                    (
                                        (x - f64::from(region.x)) / f64::from(region.width),
                                        (y - f64::from(region.y)) / f64::from(region.height),
                                    )
                                })
                                .collect(),
                        )
                    });
                } else {
                    editor.selection = Region::between(start, point).intersection(editor.bounds());
                    editor.draft_mask = Some(if editor.tool == Tool::RegionEllipse {
                        SelectionMask::Ellipse
                    } else {
                        SelectionMask::Rectangle
                    });
                }
            }
            Some(Drag::Resize { anchor, previous }) => {
                editor.selection = Region::between(anchor, point)
                    .intersection(editor.bounds())
                    .or(Some(previous));
            }
            Some(Drag::Move { start, region }) => {
                let bounds = editor.bounds();
                let dx = (point.0 - start.0).round() as i32;
                let dy = (point.1 - start.1).round() as i32;
                editor.selection = Some(Region::new(
                    (region.x + dx).clamp(0, bounds.width - region.width),
                    (region.y + dy).clamp(0, bounds.height - region.height),
                    region.width,
                    region.height,
                ));
            }
            Some(Drag::Draw) => {
                if let Some(mark) = &mut editor.pending {
                    mark.update(point);
                }
            }
            Some(Drag::Edit { start, grip }) => {
                if let Err(error) = editor.edit(grip, (point.0 - start.0, point.1 - start.1)) {
                    self.message(&format!("Cannot edit annotation: {error}"));
                }
            }
            None => {
                let cursor = match editor.grip_at(point).ok().flatten() {
                    Some((_, Grip::Move)) => "move",
                    Some(_) => "pointer",
                    None if editor.tool == Tool::Select => "default",
                    None => "crosshair",
                };
                if let Some(area) = self.area.upgrade() {
                    area.set_cursor_from_name(Some(cursor));
                }
                editor.hover = if editor.tool.is_region() && editor.selection.is_none() {
                    self.window_at(point)
                } else {
                    None
                };
            }
        }
        drop(editor);
        self.redraw();
    }

    fn finish(self: &Rc<Self>, point: Point, keep_open: bool) {
        let Some(drag) = self.drag.get() else {
            return;
        };
        self.update(point);
        self.drag.set(None);
        let mut editor = self.editor.borrow_mut();
        match drag {
            Drag::Select {
                previous, hovered, ..
            } => {
                let mask = editor.draft_mask.take();
                editor.freehand.clear();
                let captured = editor.selection.is_some() || hovered.is_some();
                if editor.selection.is_some() {
                    editor.selection_mask = mask.unwrap_or_default();
                } else if hovered.is_some() {
                    editor.selection = hovered;
                    editor.selection_mask = if editor.tool == Tool::RegionEllipse {
                        SelectionMask::Ellipse
                    } else {
                        SelectionMask::Rectangle
                    };
                } else {
                    editor.selection = previous;
                }
                drop(editor);
                if captured && self.quick_capture.get() && !keep_open {
                    self.export(Export::Automatic);
                }
            }
            Drag::Draw => {
                let mark = editor.pending.take();
                drop(editor);
                if let Some(mark) = mark {
                    if mark.requires_text() {
                        self.edit_text(mark);
                    } else {
                        self.commit(mark);
                    }
                }
            }
            Drag::Edit { start, .. } => editor.finish_edit(point != start),
            _ => {}
        }
        self.redraw();
    }

    fn cancel_drag(&self) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        let mut editor = self.editor.borrow_mut();
        match drag {
            Drag::Select { previous, .. } => {
                editor.selection = previous;
                editor.draft_mask = None;
                editor.freehand.clear();
            }
            Drag::Move { region, .. } => editor.selection = Some(region),
            Drag::Resize { previous, .. } => editor.selection = Some(previous),
            Drag::Draw => editor.pending = None,
            Drag::Edit { .. } => editor.cancel_edit(),
        }
        drop(editor);
        self.redraw();
        true
    }

    fn commit(&self, mark: Mark) {
        if let Err(error) = self.editor.borrow_mut().finish_mark(mark) {
            self.message(&format!("Cannot apply annotation: {error}"));
        }
        self.redraw();
    }

    fn edit_text(self: &Rc<Self>, mark: Mark) {
        let Some(area) = self.area.upgrade() else {
            return;
        };
        let (x, y) = mark.start;
        let popover = gtk::Popover::new();
        popover.set_parent(&area);
        popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        let entry = gtk::Entry::builder()
            .placeholder_text("Annotation text")
            .build();
        popover.set_child(Some(&entry));
        self.editing_text.set(true);

        let pending = RefCell::new(Some(mark));
        let state = self.clone();
        let popover_weak = popover.downgrade();
        entry.connect_activate(move |entry| {
            if let Some(mut mark) = pending.take() {
                mark.text = entry.text().to_string();
                state.commit(mark);
            }
            if let Some(popover) = popover_weak.upgrade() {
                popover.popdown();
            }
        });
        let state = self.clone();
        popover.connect_closed(move |popover| {
            state.editing_text.set(false);
            popover.unparent();
            if let Some(area) = state.area.upgrade() {
                area.grab_focus();
            }
        });
        popover.popup();
        entry.grab_focus();
    }

    fn toggle_magnifier(&self) {
        let mut editor = self.editor.borrow_mut();
        editor.magnifier = !editor.magnifier;
        drop(editor);
        self.redraw();
    }

    fn export(self: &Rc<Self>, action: Export) {
        if self.drag.get().is_some() || self.editing_text.get() || self.saving.get() {
            return;
        }
        let image = match self.editor.borrow().export() {
            Ok(Some(image)) => image,
            Ok(None) => {
                self.message("Select a capture region first");
                return;
            }
            Err(error) => {
                self.message(&format!("Cannot render screenshot: {error}"));
                return;
            }
        };

        if matches!(action, Export::Automatic) {
            self.complete(CaptureResult {
                image,
                output: Output::Automatic,
            });
            return;
        }
        if matches!(action, Export::Copy) {
            match png(&image).and_then(|bytes| crate::actions::copy(Some(&bytes), None)) {
                Ok(()) => self.complete(CaptureResult {
                    image,
                    output: Output::Copied,
                }),
                Err(error) => self.message(&format!("Cannot copy screenshot: {error}")),
            }
            return;
        }

        let Some(window) = self.window.upgrade() else {
            return;
        };
        let dialog = gtk::FileDialog::builder()
            .title("Save screenshot")
            .initial_name(default_filename())
            .modal(true)
            .build();
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("PNG image"));
        filter.add_pattern("*.png");
        dialog.set_default_filter(Some(&filter));
        if let Some(pictures) = glib::user_special_dir(glib::UserDirectory::Pictures) {
            dialog.set_initial_folder(Some(&gio::File::for_path(pictures)));
        }

        self.saving.set(true);
        window.set_visible(false);
        let state = self.clone();
        dialog.save(
            None::<&gtk::Window>,
            gio::Cancellable::NONE,
            move |result| {
                state.saving.set(false);
                match result {
                    Ok(file) => match write_image(&image, &file) {
                        Ok(()) => {
                            state.complete(CaptureResult {
                                image,
                                output: Output::Saved(file),
                            });
                            return;
                        }
                        Err(error) => state.message(&format!("Cannot save screenshot: {error}")),
                    },
                    Err(error) if !error.matches(gtk::DialogError::Dismissed) => {
                        state.message(&format!("Cannot open save dialog: {error}"));
                    }
                    Err(_) => {}
                }
                if let Some(window) = state.window.upgrade() {
                    window.present();
                }
            },
        );
    }

    fn complete(&self, result: CaptureResult) {
        self.close();
        (self.completed)(result);
    }

    fn close(&self) {
        if let Some(window) = self.window.upgrade() {
            window.close();
        }
    }
}

fn attach_input(window: &gtk::Window, area: &gtk::DrawingArea, state: &Rc<Capture>) {
    let gesture = gtk::GestureDrag::new();
    gesture.set_button(1);
    let weak_area = area.downgrade();
    let capture = state.clone();
    gesture.connect_drag_begin(move |_, x, y| {
        if let Some(area) = weak_area.upgrade() {
            area.grab_focus();
            capture.begin(capture.point(x, y));
        }
    });
    let capture = state.clone();
    gesture.connect_drag_update(move |gesture, dx, dy| {
        if let Some((x, y)) = gesture.start_point() {
            capture.update(capture.point(x + dx, y + dy));
        }
    });
    let capture = state.clone();
    gesture.connect_drag_end(move |gesture, dx, dy| {
        if let Some((x, y)) = gesture.start_point() {
            let keep_open = gesture
                .current_event_state()
                .contains(ModifierType::SHIFT_MASK);
            capture.finish(capture.point(x + dx, y + dy), keep_open);
        }
    });
    let capture = state.clone();
    gesture.connect_cancel(move |_, _| {
        capture.cancel_drag();
    });
    area.add_controller(gesture);

    let motion = gtk::EventControllerMotion::new();
    let capture = state.clone();
    motion.connect_motion(move |_, x, y| {
        if capture.drag.get().is_none() {
            capture.update(capture.point(x, y));
        }
    });
    let capture = state.clone();
    motion.connect_leave(move |_| {
        let mut editor = capture.editor.borrow_mut();
        editor.hover = None;
        editor.pointer = None;
        drop(editor);
        capture.redraw();
    });
    area.add_controller(motion);

    let click = gtk::GestureClick::new();
    click.set_button(3);
    let capture = state.clone();
    click.connect_released(move |_, _, _, _| {
        if !capture.cancel_drag() {
            capture.close();
        }
    });
    area.add_controller(click);

    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let capture = state.clone();
    keys.connect_key_pressed(move |_, key, _, modifiers| {
        if capture.editing_text.get() || capture.saving.get() {
            return glib::Propagation::Proceed;
        }
        let ctrl = modifiers.contains(ModifierType::CONTROL_MASK);
        let shift = modifiers.contains(ModifierType::SHIFT_MASK);
        let canvas_focused = capture.area.upgrade().is_some_and(|area| area.has_focus());
        match (ctrl, key.to_lower()) {
            (_, Key::Escape) => {
                if !capture.cancel_drag() {
                    capture.close();
                }
            }
            (_, Key::Return | Key::KP_Enter) if canvas_focused => capture.export(Export::Automatic),
            (true, Key::c) => capture.export(Export::Copy),
            (true, Key::s) => capture.export(Export::SaveAs),
            (true, Key::z) if !shift => capture.undo(false),
            (true, Key::z | Key::y) => capture.undo(true),
            (true, Key::a) => {
                let mut editor = capture.editor.borrow_mut();
                editor.selection = Some(editor.bounds());
                editor.selection_mask = SelectionMask::Rectangle;
                drop(editor);
                capture.redraw();
            }
            (false, Key::Delete) if capture.drag.get().is_none() => {
                let result = capture.editor.borrow_mut().delete_selected();
                if let Err(error) = result {
                    capture.message(&format!("Cannot delete annotation: {error}"));
                }
                capture.redraw();
            }
            (false, Key::m) => capture.toggle_magnifier(),
            (false, Key::Tab) if !shift && canvas_focused => capture.select_tool(Tool::Region),
            (false, Key::KP_0) => capture.select_tool(Tool::Region),
            (false, Key::Tab | Key::ISO_Left_Tab) => return glib::Propagation::Proceed,
            (false, key) => {
                let tool = match key {
                    Key::KP_1 => Some(Tool::Rectangle),
                    Key::KP_2 => Some(Tool::Ellipse),
                    Key::KP_3 => Some(Tool::Pen),
                    Key::KP_4 => Some(Tool::Line),
                    Key::KP_5 => Some(Tool::Arrow),
                    Key::KP_6 => Some(Tool::Text),
                    Key::KP_7 => Some(Tool::Step),
                    Key::KP_8 => Some(Tool::Blur),
                    Key::KP_9 => Some(Tool::Pixelate),
                    _ => key.to_unicode().and_then(|character| {
                        TOOLS
                            .iter()
                            .find(|(_, _, hotkey)| *hotkey == character)
                            .map(|(tool, _, _)| *tool)
                    }),
                };
                if let Some(tool) = tool {
                    capture.select_tool(tool);
                } else {
                    return glib::Propagation::Proceed;
                }
            }
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    });
    window.add_controller(keys);
}

impl Capture {
    fn undo(&self, redo: bool) {
        if self.drag.get().is_some() {
            return;
        }
        let mut editor = self.editor.borrow_mut();
        if redo {
            editor.redo();
        } else {
            editor.undo();
        }
        drop(editor);
        self.redraw();
    }
}

fn icon(source: &'static [u8]) -> gtk::Image {
    let bytes = glib::Bytes::from_static(source);
    let texture = gdk::Texture::from_bytes(&bytes).expect("embedded toolbar PNG");
    let image = gtk::Image::from_paintable(Some(&texture));
    image.set_pixel_size(texture.width());
    image
}

macro_rules! classic_icon {
    ($name:literal) => {
        icon(include_bytes!(concat!("../icons/legacy/", $name, ".png")))
    };
}

fn build_toolbar(state: &Rc<Capture>) -> gtk::Box {
    let toolbar = gtk::Box::new(Orientation::Horizontal, 0);
    toolbar.add_css_class("capture-toolbar");

    let tools = [
        (
            Some(Tool::Region),
            "Rectangle region (Tab)",
            classic_icon!("layer-shape-region"),
        ),
        (
            Some(Tool::RegionEllipse),
            "Ellipse region",
            classic_icon!("layer-shape-ellipse-region"),
        ),
        (
            Some(Tool::RegionFreehand),
            "Freehand region",
            classic_icon!("layer-shape-polygon"),
        ),
        (
            Some(Tool::Select),
            "Select and move (V)",
            classic_icon!("cursor"),
        ),
        (
            Some(Tool::Rectangle),
            "Rectangle (R)",
            classic_icon!("layer-shape"),
        ),
        (
            Some(Tool::Ellipse),
            "Ellipse (E)",
            classic_icon!("layer-shape-ellipse"),
        ),
        (Some(Tool::Pen), "Freehand (F)", classic_icon!("pencil")),
        (
            Some(Tool::PenArrow),
            "Freehand arrow",
            classic_icon!("pencil--arrow"),
        ),
        (
            Some(Tool::Line),
            "Line (L)",
            classic_icon!("layer-shape-line-white"),
        ),
        (
            Some(Tool::Arrow),
            "Arrow (A)",
            classic_icon!("layer-shape-arrow-white"),
        ),
        (
            Some(Tool::Text),
            "Text (T)",
            classic_icon!("edit-outline-white"),
        ),
        (
            Some(Tool::TextBackground),
            "Text with background",
            classic_icon!("edit-shade-white"),
        ),
        (
            Some(Tool::SpeechBalloon),
            "Speech balloon (O)",
            classic_icon!("balloon-box-left"),
        ),
        (Some(Tool::Step), "Step (N)", classic_icon!("counter-reset")),
        (
            Some(Tool::MagnifyArea),
            "Magnify area (G)",
            classic_icon!("magnifier-zoom"),
        ),
        (
            None,
            "Insert image from file",
            classic_icon!("folder-open-image"),
        ),
        (
            None,
            "Insert image from screen",
            classic_icon!("monitor-image"),
        ),
        (None, "Sticker", classic_icon!("smiley-cool")),
        (None, "Cursor stamp", classic_icon!("stamp-cursor")),
        (None, "Smart eraser", classic_icon!("eraser")),
        (
            Some(Tool::Blur),
            "Blur (B)",
            classic_icon!("layer-shade-white"),
        ),
        (
            Some(Tool::Pixelate),
            "Pixelate (P)",
            classic_icon!("grid-white"),
        ),
        (
            Some(Tool::Highlight),
            "Highlight (H)",
            classic_icon!("highlighter-text"),
        ),
        (
            Some(Tool::Spotlight),
            "Spotlight (S)",
            classic_icon!("flashlight-shine"),
        ),
    ];

    for (tool, label, image) in tools {
        let button = gtk::ToggleButton::builder()
            .child(&image)
            .tooltip_text(label)
            .active(tool == Some(Tool::Region))
            .build();
        button.update_property(&[gtk::accessible::Property::Label(label)]);
        if let Some(tool) = tool {
            let capture = state.clone();
            button.connect_clicked(move |button| {
                capture.select_tool(tool);
                button.set_active(capture.editor.borrow().tool == tool);
            });
            state.tools.borrow_mut().push((tool, button.downgrade()));
        } else {
            button.set_sensitive(false);
        }
        toolbar.append(&button);
    }

    toolbar.append(&gtk::Separator::new(Orientation::Vertical));
    let (tools, palette) = toolbar_menu("Tool options", &classic_icon!("layer--pencil"));
    palette.append(&palette_options(state));
    toolbar.append(&tools);

    let (edit, edit_options) = toolbar_menu("Edit", &classic_icon!("wrench-screwdriver"));
    let capture = state.clone();
    edit_options.append(&menu_action(
        "Undo (Ctrl+Z)",
        &classic_icon!("arrow-circle-225-left"),
        move || {
            capture.undo(false);
        },
    ));
    let capture = state.clone();
    edit_options.append(&menu_action(
        "Redo (Ctrl+Y)",
        &classic_icon!("arrow-circle-315"),
        move || {
            capture.undo(true);
        },
    ));
    toolbar.append(&edit);

    let (camera, capture_options) = toolbar_menu("Capture", &classic_icon!("camera"));
    let capture = state.clone();
    capture_options.append(&menu_action(
        "Copy region (Ctrl+C)",
        &classic_icon!("clipboard"),
        move || {
            capture.export(Export::Copy);
        },
    ));
    let capture = state.clone();
    capture_options.append(&menu_action(
        "Save PNG (Ctrl+S)",
        &classic_icon!("disk-black"),
        move || {
            capture.export(Export::SaveAs);
        },
    ));
    let capture = state.clone();
    capture_options.append(&menu_action(
        "Capture fullscreen",
        &classic_icon!("layer_fullscreen"),
        move || {
            let mut editor = capture.editor.borrow_mut();
            editor.selection = Some(editor.bounds());
            editor.selection_mask = SelectionMask::Rectangle;
            drop(editor);
            capture.export(Export::Automatic);
        },
    ));
    let capture = state.clone();
    capture_options.append(&menu_action(
        "Cancel (Esc)",
        &classic_icon!("cross"),
        move || capture.close(),
    ));
    toolbar.append(&camera);

    let (settings, options) = toolbar_menu("Capture options", &classic_icon!("gear"));
    let quick_crop = gtk::CheckButton::with_label("Run actions on mouse release");
    quick_crop.set_active(true);
    let capture = state.clone();
    quick_crop.connect_toggled(move |button| capture.quick_capture.set(button.is_active()));
    options.append(&quick_crop);
    let magnifier = gtk::CheckButton::with_label("Show cursor magnifier");
    let capture = state.clone();
    magnifier.connect_toggled(move |button| {
        capture.editor.borrow_mut().magnifier = button.is_active();
        capture.redraw();
    });
    options.append(&magnifier);
    toolbar.append(&settings);
    toolbar
}

fn toolbar_menu(label: &str, icon: &gtk::Image) -> (gtk::MenuButton, gtk::Box) {
    let menu = gtk::MenuButton::builder()
        .child(icon)
        .always_show_arrow(true)
        .has_frame(false)
        .tooltip_text(label)
        .build();
    menu.update_property(&[gtk::accessible::Property::Label(label)]);
    let popover = gtk::Popover::new();
    let options = gtk::Box::new(Orientation::Vertical, 4);
    options.set_margin_top(5);
    options.set_margin_bottom(5);
    options.set_margin_start(5);
    options.set_margin_end(5);
    popover.set_child(Some(&options));
    menu.set_popover(Some(&popover));
    (menu, options)
}

fn menu_action(label: &str, icon: &gtk::Image, callback: impl Fn() + 'static) -> gtk::Button {
    let button = dashboard_button(label, icon);
    button.connect_clicked(move |button| {
        if let Some(popover) = button
            .ancestor(gtk::Popover::static_type())
            .and_downcast::<gtk::Popover>()
        {
            popover.popdown();
        }
        callback();
    });
    button
}

fn palette_options(state: &Rc<Capture>) -> gtk::Box {
    let options = gtk::Box::new(Orientation::Vertical, 6);
    let colors = gtk::Box::new(Orientation::Horizontal, 4);
    for (color, label) in [
        ("#f72933", "Red"),
        ("#3497ff", "Blue"),
        ("#31da8e", "Green"),
        ("#ffd42a", "Yellow"),
        ("#ffffff", "White"),
        ("#171a20", "Black"),
    ] {
        let rgba = gdk::RGBA::parse(color).expect("fixed color");
        let preview = gtk::DrawingArea::builder()
            .content_width(18)
            .content_height(18)
            .build();
        preview.set_draw_func(move |_, cr, width, height| {
            cr.set_source_rgb(rgba.red().into(), rgba.green().into(), rgba.blue().into());
            cr.arc(
                f64::from(width) / 2.0,
                f64::from(height) / 2.0,
                7.0,
                0.0,
                std::f64::consts::TAU,
            );
            let _ = cr.fill();
        });
        let button = gtk::Button::builder()
            .child(&preview)
            .tooltip_text(label)
            .build();
        button.update_property(&[gtk::accessible::Property::Label(label)]);
        let capture = state.clone();
        button.connect_clicked(move |_| capture.editor.borrow_mut().color = rgba);
        colors.append(&button);
    }
    options.append(&colors);
    let thickness = gtk::Box::new(Orientation::Horizontal, 6);
    let width = gtk::SpinButton::with_range(1.0, 24.0, 1.0);
    width.set_value(3.0);
    let capture = state.clone();
    width.connect_value_changed(move |width| capture.editor.borrow_mut().width = width.value());
    let label = gtk::Label::new(Some("Stroke width"));
    label.set_mnemonic_widget(Some(&width));
    thickness.append(&label);
    thickness.append(&width);
    options.append(&thickness);
    options
}

pub fn png(image: &Pixbuf) -> Result<Vec<u8>> {
    Ok(image.save_to_bufferv("png", &[])?)
}

fn write_image(image: &Pixbuf, destination: &gio::File) -> Result<()> {
    destination.replace_contents(
        &png(image)?,
        None,
        false,
        gio::FileCreateFlags::REPLACE_DESTINATION,
        gio::Cancellable::NONE,
    )?;
    Ok(())
}

fn default_filename() -> String {
    let stamp = glib::DateTime::now_local()
        .and_then(|time| time.format("%Y-%m-%d_%H-%M-%S"))
        .unwrap_or_else(|_| "capture".into());
    format!("Screenshot_{stamp}.png")
}

fn dashboard_button(label: &str, image: &gtk::Image) -> gtk::Button {
    let row = gtk::Box::new(Orientation::Horizontal, 10);
    row.append(image);
    row.append(&gtk::Label::new(Some(label)));
    gtk::Button::builder().child(&row).build()
}
