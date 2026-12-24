use gtk::cairo::{self, Context, Filter, Format, ImageSurface};
use gtk::gdk::RGBA;

pub type Point = (f64, f64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Region {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(self) -> i32 {
        self.y + self.height
    }

    pub fn between(a: Point, b: Point) -> Self {
        let (left, top) = (a.0.min(b.0).round() as i32, a.1.min(b.1).round() as i32);
        let (right, bottom) = (a.0.max(b.0).round() as i32, a.1.max(b.1).round() as i32);
        Self::new(left, top, right - left, bottom - top)
    }

    pub fn contains(self, point: Point) -> bool {
        point.0 >= f64::from(self.x)
            && point.0 < f64::from(self.right())
            && point.1 >= f64::from(self.y)
            && point.1 < f64::from(self.bottom())
    }

    pub fn intersection(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let width = self.right().min(other.right()) - x;
        let height = self.bottom().min(other.bottom()) - y;
        (width > 0 && height > 0).then(|| Self::new(x, y, width, height))
    }

    pub fn corners(self) -> [Point; 4] {
        let (x, y) = (f64::from(self.x), f64::from(self.y));
        let (right, bottom) = (f64::from(self.right()), f64::from(self.bottom()));
        [(x, y), (right, y), (right, bottom), (x, bottom)]
    }

    fn trace(self, cr: &Context) {
        cr.rectangle(
            f64::from(self.x),
            f64::from(self.y),
            f64::from(self.width),
            f64::from(self.height),
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Region,
    RegionEllipse,
    RegionFreehand,
    Rectangle,
    Ellipse,
    Line,
    Arrow,
    Pen,
    PenArrow,
    Text,
    TextBackground,
    SpeechBalloon,
    Step,
    Highlight,
    Blur,
    Pixelate,
    MagnifyArea,
    Spotlight,
    Select,
}

impl Tool {
    pub fn is_region(self) -> bool {
        matches!(
            self,
            Self::Region | Self::RegionEllipse | Self::RegionFreehand
        )
    }
}

#[derive(Default)]
pub enum SelectionMask {
    #[default]
    Rectangle,
    Ellipse,
    Freehand(Vec<Point>),
}

impl SelectionMask {
    fn trace(&self, cr: &Context, region: Region) -> Result<(), cairo::Error> {
        match self {
            Self::Rectangle => region.trace(cr),
            Self::Ellipse => {
                let (rx, ry) = (
                    f64::from(region.width) / 2.0,
                    f64::from(region.height) / 2.0,
                );
                cr.save()?;
                cr.translate(f64::from(region.x) + rx, f64::from(region.y) + ry);
                cr.scale(rx, ry);
                cr.new_sub_path();
                cr.arc(0.0, 0.0, 1.0, 0.0, std::f64::consts::TAU);
                cr.restore()?;
            }
            Self::Freehand(points) => {
                cr.new_sub_path();
                for &(x, y) in points {
                    cr.line_to(
                        f64::from(region.x) + x * f64::from(region.width),
                        f64::from(region.y) + y * f64::from(region.height),
                    );
                }
                cr.close_path();
            }
        }
        Ok(())
    }
}

pub const TOOLS: [(Tool, &str, char); 15] = [
    (Tool::Region, "Rectangle region", '\t'),
    (Tool::Select, "Select and move", 'v'),
    (Tool::Rectangle, "Rectangle", 'r'),
    (Tool::Ellipse, "Ellipse", 'e'),
    (Tool::Line, "Line", 'l'),
    (Tool::Arrow, "Arrow", 'a'),
    (Tool::Pen, "Freehand", 'f'),
    (Tool::Text, "Text", 't'),
    (Tool::SpeechBalloon, "Speech balloon", 'o'),
    (Tool::Step, "Step", 'n'),
    (Tool::Highlight, "Highlight", 'h'),
    (Tool::Blur, "Blur", 'b'),
    (Tool::Pixelate, "Pixelate", 'p'),
    (Tool::MagnifyArea, "Magnify area", 'g'),
    (Tool::Spotlight, "Spotlight", 's'),
];

/// The part of an annotation being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    Move,
    Start,
    End,
    Tail,
    /// Horizontal and vertical side: -1 is left/top, 0 is neither, 1 is right/bottom.
    Side(i8, i8),
}

const GRIP_RADIUS: f64 = 7.0;

fn shifted(point: Point, (dx, dy): Point) -> Point {
    (point.0 + dx, point.1 + dy)
}

#[derive(Clone)]
pub struct Mark {
    tool: Tool,
    pub start: Point,
    end: Point,
    tail: Point,
    points: Vec<Point>,
    color: RGBA,
    width: f64,
    pub text: String,
    patch: Option<ImageSurface>,
}

impl Mark {
    pub fn update(&mut self, end: Point) {
        self.end = end;
        if matches!(self.tool, Tool::Pen | Tool::PenArrow) {
            self.points.push(end);
        }
    }

    pub fn requires_text(&self) -> bool {
        matches!(
            self.tool,
            Tool::Text | Tool::TextBackground | Tool::SpeechBalloon
        )
    }

    fn has_patch(&self) -> bool {
        matches!(self.tool, Tool::Blur | Tool::Pixelate | Tool::MagnifyArea)
    }

    fn font_size(&self) -> f64 {
        if self.tool == Tool::Step {
            15.0 + self.width
        } else {
            15.0 + self.width * 2.0
        }
    }

    fn text_extents(&self, cr: &Context) -> Result<cairo::TextExtents, cairo::Error> {
        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        cr.set_font_size(self.font_size());
        cr.text_extents(&self.text)
    }

    fn step_radius(&self, extents: &cairo::TextExtents) -> f64 {
        (extents.width() / 2.0 + 7.0).max(self.font_size() * 0.72)
    }

    /// Grows a new balloon to fit its text and points the tail below it, or above
    /// it when there is no room.
    fn fit_balloon(&mut self, cr: &Context, image: Region) -> Result<(), cairo::Error> {
        let region = Region::between(self.start, self.end);
        let width = f64::from(region.width).max(self.text_extents(cr)?.x_advance() + 24.0);
        let height = f64::from(region.height).max(self.font_size() + 16.0);
        self.start = (region.x.into(), region.y.into());
        self.end = shifted(self.start, (width, height));
        self.tail = (self.start.0, self.end.1 + 32.0);
        if self.tail.1 > f64::from(image.height) {
            self.tail.1 = self.start.1 - 32.0;
        }
        Ok(())
    }

    /// Triangle from the balloon's center to the tip of its tail.
    fn trace_tail(&self, cr: &Context) {
        let region = Region::between(self.start, self.end);
        let center = (
            f64::from(region.x) + f64::from(region.width) / 2.0,
            f64::from(region.y) + f64::from(region.height) / 2.0,
        );
        let (dx, dy) = (self.tail.0 - center.0, self.tail.1 - center.1);
        let length = dx.hypot(dy);
        if length == 0.0 {
            return;
        }
        let half = f64::from(region.width.min(region.height)) * 0.3 / length;
        cr.move_to(center.0 - dy * half, center.1 + dx * half);
        cr.line_to(center.0 + dy * half, center.1 - dx * half);
        cr.line_to(self.tail.0, self.tail.1);
        cr.close_path();
    }

    fn trace_stroke(&self, cr: &Context) -> Result<(), cairo::Error> {
        let region = Region::between(self.start, self.end);
        match self.tool {
            Tool::Rectangle => region.trace(cr),
            Tool::Ellipse if region.width > 0 && region.height > 0 => {
                SelectionMask::Ellipse.trace(cr, region)?;
            }
            Tool::Line | Tool::Arrow => {
                cr.move_to(self.start.0, self.start.1);
                cr.line_to(self.end.0, self.end.1);
            }
            Tool::Pen | Tool::PenArrow => {
                cr.move_to(self.start.0, self.start.1);
                for &(x, y) in &self.points {
                    cr.line_to(x, y);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn bounds(&self, cr: &Context) -> Result<Region, cairo::Error> {
        let (x, y) = self.start;
        Ok(match self.tool {
            Tool::Step => {
                let radius = self.step_radius(&self.text_extents(cr)?);
                Region::between((x - radius, y - radius), (x + radius, y + radius))
            }
            Tool::Text | Tool::TextBackground => {
                let padding = if self.tool == Tool::Text { 0.0 } else { 16.0 };
                let width = self.text_extents(cr)?.x_advance() + padding;
                Region::between(self.start, (x + width, y + self.font_size() + 12.0))
            }
            Tool::Pen | Tool::PenArrow => {
                let (min, max) =
                    self.points
                        .iter()
                        .fold((self.start, self.start), |(min, max), &(x, y)| {
                            ((min.0.min(x), min.1.min(y)), (max.0.max(x), max.1.max(y)))
                        });
                Region::between(min, max)
            }
            _ => Region::between(self.start, self.end),
        })
    }

    fn hit(&self, cr: &Context, point: Point) -> Result<bool, cairo::Error> {
        cr.new_path();
        Ok(match self.tool {
            Tool::Rectangle
            | Tool::Ellipse
            | Tool::Line
            | Tool::Arrow
            | Tool::Pen
            | Tool::PenArrow => {
                self.trace_stroke(cr)?;
                cr.set_line_width(self.width.max(12.0));
                cr.in_stroke(point.0, point.1)?
            }
            Tool::SpeechBalloon => {
                self.trace_tail(cr);
                cr.in_fill(point.0, point.1)? || self.bounds(cr)?.contains(point)
            }
            _ => self.bounds(cr)?.contains(point),
        })
    }

    fn grips(&self) -> Vec<(Grip, Point)> {
        match self.tool {
            Tool::Line | Tool::Arrow => vec![(Grip::Start, self.start), (Grip::End, self.end)],
            Tool::Rectangle
            | Tool::Ellipse
            | Tool::SpeechBalloon
            | Tool::Highlight
            | Tool::Blur
            | Tool::Pixelate
            | Tool::MagnifyArea
            | Tool::Spotlight => {
                let region = Region::between(self.start, self.end);
                let mut grips = Vec::with_capacity(9);
                if self.tool == Tool::SpeechBalloon {
                    grips.push((Grip::Tail, self.tail));
                }
                for (h, v) in [
                    (-1, -1),
                    (1, -1),
                    (1, 1),
                    (-1, 1),
                    (0, -1),
                    (1, 0),
                    (0, 1),
                    (-1, 0),
                ] {
                    let x = f64::from(region.x) + f64::from(region.width) * f64::from(h + 1) / 2.0;
                    let y = f64::from(region.y) + f64::from(region.height) * f64::from(v + 1) / 2.0;
                    grips.push((Grip::Side(h, v), (x, y)));
                }
                grips
            }
            _ => Vec::new(),
        }
    }

    fn adjusted(&self, grip: Grip, delta: Point) -> Self {
        let mut mark = self.clone();
        match grip {
            Grip::Move => {
                mark.start = shifted(self.start, delta);
                mark.end = shifted(self.end, delta);
                mark.tail = shifted(self.tail, delta);
                for point in &mut mark.points {
                    *point = shifted(*point, delta);
                }
            }
            Grip::Start => mark.start = shifted(self.start, delta),
            Grip::End => mark.end = shifted(self.end, delta),
            Grip::Tail => mark.tail = shifted(self.tail, delta),
            Grip::Side(h, v) => {
                let region = Region::between(self.start, self.end);
                mark.start = (region.x.into(), region.y.into());
                mark.end = (region.right().into(), region.bottom().into());
                match h {
                    -1 => mark.start.0 += delta.0,
                    1 => mark.end.0 += delta.0,
                    _ => {}
                }
                match v {
                    -1 => mark.start.1 += delta.1,
                    1 => mark.end.1 += delta.1,
                    _ => {}
                }
            }
        }
        mark
    }

    fn draw_arrow(&self, cr: &Context, start: Point) -> Result<(), cairo::Error> {
        let (x, y) = self.end;
        if start == self.end {
            return Ok(());
        }
        let heading = (y - start.1).atan2(x - start.0);
        let size = 8.0 + self.width * 3.0;
        cr.move_to(x, y);
        for angle in [heading + 0.42, heading - 0.42] {
            cr.line_to(x - size * angle.cos(), y - size * angle.sin());
        }
        cr.close_path();
        cr.fill()
    }

    fn draw(&self, cr: &Context) -> Result<(), cairo::Error> {
        let (x, y) = self.start;
        let (end_x, end_y) = self.end;
        let region = Region::between(self.start, self.end);
        let (r, g, b) = (self.color.red(), self.color.green(), self.color.blue());
        cr.set_source_rgba(r.into(), g.into(), b.into(), self.color.alpha().into());
        cr.set_line_width(self.width);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_join(cairo::LineJoin::Round);

        match self.tool {
            Tool::Rectangle | Tool::Ellipse | Tool::Line | Tool::Arrow => {
                self.trace_stroke(cr)?;
                cr.stroke()?;
                if self.tool == Tool::Arrow {
                    self.draw_arrow(cr, self.start)?;
                }
            }
            Tool::Pen | Tool::PenArrow => {
                self.trace_stroke(cr)?;
                cr.stroke()?;
                if self.tool == Tool::PenArrow
                    && let Some(&start) = self
                        .points
                        .iter()
                        .rev()
                        .find(|&&(px, py)| (px - end_x).hypot(py - end_y) >= self.width)
                {
                    self.draw_arrow(cr, start)?;
                }
            }
            Tool::SpeechBalloon => {
                region.trace(cr);
                cr.fill()?;
                self.trace_tail(cr);
                cr.fill()?;
                let extents = self.text_extents(cr)?;
                let font = cr.font_extents()?;
                cr.set_source_rgb(1.0, 1.0, 1.0);
                cr.move_to(
                    f64::from(region.x) + (f64::from(region.width) - extents.x_advance()) / 2.0,
                    f64::from(region.y)
                        + (f64::from(region.height) + font.ascent() - font.descent()) / 2.0,
                );
                cr.show_text(&self.text)?;
            }
            Tool::Text | Tool::TextBackground | Tool::Step => {
                let size = self.font_size();
                let extents = self.text_extents(cr)?;
                if self.tool == Tool::Step {
                    cr.arc(x, y, self.step_radius(&extents), 0.0, std::f64::consts::TAU);
                    cr.fill()?;
                    cr.set_source_rgb(1.0, 1.0, 1.0);
                    cr.move_to(
                        x - extents.width() / 2.0 - extents.x_bearing(),
                        y - extents.height() / 2.0 - extents.y_bearing(),
                    );
                } else if self.tool == Tool::TextBackground {
                    cr.rectangle(x, y, extents.x_advance() + 16.0, size + 12.0);
                    cr.fill()?;
                    cr.set_source_rgb(1.0, 1.0, 1.0);
                    cr.move_to(x + 8.0, y + size + 4.0);
                } else {
                    cr.move_to(x, y + size);
                }
                cr.show_text(&self.text)?;
            }
            Tool::Highlight => {
                cr.set_source_rgba(1.0, 0.88, 0.10, 0.36);
                region.trace(cr);
                cr.fill()?;
            }
            Tool::Spotlight => {
                cr.save()?;
                let (x, y, right, bottom) = cr.clip_extents()?;
                cr.rectangle(x, y, right - x, bottom - y);
                region.trace(cr);
                cr.set_fill_rule(cairo::FillRule::EvenOdd);
                cr.set_source_rgba(0.0, 0.0, 0.0, 0.58);
                cr.fill()?;
                cr.restore()?;
            }
            Tool::Blur | Tool::Pixelate | Tool::MagnifyArea => {
                cr.save()?;
                region.trace(cr);
                cr.clip();
                if let Some(patch) = &self.patch {
                    cr.set_source_surface(patch, f64::from(region.x), f64::from(region.y))?;
                    cr.paint()?;
                } else {
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.35);
                    region.trace(cr);
                    cr.stroke()?;
                }
                cr.restore()?;
            }
            Tool::Region | Tool::RegionEllipse | Tool::RegionFreehand | Tool::Select => {}
        }
        Ok(())
    }
}

pub struct Editor {
    pub image: ImageSurface,
    pub selection: Option<Region>,
    pub selection_mask: SelectionMask,
    pub draft_mask: Option<SelectionMask>,
    pub freehand: Vec<Point>,
    pub hover: Option<Region>,
    pub pointer: Option<Point>,
    pub magnifier: bool,
    pub tool: Tool,
    pub color: RGBA,
    pub width: f64,
    pub pending: Option<Mark>,
    marks: Vec<Mark>,
    selected: Option<usize>,
    before_edit: Vec<Mark>,
    undo: Vec<Vec<Mark>>,
    redo: Vec<Vec<Mark>>,
}

impl Editor {
    pub fn new(image: ImageSurface, fullscreen: bool) -> Self {
        let selection = fullscreen.then(|| Region::new(0, 0, image.width(), image.height()));
        Self {
            image,
            selection,
            selection_mask: SelectionMask::Rectangle,
            draft_mask: None,
            freehand: Vec::new(),
            hover: None,
            pointer: None,
            magnifier: false,
            tool: Tool::Region,
            color: RGBA::new(0.97, 0.16, 0.20, 1.0),
            width: 3.0,
            pending: None,
            marks: Vec::new(),
            selected: None,
            before_edit: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub fn bounds(&self) -> Region {
        Region::new(0, 0, self.image.width(), self.image.height())
    }

    pub fn begin_mark(&mut self, point: Point) {
        let text = if self.tool == Tool::Step {
            (self
                .marks
                .iter()
                .filter(|mark| mark.tool == Tool::Step)
                .filter_map(|mark| mark.text.parse::<usize>().ok())
                .max()
                .unwrap_or(0)
                + 1)
            .to_string()
        } else {
            String::new()
        };
        self.selected = None;
        self.pending = Some(Mark {
            tool: self.tool,
            start: point,
            end: point,
            tail: point,
            points: vec![point],
            color: self.color,
            width: self.width,
            text,
            patch: None,
        });
    }

    pub fn finish_mark(&mut self, mut mark: Mark) -> crate::screen::Result<()> {
        if mark.requires_text() && mark.text.trim().is_empty() {
            return Ok(());
        }
        if mark.has_patch() {
            let region = Region::between(mark.start, mark.end);
            if region.width == 0 || region.height == 0 {
                return Ok(());
            }
        }
        if mark.tool == Tool::SpeechBalloon {
            mark.fit_balloon(&Context::new(&self.image)?, self.bounds())?;
        }
        let select = !matches!(mark.tool, Tool::Pen | Tool::PenArrow);
        self.checkpoint(self.marks.clone());
        self.marks.push(mark);
        let index = self.marks.len() - 1;
        self.selected = select.then_some(index);
        self.refresh_patches(index)
    }

    /// Blur, pixelate and magnify show what lies beneath them, so every one at or
    /// above a changed annotation has to be rendered again.
    fn refresh_patches(&mut self, from: usize) -> crate::screen::Result<()> {
        for index in from..self.marks.len() {
            let mark = &self.marks[index];
            if !mark.has_patch() {
                continue;
            }
            let region = Region::between(mark.start, mark.end);
            let patch = if region.width == 0 || region.height == 0 {
                None
            } else {
                let source = self.render(region, &self.marks[..index])?;
                Some(filtered_patch(&source, mark.tool)?)
            };
            self.marks[index].patch = patch;
        }
        Ok(())
    }

    fn checkpoint(&mut self, marks: Vec<Mark>) {
        self.undo.push(marks);
        self.redo.clear();
    }

    pub fn undo(&mut self) {
        if let Some(marks) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.marks, marks));
            self.selected = None;
        }
    }

    pub fn redo(&mut self) {
        if let Some(marks) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.marks, marks));
            self.selected = None;
        }
    }

    pub fn deselect(&mut self) {
        self.selected = None;
    }

    pub fn delete_selected(&mut self) -> crate::screen::Result<()> {
        let Some(index) = self.selected.take() else {
            return Ok(());
        };
        self.checkpoint(self.marks.clone());
        self.marks.remove(index);
        self.refresh_patches(index)
    }

    /// Finds the annotation and grip under the pointer. Drawing tools only reach the
    /// annotation they just created, so new shapes can still start on top of others.
    pub fn grip_at(&self, point: Point) -> Result<Option<(usize, Grip)>, cairo::Error> {
        if self.tool.is_region() {
            return Ok(None);
        }
        let cr = Context::new(&self.image)?;
        if let Some(index) = self.selected {
            let mark = &self.marks[index];
            if let Some((grip, _)) = mark
                .grips()
                .into_iter()
                .find(|(_, (x, y))| (point.0 - x).hypot(point.1 - y) <= GRIP_RADIUS + 2.0)
            {
                return Ok(Some((index, grip)));
            }
            if mark.hit(&cr, point)? {
                return Ok(Some((index, Grip::Move)));
            }
        }
        if self.tool != Tool::Select {
            return Ok(None);
        }
        for (index, mark) in self.marks.iter().enumerate().rev() {
            if mark.hit(&cr, point)? {
                return Ok(Some((index, Grip::Move)));
            }
        }
        // Outlines win over interiors, so shapes inside a frame stay reachable.
        Ok(self
            .marks
            .iter()
            .rposition(|mark| {
                matches!(mark.tool, Tool::Rectangle | Tool::Ellipse)
                    && Region::between(mark.start, mark.end).contains(point)
            })
            .map(|index| (index, Grip::Move)))
    }

    pub fn begin_edit(&mut self, index: usize) {
        self.selected = Some(index);
        self.before_edit = self.marks.clone();
    }

    pub fn edit(&mut self, grip: Grip, delta: Point) -> crate::screen::Result<()> {
        let Some(index) = self.selected else {
            return Ok(());
        };
        self.marks[index] = self.before_edit[index].adjusted(grip, delta);
        self.refresh_patches(index)
    }

    pub fn finish_edit(&mut self, changed: bool) {
        let before = std::mem::take(&mut self.before_edit);
        if changed {
            self.checkpoint(before);
        }
    }

    pub fn cancel_edit(&mut self) {
        self.marks = std::mem::take(&mut self.before_edit);
    }

    fn draw_image(&self, cr: &Context, marks: &[Mark]) -> Result<(), cairo::Error> {
        cr.set_source_surface(&self.image, 0.0, 0.0)?;
        cr.paint()?;
        for mark in marks {
            mark.draw(cr)?;
        }
        Ok(())
    }

    fn render(&self, region: Region, marks: &[Mark]) -> Result<ImageSurface, cairo::Error> {
        let image = ImageSurface::create(Format::Rgb24, region.width, region.height)?;
        let cr = Context::new(&image)?;
        cr.translate(-f64::from(region.x), -f64::from(region.y));
        self.draw_image(&cr, marks)?;
        Ok(image)
    }

    pub fn export(&self) -> crate::screen::Result<Option<gtk::gdk_pixbuf::Pixbuf>> {
        let Some(region) = self.selection else {
            return Ok(None);
        };
        let image = self.render(region, &self.marks)?;
        let stride = image.stride() as usize;
        let mut pixels = Vec::with_capacity(region.width as usize * region.height as usize * 4);
        image.with_data(|bytes| {
            for row in bytes.chunks_exact(stride).take(region.height as usize) {
                for pixel in row.as_chunks::<4>().0.iter().take(region.width as usize) {
                    let rgb = u32::from_ne_bytes(*pixel);
                    pixels.extend_from_slice(&[
                        (rgb >> 16) as u8,
                        (rgb >> 8) as u8,
                        rgb as u8,
                        255,
                    ]);
                }
            }
        })?;
        if !matches!(self.selection_mask, SelectionMask::Rectangle) {
            let mask = ImageSurface::create(Format::A8, region.width, region.height)?;
            let cr = Context::new(&mask)?;
            cr.translate(-f64::from(region.x), -f64::from(region.y));
            self.selection_mask.trace(&cr, region)?;
            cr.fill()?;
            drop(cr);
            let mask_stride = mask.stride() as usize;
            mask.with_data(|bytes| {
                let alpha = bytes
                    .chunks_exact(mask_stride)
                    .flat_map(|row| row[..region.width as usize].iter().copied());
                for (pixel, alpha) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(alpha) {
                    if alpha == 0 {
                        *pixel = [0; 4];
                    } else {
                        pixel[3] = alpha;
                    }
                }
            })?;
        }
        let bytes = gtk::glib::Bytes::from_owned(pixels);
        Ok(Some(gtk::gdk_pixbuf::Pixbuf::from_bytes(
            &bytes,
            gtk::gdk_pixbuf::Colorspace::Rgb,
            true,
            8,
            region.width,
            region.height,
            region.width * 4,
        )))
    }

    pub fn draw_overlay(&self, cr: &Context) -> Result<(), cairo::Error> {
        self.draw_image(cr, &self.marks)?;
        if let Some(mark) = &self.pending {
            mark.draw(cr)?;
        }

        let region = self.selection.or(self.hover);
        let mask = if self.selection.is_some() {
            self.draft_mask.as_ref().unwrap_or(&self.selection_mask)
        } else {
            &SelectionMask::Rectangle
        };
        self.bounds().trace(cr);
        if let Some(region) = region {
            mask.trace(cr, region)?;
        }
        cr.set_fill_rule(cairo::FillRule::EvenOdd);
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.42);
        cr.fill()?;

        if let Some(region) = region {
            cr.set_line_width(1.0);
            cr.set_source_rgb(0.12, 0.58, 1.0);
            mask.trace(cr, region)?;
            cr.stroke()?;
            if self.selection.is_some() {
                cr.set_source_rgb(0.96, 0.98, 1.0);
                cr.set_dash(&[4.0, 4.0], 0.0);
                mask.trace(cr, region)?;
                cr.stroke()?;
                cr.set_dash(&[], 0.0);
                if self.tool.is_region() {
                    for (x, y) in region.corners() {
                        cr.rectangle(x - 3.0, y - 3.0, 6.0, 6.0);
                    }
                    cr.fill()?;
                }
                self.draw_label(
                    cr,
                    &format!("{} × {}", region.width, region.height),
                    f64::from(region.x + 4),
                    f64::from(region.bottom() + 18).min(f64::from(self.image.height() - 6)),
                )?;
            }
        }
        if let Some(index) = self.selected {
            self.draw_grips(cr, &self.marks[index])?;
        }
        if self.magnifier
            && let Some(point) = self.pointer
        {
            self.draw_magnifier(cr, point)?;
        }
        Ok(())
    }

    fn draw_grips(&self, cr: &Context, mark: &Mark) -> Result<(), cairo::Error> {
        let grips = mark.grips();
        cr.set_line_width(1.0);
        if grips.is_empty() {
            mark.bounds(cr)?.trace(cr);
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.set_dash(&[4.0, 4.0], 0.0);
            cr.stroke()?;
            cr.set_dash(&[], 0.0);
        }
        for (_, (x, y)) in grips {
            cr.new_sub_path();
            cr.arc(x, y, GRIP_RADIUS, 0.0, std::f64::consts::TAU);
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.fill_preserve()?;
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.5);
            cr.stroke()?;
        }
        Ok(())
    }

    fn draw_label(&self, cr: &Context, text: &str, x: f64, y: f64) -> Result<(), cairo::Error> {
        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(13.0);
        let width = cr.text_extents(text)?.x_advance();
        cr.set_source_rgba(0.05, 0.07, 0.10, 0.94);
        cr.rectangle(x - 4.0, y - 15.0, width + 8.0, 20.0);
        cr.fill()?;
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.move_to(x, y);
        cr.show_text(text)
    }

    fn draw_magnifier(&self, cr: &Context, (x, y): Point) -> Result<(), cairo::Error> {
        let size = 96.0;
        let left = if x + size + 22.0 < f64::from(self.image.width()) {
            x + 20.0
        } else {
            x - size - 20.0
        };
        let top = if y + size + 42.0 < f64::from(self.image.height()) {
            y + 20.0
        } else {
            y - size - 40.0
        };
        cr.save()?;
        cr.rectangle(left, top, size, size);
        cr.clip();
        cr.set_source_rgb(0.05, 0.07, 0.10);
        cr.paint()?;
        cr.translate(left + size / 2.0, top + size / 2.0);
        cr.scale(6.0, 6.0);
        cr.set_source_surface(&self.image, -x.floor() - 0.5, -y.floor() - 0.5)?;
        cr.source().set_filter(Filter::Nearest);
        cr.paint()?;
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.set_line_width(0.16);
        cr.rectangle(-0.5, -0.5, 1.0, 1.0);
        cr.stroke()?;
        cr.restore()?;
        self.draw_label(
            cr,
            &format!("{}, {}", x as i32, y as i32),
            left + 4.0,
            top + size + 16.0,
        )
    }
}

