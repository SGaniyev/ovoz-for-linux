//! A small label near the bottom of the screen. Never takes the focus or the clicks.
//! On Wayland it goes through XWayland: there is no other way that works on every desktop.

use fontdue::{Font, FontSettings};
use std::process::Command;
use x11rb::COPY_DEPTH_FROM_PARENT;
use x11rb::connection::Connection;
use x11rb::errors::ReplyOrIdError;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::*;
use x11rb::resource_manager;
use x11rb::rust_connection::RustConnection;

// 0xRRGGBB
const BACKGROUND: u32 = 0x24_262A;
const TEXT: u32 = 0xF5_F5F5;
const RED: u32 = 0xF0_3B3B;

pub struct Hud {
    connection: RustConnection,
    root: Window,
    depth: u8,
    window: Window,
    gc: Gcontext,
    font: Font,
    /// Real pixels in a logical one.
    scale: f32,
}

/// What to draw.
struct Picture {
    width: usize,
    height: usize,
    pixels: Vec<u32>,
}

impl Picture {
    /// - `alpha`: 0..=255.
    fn paint(&mut self, x: i32, y: i32, color: u32, alpha: u32) {
        if (0..self.width as i32).contains(&x) && (0..self.height as i32).contains(&y) {
            let pixel = &mut self.pixels[y as usize * self.width + x as usize];
            *pixel = [16, 8, 0].into_iter().fold(0, |mixed, shift| {
                let (from, to) = (*pixel >> shift & 0xFF, color >> shift & 0xFF);
                mixed | (from * (255 - alpha) + to * alpha) / 255 << shift
            });
        }
    }
}

fn load_font() -> Option<Font> {
    // Uzbek needs both Latin with ʻ and Cyrillic.
    let found = Command::new("fc-match").args(["-f", "%{file}", "sans-serif:medium:lang=uz:scalable=true"]).output();
    let path = found.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let usual = ["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/TTF/DejaVuSans.ttf"].map(String::from);
    path.into_iter().chain(usual).find_map(|path| Font::from_bytes(std::fs::read(path).ok()?, FontSettings::default()).ok())
}

impl Hud {
    /// `None` without a usable font or X.
    pub fn new() -> Option<Hud> {
        Hud::create(load_font()?).ok()
    }

    fn create(font: Font) -> Result<Hud, Box<dyn std::error::Error>> {
        let (connection, screen) = x11rb::connect(None)?;
        let screen = &connection.setup().roots[screen];
        let (root, depth) = (screen.root, screen.root_depth);
        let dpi = resource_manager::new_from_default(&connection)?.get_value::<f32>("Xft.dpi", "").ok().flatten();
        let (window, gc) = (connection.generate_id()?, connection.generate_id()?);
        // Window managers leave such a window alone, so it is never activated.
        let look = CreateWindowAux::new().override_redirect(1).background_pixel(BACKGROUND);
        connection.create_window(COPY_DEPTH_FROM_PARENT, window, root, 0, 0, 1, 1, 0, WindowClass::INPUT_OUTPUT, 0, &look)?;
        connection.create_gc(gc, window, &CreateGCAux::new())?;
        // Clicks go through it.
        connection.shape_rectangles(shape::SO::SET, shape::SK::INPUT, ClipOrdering::UNSORTED, window, 0, 0, &[])?;
        connection.flush()?;
        Ok(Hud { connection, root, depth, window, gc, font, scale: (dpi.unwrap_or(96.0) / 96.0).clamp(1.0, 4.0) })
    }

    fn scaled(&self, value: f32) -> i32 {
        (value * self.scale).round() as i32
    }

    /// - `dot`: show the red recording mark.
    pub fn show(&self, text: &str, dot: bool) {
        _ = self.try_show(text, dot);
    }

