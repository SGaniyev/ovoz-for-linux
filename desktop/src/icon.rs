//! The tray icon: a speech bubble with a sound wave in it, drawn without any image files.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Idle,
    Recording,
    Working,
}

/// Signed distance to a rounded rectangle: negative inside.
fn rounded(x: f32, y: f32, (left, top, w, h): (f32, f32, f32, f32), radius: f32) -> f32 {
    let dx = (x - left - w / 2.0).abs() - w / 2.0 + radius;
    let dy = (y - top - h / 2.0).abs() - h / 2.0 + radius;
    dx.max(dy).min(0.0) + dx.max(0.0).hypot(dy.max(0.0)) - radius
}

/// Is this point of the 20 x 20 drawing painted?
fn painted(icon: Icon, x: f32, y: f32) -> bool {
    let bubble = rounded(x, y, (1.0, 2.0, 18.0, 13.5), 4.5);
    let tail = (4.5..=10.0).contains(&x) && y >= 14.0 && y <= 19.5 - (x - 4.5);
    let heights: [f32; 4] = if icon == Icon::Working { [2.0; 4] } else { [3.5, 8.0, 5.5, 3.0] };
    let wave = heights.iter().enumerate().any(|(i, h)| {
        rounded(x, y, (4.9 + i as f32 * 2.85, 8.75 - h / 2.0, 1.8, *h), 0.9) <= 0.0
    });
    match icon {
        Icon::Idle => (bubble <= 0.0 && bubble >= -1.6) || (tail && bubble > 0.0) || wave,
        _ => (bubble <= 0.0 || tail) && !wave,
    }
}

/// Draws the icon as `size` x `size` pixels, top row first, 0xAARRGGBB with straight alpha.
pub fn draw(icon: Icon, size: usize, rgb: u32) -> Vec<u32> {
    const SUB: usize = 4;
    let scale = 20.0 / (size * SUB) as f32;
    let mut pixels = Vec::with_capacity(size * size);
    for py in 0..size {
        for px in 0..size {
            let mut hits = 0;
            for s in 0..SUB * SUB {
                let x = ((px * SUB + s % SUB) as f32 + 0.5) * scale;
                let y = ((py * SUB + s / SUB) as f32 + 0.5) * scale;
                hits += painted(icon, x, y) as u32;
            }
            pixels.push((hits * 255 / (SUB * SUB) as u32) << 24 | rgb);
        }
    }
    pixels
}

/// An .ico file with the program's icon.
pub fn ico_file() -> Vec<u8> {
    const SIZES: [usize; 6] = [16, 24, 32, 48, 64, 128];
    let mut header = vec![0u8, 0, 1, 0, SIZES.len() as u8, 0];
    let mut images: Vec<u8> = vec![];
    for size in SIZES {
        let mask_row = size.div_ceil(32) * 4;
        let mut image: Vec<u8> = vec![];
        for field in [40, size as u32, 2 * size as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
            image.extend(field.to_le_bytes());
        }
        for row in draw(Icon::Recording, size, 0x2F7DF6).chunks(size).rev() {
            row.iter().for_each(|p| image.extend(p.to_le_bytes()));
        }
        image.resize(image.len() + mask_row * size, 0);
        header.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        header.extend((image.len() as u32).to_le_bytes());
        header.extend(((6 + 16 * SIZES.len() + images.len()) as u32).to_le_bytes());
        images.extend(image);
    }
    header.extend(images);
    header
}