fn filtered_patch(source: &ImageSurface, tool: Tool) -> crate::screen::Result<ImageSurface> {
    let (width, height) = (source.width(), source.height());
    let patch = ImageSurface::create(Format::Rgb24, width, height)?;
    if tool == Tool::MagnifyArea {
        let cr = Context::new(&patch)?;
        cr.translate(-f64::from(width) / 2.0, -f64::from(height) / 2.0);
        cr.scale(2.0, 2.0);
        cr.set_source_surface(source, 0.0, 0.0)?;
        cr.source().set_filter(Filter::Nearest);
        cr.paint()?;
    } else if tool == Tool::Pixelate {
        let (columns, rows) = ((width - 1) / 12 + 1, (height - 1) / 12 + 1);
        let sample = ImageSurface::create(Format::Rgb24, columns, rows)?;
        let cr = Context::new(&sample)?;
        cr.scale(
            f64::from(columns) / f64::from(width),
            f64::from(rows) / f64::from(height),
        );
        cr.set_source_surface(source, 0.0, 0.0)?;
        cr.source().set_filter(Filter::Best);
        cr.paint()?;

        let cr = Context::new(&patch)?;
        cr.scale(
            f64::from(width) / f64::from(columns),
            f64::from(height) / f64::from(rows),
        );
        cr.set_source_surface(&sample, 0.0, 0.0)?;
        cr.source().set_filter(Filter::Nearest);
        cr.paint()?;
    } else {
        let mut patch = patch;
        let stride = source.stride() as usize;
        let width = width as usize;
        let height = height as usize;
        let mut horizontal = vec![0; stride * height];
        source.with_data(|input| {
            for y in 0..height {
                blur_line(input, &mut horizontal, y * stride, 4, width);
            }
        })?;
        {
            let mut output = patch.data()?;
            for x in 0..width {
                blur_line(&horizontal, &mut output, x * 4, stride, height);
            }
        }
        return Ok(patch);
    }
    Ok(patch)
}

