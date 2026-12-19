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

pub const TOOLS: [(Tool, &str, char); 14] = [
    (Tool::Region, "Rectangle region", '\t'),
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

pub struct Mark {
    tool: Tool,
    pub start: Point,
    end: Point,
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
            Tool::Rectangle => {
                region.trace(cr);
                cr.stroke()?;
            }
            Tool::Ellipse => {
                let (rx, ry) = (
                    f64::from(region.width) / 2.0,
                    f64::from(region.height) / 2.0,
                );
                if rx > 0.0 && ry > 0.0 {
                    cr.save()?;
                    cr.translate(f64::from(region.x) + rx, f64::from(region.y) + ry);
                    cr.scale(rx, ry);
                    cr.arc(0.0, 0.0, 1.0, 0.0, std::f64::consts::TAU);
                    cr.restore()?;
                    cr.stroke()?;
                }
            }
            Tool::Line | Tool::Arrow => {
                cr.move_to(x, y);
                cr.line_to(end_x, end_y);
                cr.stroke()?;
                if self.tool == Tool::Arrow {
                    self.draw_arrow(cr, self.start)?;
                }
            }
            Tool::Pen | Tool::PenArrow => {
                cr.move_to(x, y);
                for &(x, y) in &self.points {
                    cr.line_to(x, y);
                }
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
            Tool::Text | Tool::TextBackground | Tool::SpeechBalloon | Tool::Step => {
                let step = self.tool == Tool::Step;
                let size = if step {
                    15.0 + self.width
                } else {
                    15.0 + self.width * 2.0
                };
                cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
                cr.set_font_size(size);
                let extents = cr.text_extents(&self.text)?;
                if step {
                    let radius = (extents.width() / 2.0 + 7.0).max(size * 0.72);
                    cr.arc(x, y, radius, 0.0, std::f64::consts::TAU);
                    cr.fill()?;
                    cr.set_source_rgb(1.0, 1.0, 1.0);
                    cr.move_to(
                        x - extents.width() / 2.0 - extents.x_bearing(),
                        y - extents.height() / 2.0 - extents.y_bearing(),
                    );
                } else if matches!(self.tool, Tool::TextBackground | Tool::SpeechBalloon) {
                    let width = extents.x_advance() + 16.0;
                    let height = size + 12.0;
                    cr.rectangle(x, y, width, height);
                    if self.tool == Tool::SpeechBalloon {
                        cr.move_to(x + 9.0, y + height);
                        cr.line_to(x + 21.0, y + height);
                        cr.line_to(x + 6.0, y + height + 12.0);
                        cr.close_path();
                    }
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
            Tool::Region | Tool::RegionEllipse | Tool::RegionFreehand => {}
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
    redo: Vec<Mark>,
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
                .count()
                + 1)
            .to_string()
        } else {
            String::new()
        };
        self.pending = Some(Mark {
            tool: self.tool,
            start: point,
            end: point,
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
        if matches!(mark.tool, Tool::Blur | Tool::Pixelate | Tool::MagnifyArea) {
            let region = Region::between(mark.start, mark.end);
            if region.width == 0 || region.height == 0 {
                return Ok(());
            }
            let source = self.render(region)?;
            mark.patch = Some(filtered_patch(&source, mark.tool)?);
        }
        self.marks.push(mark);
        self.redo.clear();
        Ok(())
    }

    pub fn undo(&mut self) {
        if let Some(mark) = self.marks.pop() {
            self.redo.push(mark);
        }
    }

    pub fn redo(&mut self) {
        if let Some(mark) = self.redo.pop() {
            self.marks.push(mark);
        }
    }

    fn draw_image(&self, cr: &Context) -> Result<(), cairo::Error> {
        cr.set_source_surface(&self.image, 0.0, 0.0)?;
        cr.paint()?;
        for mark in &self.marks {
            mark.draw(cr)?;
        }
        Ok(())
    }

    fn render(&self, region: Region) -> Result<ImageSurface, cairo::Error> {
        let image = ImageSurface::create(Format::Rgb24, region.width, region.height)?;
        let cr = Context::new(&image)?;
        cr.translate(-f64::from(region.x), -f64::from(region.y));
        self.draw_image(&cr)?;
        Ok(image)
    }

    pub fn export(&self) -> crate::screen::Result<Option<gtk::gdk_pixbuf::Pixbuf>> {
        let Some(region) = self.selection else {
            return Ok(None);
        };
        let image = self.render(region)?;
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
        self.draw_image(cr)?;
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
        if self.magnifier
            && let Some(point) = self.pointer
        {
            self.draw_magnifier(cr, point)?;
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