    fn try_show(&self, text: &str, dot: bool) -> Result<(), ReplyOrIdError> {
        let screen = self.screen()?;
        let picture = self.draw(text, dot, screen.width as usize);
        let (width, height) = (picture.width as u16, picture.height as u16);
        let x = screen.x as i32 + (screen.width as i32 - width as i32) / 2;
        let y = screen.y as i32 + screen.height as i32 - height as i32 - self.scaled(90.0);

        // As its background, the X server itself repaints it whenever needed.
        let pixmap = self.connection.generate_id()?;
        self.connection.create_pixmap(self.depth, pixmap, self.window, width, height)?;
        let bytes: Vec<u8> = picture.pixels.iter().flat_map(|p| p.to_ne_bytes()).collect();
        self.connection.put_image(ImageFormat::Z_PIXMAP, pixmap, self.gc, width, height, 0, 0, 0, self.depth, &bytes)?;
        self.connection.change_window_attributes(self.window, &ChangeWindowAttributesAux::new().background_pixmap(pixmap))?;
        self.connection.free_pixmap(pixmap)?;
        let place = ConfigureWindowAux::new().x(x).y(y).width(width as u32).height(height as u32).stack_mode(StackMode::ABOVE);
        self.connection.configure_window(self.window, &place)?;
        self.round_corners(width, height)?;
        self.connection.map_window(self.window)?;
        self.connection.clear_area(false, self.window, 0, 0, 0, 0)?;
        self.connection.flush()?;
        Ok(())
    }

    pub fn hide(&self) {
        _ = self.connection.unmap_window(self.window);
        _ = self.connection.flush();
    }

    /// The monitor with the mouse pointer.
    fn screen(&self) -> Result<Rectangle, ReplyOrIdError> {
        let pointer = self.connection.query_pointer(self.root)?.reply()?;
        let monitors = self.connection.randr_get_monitors(self.root, true)?.reply()?.monitors;
        let areas = monitors.iter().map(|m| Rectangle { x: m.x, y: m.y, width: m.width, height: m.height });
        let has_pointer = |a: &Rectangle| {
            (a.x as i32..a.x as i32 + a.width as i32).contains(&(pointer.root_x as i32))
                && (a.y as i32..a.y as i32 + a.height as i32).contains(&(pointer.root_y as i32))
        };
        if let Some(area) = areas.clone().find(has_pointer).or(areas.clone().next()) {
            return Ok(area);
        }
        let root = self.connection.get_geometry(self.root)?.reply()?;
        Ok(Rectangle { x: 0, y: 0, width: root.width, height: root.height })
    }

    fn round_corners(&self, width: u16, height: u16) -> Result<(), ReplyOrIdError> {
        let radius = self.scaled(10.0) as u16;
        let mut rows = vec![Rectangle { x: 0, y: radius as i16, width, height: height - 2 * radius }];
        for row in 0..radius {
            let up = (radius - row) as f32 - 0.5;
            let inset = (radius as f32 - (radius as f32 * radius as f32 - up * up).sqrt()).round() as u16;
            for y in [row, height - 1 - row] {
                rows.push(Rectangle { x: inset as i16, y: y as i16, width: width - 2 * inset, height: 1 });
            }
        }
        self.connection.shape_rectangles(shape::SO::SET, shape::SK::BOUNDING, ClipOrdering::UNSORTED, self.window, 0, 0, &rows)?;
        Ok(())
    }

    fn draw(&self, text: &str, dot: bool, max_width: usize) -> Picture {
        let size = 16.0 * self.scale;
        let height = self.scaled(42.0) as usize;
        let left = self.scaled(if dot { 36.0 } else { 18.0 });
        let text_width: f32 = text.chars().map(|c| self.font.metrics(c, size).advance_width).sum();
        let width = (left as usize + text_width.ceil() as usize + self.scaled(18.0) as usize).min(max_width);
        let mut picture = Picture { width, height, pixels: vec![BACKGROUND; width * height] };
        if dot {
            let (middle_x, middle_y, radius) = (23.0 * self.scale, height as f32 / 2.0, 5.0 * self.scale);
            for y in 0..height as i32 {
                for x in 0..left {
                    let distance = (x as f32 + 0.5 - middle_x).hypot(y as f32 + 0.5 - middle_y);
                    picture.paint(x, y, RED, ((radius - distance + 0.5).clamp(0.0, 1.0) * 255.0) as u32);
                }
            }
        }
        let line = self.font.horizontal_line_metrics(size);
        let (ascent, descent) = line.map_or((size * 0.8, size * -0.2), |l| (l.ascent, l.descent));
        let baseline = ((height as f32 + ascent + descent) / 2.0).round() as i32;
        let mut pen = left as f32;
        for c in text.chars() {
            let (metrics, coverage) = self.font.rasterize(c, size);
            let top = baseline - metrics.ymin - metrics.height as i32;
            for (i, alpha) in coverage.iter().enumerate() {
                let (column, row) = (i % metrics.width, i / metrics.width);
                picture.paint(pen.round() as i32 + metrics.xmin + column as i32, top + row as i32, TEXT, *alpha as u32);
            }
            pen += metrics.advance_width;
        }
        picture
    }
}