fn blur_line(input: &[u8], output: &mut [u8], start: usize, step: usize, length: usize) {
    const RADIUS: usize = 8;
    let last = length - 1;
    for channel in 0..4 {
        let get = |position: usize| u32::from(input[start + position * step + channel]);
        let mut sum = get(0) * RADIUS as u32;
        sum += (0..=RADIUS)
            .map(|position| get(position.min(last)))
            .sum::<u32>();
        for position in 0..length {
            output[start + position * step + channel] = (sum / (2 * RADIUS + 1) as u32) as u8;
            sum -= get(position.saturating_sub(RADIUS));
            sum += get((position + RADIUS + 1).min(last));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> Editor {
        let image = ImageSurface::create(Format::Rgb24, 400, 300).unwrap();
        let cr = Context::new(&image).unwrap();
        for x in 0..40 {
            cr.set_source_rgb(f64::from(x) / 40.0, 0.4, 0.2);
            cr.rectangle(f64::from(x) * 10.0, 0.0, 10.0, 300.0);
            cr.fill().unwrap();
        }
        drop(cr);
        Editor::new(image, true)
    }

    fn add(editor: &mut Editor, tool: Tool, start: Point, end: Point, text: &str) {
        editor.tool = tool;
        editor.begin_mark(start);
        let mut mark = editor.pending.take().unwrap();
        mark.update(end);
        if mark.requires_text() {
            mark.text = text.into();
        }
        editor.finish_mark(mark).unwrap();
    }

    fn drag(editor: &mut Editor, from: Point, to: Point) -> Option<Grip> {
        let (index, grip) = editor.grip_at(from).unwrap()?;
        editor.begin_edit(index);
        editor.edit(grip, (to.0 - from.0, to.1 - from.1)).unwrap();
        editor.finish_edit(from != to);
        Some(grip)
    }

    fn pixels(editor: &Editor) -> Vec<u8> {
        editor
            .export()
            .unwrap()
            .unwrap()
            .read_pixel_bytes()
            .to_vec()
    }

    #[test]
    fn balloon_tail_box_and_position_are_editable() {
        let mut editor = editor();
        add(
            &mut editor,
            Tool::SpeechBalloon,
            (100.0, 100.0),
            (220.0, 150.0),
            "TEST",
        );
        let original = pixels(&editor);
        let tail = editor.marks[0].tail;
        assert_eq!(drag(&mut editor, tail, (350.0, 40.0)), Some(Grip::Tail));
        assert_eq!(editor.marks[0].tail, (350.0, 40.0));
        assert_eq!(editor.marks[0].start, (100.0, 100.0));

        editor.tool = Tool::Select;
        assert_eq!(
            drag(&mut editor, (130.0, 125.0), (140.0, 145.0)),
            Some(Grip::Move)
        );
        assert_eq!(editor.marks[0].start, (110.0, 120.0));
        assert_eq!(editor.marks[0].tail, (360.0, 60.0));
        assert_eq!(
            drag(&mut editor, (230.0, 170.0), (250.0, 200.0)),
            Some(Grip::Side(1, 1))
        );
        assert_eq!(editor.marks[0].end, (250.0, 200.0));

        for _ in 0..3 {
            editor.undo();
        }
        assert_eq!(pixels(&editor), original);
        editor.redo();
        assert_eq!(editor.marks[0].tail, (350.0, 40.0));
    }

    #[test]
    fn moved_effects_follow_the_pixels_beneath_them() {
        for tool in [Tool::MagnifyArea, Tool::Blur, Tool::Pixelate] {
            let mut moved = editor();
            add(&mut moved, tool, (20.0, 20.0), (100.0, 80.0), "");
            moved.tool = Tool::Select;
            assert_eq!(
                drag(&mut moved, (50.0, 60.0), (150.0, 160.0)),
                Some(Grip::Move)
            );
            let mut direct = editor();
            add(&mut direct, tool, (120.0, 120.0), (200.0, 180.0), "");
            assert_eq!(pixels(&moved), pixels(&direct));
        }
    }

    #[test]
    fn moving_a_mark_updates_effects_above_it_and_cancel_restores() {
        let mut editor = editor();
        add(&mut editor, Tool::Step, (60.0, 60.0), (60.0, 60.0), "");
        add(&mut editor, Tool::Blur, (150.0, 150.0), (250.0, 250.0), "");
        let before = pixels(&editor);
        editor.tool = Tool::Select;
        editor.deselect();
        let (index, grip) = editor.grip_at((60.0, 60.0)).unwrap().unwrap();
        editor.begin_edit(index);
        editor.edit(grip, (140.0, 140.0)).unwrap();
        assert_ne!(pixels(&editor), before);
        editor.cancel_edit();
        assert_eq!(pixels(&editor), before);
        // Resizing an effect through zero size must not fail.
        editor.begin_edit(1);
        editor.edit(Grip::Side(1, 1), (-100.0, -100.0)).unwrap();
        editor.edit(Grip::Side(1, 1), (-120.0, -120.0)).unwrap();
        editor.cancel_edit();
        assert_eq!(pixels(&editor), before);
    }

    #[test]
    fn every_annotation_can_be_grabbed_and_deleted() {
        for (tool, _, _) in TOOLS {
            if tool.is_region() || tool == Tool::Select {
                continue;
            }
            let mut editor = editor();
            add(&mut editor, tool, (50.0, 50.0), (150.0, 120.0), "Text");
            editor.tool = Tool::Select;
            editor.deselect();
            let point = if tool == Tool::Step {
                (50.0, 50.0)
            } else {
                (100.0, 85.0)
            };
            let point = if tool == Tool::Text {
                (60.0, 60.0)
            } else {
                point
            };
            assert_eq!(editor.grip_at((390.0, 290.0)).unwrap(), None, "{tool:?}");
            assert_eq!(
                drag(&mut editor, point, (120.0, 95.0)),
                Some(Grip::Move),
                "{tool:?}"
            );
            editor.delete_selected().unwrap();
            assert!(editor.marks.is_empty());
        }
    }
}
