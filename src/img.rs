//! Images: avatar preparation, a hi-res glyph renderer (braille, truecolor) for terminals without
//! a graphics protocol (e.g. Alacritty), and kitty / iTerm2 escape encoders for the CLI.
use crate::util::{initials, name_color};
use anyhow::{Result, anyhow, bail};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use image::{DynamicImage, GenericImageView, imageops::FilterType};
use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};

pub const MAX_INPUT: usize = 25 * 1024 * 1024;
pub const AVATAR_MAX_PX: u32 = 512;

pub struct Prepared {
    pub bytes: Vec<u8>,
    pub filename: String,
    pub mime: &'static str,
    pub width: u32,
    pub height: u32,
    pub orig_len: usize,
    pub preview: DynamicImage,
}

/// Detect the image format from magic bytes.
pub fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("image/png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else if b.starts_with(b"GIF8") {
        Some("image/gif")
    } else {
        None
    }
}

pub fn to_png(img: &DynamicImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let _ = img.write_to(&mut out, image::ImageFormat::Png);
    out.into_inner()
}

/// Validate, downscale (≤512px) and re-encode a picture for upload.
/// `raw` keeps PNG/JPEG bytes untouched.
pub fn prepare_avatar(bytes: &[u8], raw: bool) -> Result<Prepared> {
    if bytes.len() > MAX_INPUT {
        bail!("file too large ({} MB, max {} MB)", bytes.len() >> 20, MAX_INPUT >> 20);
    }
    let mime = sniff(bytes).ok_or_else(|| anyhow!("not a supported image (png, jpeg, webp, gif)"))?;
    let img = image::load_from_memory(bytes).map_err(|e| anyhow!("cannot decode image: {e}"))?;
    let (w, h) = img.dimensions();
    if raw && matches!(mime, "image/png" | "image/jpeg") {
        return Ok(Prepared {
            bytes: bytes.to_vec(),
            filename: if mime == "image/png" { "avatar.png" } else { "avatar.jpg" }.into(),
            mime,
            width: w,
            height: h,
            orig_len: bytes.len(),
            preview: img,
        });
    }
    let img = if w.max(h) > AVATAR_MAX_PX { img.resize(AVATAR_MAX_PX, AVATAR_MAX_PX, FilterType::Lanczos3) } else { img };
    let (w, h) = img.dimensions();
    let translucent = img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p[3] < 255);
    let (out, mime, filename) = if translucent {
        (to_png(&img), "image/png", "avatar.png")
    } else {
        let mut buf = std::io::Cursor::new(Vec::new());
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 90);
        img.to_rgb8().write_with_encoder(enc).map_err(|e| anyhow!("encode failed: {e}"))?;
        (buf.into_inner(), "image/jpeg", "avatar.jpg")
    };
    Ok(Prepared { bytes: out, filename: filename.into(), mime, width: w, height: h, orig_len: bytes.len(), preview: img })
}

// ------------------------------------------------------------------ glyph renderer

pub type Rgb = (u8, u8, u8);
#[derive(Clone, Debug, PartialEq)]
pub struct GCell {
    pub ch: char,
    pub fg: Option<Rgb>,
    pub bg: Option<Rgb>,
}
const BLANK: GCell = GCell { ch: ' ', fg: None, bg: None };

/// Braille dot bit for pixel (x in 0..2, y in 0..4) of a cell.
fn dot(x: u32, y: u32) -> u32 {
    match (x, y) {
        (0, 0) => 0x01,
        (0, 1) => 0x02,
        (0, 2) => 0x04,
        (1, 0) => 0x08,
        (1, 1) => 0x10,
        (1, 2) => 0x20,
        (0, 3) => 0x40,
        _ => 0x80,
    }
}

/// Render `img` into a `cols`×`rows` grid of cells using braille (2×4 px per cell) with two
/// colours per cell (foreground dots over a background fill) — far sharper than half-blocks.
/// The image is centre-cropped to fill; `circle` masks the corners (nice for avatars).
pub fn glyph_grid(img: &DynamicImage, cols: u32, rows: u32, circle: bool) -> Vec<Vec<GCell>> {
    let (pw, ph) = (cols * 2, rows * 4);
    let px = img.resize_to_fill(pw, ph, FilterType::Lanczos3).to_rgba8();
    let (cx, cy, r) = (pw as f32 / 2.0, ph as f32 / 2.0, pw.min(ph) as f32 / 2.0);
    let sample = |x: u32, y: u32| -> Option<[f32; 3]> {
        let p = px.get_pixel(x, y).0;
        if p[3] < 128 {
            return None;
        }
        if circle {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            if dx * dx + dy * dy > r * r {
                return None;
            }
        }
        Some([p[0] as f32, p[1] as f32, p[2] as f32])
    };
    let lum = |c: &[f32; 3]| 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
    let avg = |v: &[[f32; 3]]| -> Rgb {
        let n = v.len().max(1) as f32;
        let s = v.iter().fold([0f32; 3], |a, c| [a[0] + c[0], a[1] + c[1], a[2] + c[2]]);
        ((s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8)
    };
    let mut grid = Vec::with_capacity(rows as usize);
    for cy_ in 0..rows {
        let mut row = Vec::with_capacity(cols as usize);
        for cx_ in 0..cols {
            let mut cells: Vec<(u32, u32, Option<[f32; 3]>)> = Vec::with_capacity(8);
            for y in 0..4 {
                for x in 0..2 {
                    cells.push((x, y, sample(cx_ * 2 + x, cy_ * 4 + y)));
                }
            }
            let opaque: Vec<[f32; 3]> = cells.iter().filter_map(|c| c.2).collect();
            if opaque.is_empty() {
                row.push(BLANK);
                continue;
            }
            if opaque.len() < 8 {
                // Edge cell: draw opaque pixels as dots over the terminal background.
                let mask = cells.iter().filter(|c| c.2.is_some()).fold(0, |m, c| m | dot(c.0, c.1));
                row.push(GCell { ch: char::from_u32(0x2800 + mask).unwrap(), fg: Some(avg(&opaque)), bg: None });
                continue;
            }
            let mean = opaque.iter().map(lum).sum::<f32>() / 8.0;
            let (lo, hi) = opaque.iter().map(lum).fold((255f32, 0f32), |(l, h), v| (l.min(v), h.max(v)));
            if hi - lo < 20.0 {
                row.push(GCell { ch: ' ', fg: None, bg: Some(avg(&opaque)) });
                continue;
            }
            let (mut on, mut off, mut mask) = (vec![], vec![], 0u32);
            for (x, y, c) in &cells {
                let c = c.unwrap();
                if lum(&c) >= mean {
                    mask |= dot(*x, *y);
                    on.push(c);
                } else {
                    off.push(c);
                }
            }
            row.push(GCell { ch: char::from_u32(0x2800 + mask).unwrap(), fg: Some(avg(&on)), bg: Some(avg(&off)) });
        }
        grid.push(row);
    }
    grid
}

pub fn grid_to_lines(g: &[Vec<GCell>]) -> Vec<Line<'static>> {
    g.iter()
        .map(|row| {
            Line::from(
                row.iter()
                    .map(|c| {
                        let mut st = Style::new();
                        if let Some((r, g, b)) = c.fg {
                            st = st.fg(Color::Rgb(r, g, b));
                        }
                        if let Some((r, g, b)) = c.bg {
                            st = st.bg(Color::Rgb(r, g, b));
                        }
                        Span::styled(c.ch.to_string(), st)
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .collect()
}

pub fn grid_to_ansi(g: &[Vec<GCell>]) -> Vec<String> {
    g.iter()
        .map(|row| {
            let mut s = String::new();
            for c in row {
                match (c.fg, c.bg) {
                    (None, None) => s.push_str("\x1b[0m"),
                    (fg, bg) => {
                        s.push_str("\x1b[0m");
                        if let Some((r, g, b)) = fg {
                            s.push_str(&format!("\x1b[38;2;{r};{g};{b}m"));
                        }
                        if let Some((r, g, b)) = bg {
                            s.push_str(&format!("\x1b[48;2;{r};{g};{b}m"));
                        }
                    }
                }
                s.push(c.ch);
            }
            s.push_str("\x1b[0m");
            s
        })
        .collect()
}

/// A solid colour tile with the person's initials — shown when there is no avatar picture.
pub fn badge_lines(name: &str, cols: u16, rows: u16) -> Vec<Line<'static>> {
    let (r, g, b) = name_color(name);
    let fg = if 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32 > 140.0 { Color::Black } else { Color::White };
    let st = Style::new().bg(Color::Rgb(r, g, b)).fg(fg).bold();
    let ini = initials(name);
    let mid = rows / 2;
    (0..rows)
        .map(|y| {
            let text = if y == mid {
                let pad = (cols as usize).saturating_sub(ini.chars().count());
                format!("{}{}{}", " ".repeat(pad / 2), ini, " ".repeat(pad - pad / 2))
            } else {
                " ".repeat(cols as usize)
            };
            Line::from(Span::styled(text, st))
        })
        .collect()
}
// ------------------------------------------------------------------ CLI protocols

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Proto {
    Kitty,
    Iterm2,
    Sixel,
    None,
}

/// Environment-based detection (no terminal query, so it costs nothing).
pub fn detect_proto() -> Proto {
    let e = |k: &str| std::env::var(k).unwrap_or_default();
    if std::env::var_os("TMUX").is_some() || e("TERM").starts_with("screen") {
        return Proto::None;
    }
    let (term, prog) = (e("TERM"), e("TERM_PROGRAM"));
    let has = |k: &str| std::env::var_os(k).is_some();
    if has("KITTY_WINDOW_ID") || term.contains("kitty") || term.contains("ghostty") || matches!(prog.as_str(), "ghostty" | "WezTerm") {
        Proto::Kitty
    } else if prog == "iTerm.app" || e("LC_TERMINAL") == "iTerm2" {
        Proto::Iterm2
    } else if has("KONSOLE_VERSION") || term.contains("foot") || term.contains("mlterm") || term.contains("contour") || prog == "contour" {
        Proto::Sixel // Konsole (22.04+), foot, mlterm, contour: sixel
    } else {
        Proto::None
    }
}

/// Terminal cell size in pixels (from the window-size ioctl), with a sane fallback.
pub fn cell_px() -> (u32, u32) {
    if let Ok(w) = ratatui::crossterm::terminal::window_size()
        && w.columns > 0 && w.rows > 0 && w.width > 0 && w.height > 0 {
            return ((w.width as u32 / w.columns as u32).max(4), (w.height as u32 / w.rows as u32).max(8));
        }
    (9, 18)
}

/// Sixel: no cell scaling in the protocol, so size the bitmap to exactly `cols`×`rows` cells.
pub fn sixel_seq(im: &DynamicImage, cols: u32, rows: u32) -> String {
    let (cw, ch) = cell_px();
    let rgba = im.resize_to_fill(cols * cw, rows * ch, image::imageops::FilterType::Lanczos3).to_rgba8();
    let opts = icy_sixel::EncodeOptions { max_colors: 128, ..Default::default() };
    icy_sixel::sixel_encode(rgba.as_raw(), rgba.width() as usize, rgba.height() as usize, &opts).unwrap_or_default()
}

/// Escape sequence drawing `im` over `cols`×`rows` cells with protocol `p` (cursor handling is the caller's).
pub fn proto_seq(p: Proto, im: &DynamicImage, cols: u32, rows: u32) -> String {
    match p {
        Proto::Sixel => sixel_seq(im, cols, rows),
        Proto::Kitty | Proto::Iterm2 => {
            let png = to_png(&im.resize_to_fill(cols * 10, rows * 20, image::imageops::FilterType::Lanczos3));
            if p == Proto::Kitty { kitty_seq(&png, cols, rows) } else { iterm_seq(&png, cols, rows) }
        }
        Proto::None => String::new(),
    }
}

/// Kitty graphics: transmit+display a PNG over `cols`×`rows` cells, cursor not moved.
pub fn kitty_seq(png: &[u8], cols: u32, rows: u32) -> String {
    let b64 = B64.encode(png);
    let chunks: Vec<&str> = b64.as_bytes().chunks(4096).map(|c| std::str::from_utf8(c).unwrap()).collect();
    let mut out = String::new();
    for (i, c) in chunks.iter().enumerate() {
        let more = if i + 1 < chunks.len() { 1 } else { 0 };
        if i == 0 {
            out.push_str(&format!("\x1b_Ga=T,f=100,q=2,C=1,c={cols},r={rows},m={more};{c}\x1b\\"));
        } else {
            out.push_str(&format!("\x1b_Gm={more};{c}\x1b\\"));
        }
    }
    out
}
pub fn iterm_seq(png: &[u8], cols: u32, rows: u32) -> String {
    format!("\x1b]1337;File=inline=1;width={cols};height={rows};preserveAspectRatio=0:{}\x07", B64.encode(png))
}

/// Pre-shrink downloaded avatars (kept on disk for the CLI card).
pub fn thumbnail_png(bytes: &[u8], px: u32) -> Result<Vec<u8>> {
    let img = image::load_from_memory(bytes)?;
    Ok(to_png(&img.resize_to_fill(px, px, FilterType::Lanczos3)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn solid(w: u32, h: u32, c: [u8; 4]) -> DynamicImage {
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(w, h, Rgba(c)))
    }
    #[test]
    fn solid_image_is_flat_cells() {
        let g = glyph_grid(&solid(64, 64, [200, 10, 10, 255]), 4, 2, false);
        assert_eq!(g.len(), 2);
        assert!(g.iter().flatten().all(|c| c.ch == ' ' && c.bg == Some((200, 10, 10))));
    }
    #[test]
    fn half_split_uses_braille_dots() {
        // left half white, right half black → left column dots on (0x01|0x02|0x04|0x40 = 0x47)
        let mut im = RgbaImage::from_pixel(2, 4, Rgba([0, 0, 0, 255]));
        for y in 0..4 {
            im.put_pixel(0, y, Rgba([255, 255, 255, 255]));
        }
        let g = glyph_grid(&DynamicImage::ImageRgba8(im), 1, 1, false);
        let c = &g[0][0];
        assert_eq!(c.ch, char::from_u32(0x2800 + 0x47).unwrap());
        assert_eq!(c.fg, Some((255, 255, 255)));
        assert_eq!(c.bg, Some((0, 0, 0)));
    }
    #[test]
    fn circle_masks_corners() {
        let g = glyph_grid(&solid(64, 64, [9, 9, 9, 255]), 8, 4, true);
        assert!(g[0][0].bg.is_none() && g[0][0].ch != '\u{28FF}', "corner must not be a filled cell");
        assert_ne!(g[2][4], BLANK);
    }
    #[test]
    fn sniff_and_prepare() {
        let png = to_png(&solid(900, 300, [1, 2, 3, 255]));
        assert_eq!(sniff(&png), Some("image/png"));
        assert_eq!(sniff(b"hello world, not an image"), None);
        let p = prepare_avatar(&png, false).unwrap();
        assert_eq!((p.width, p.height), (512, 171));
        assert_eq!(p.mime, "image/jpeg"); // opaque → JPEG
        assert!(prepare_avatar(b"nope", false).is_err());
        let raw = prepare_avatar(&png, true).unwrap();
        assert_eq!(raw.bytes, png);
    }
    #[test]
    fn kitty_chunks() {
        let big = vec![7u8; 10_000];
        let s = kitty_seq(&big, 10, 5);
        assert!(s.starts_with("\x1b_Ga=T,f=100,q=2,C=1,c=10,r=5,m=1;"));
        assert!(s.ends_with("\x1b\\"));
        assert_eq!(s.matches("\x1b_G").count(), 4); // 13336 b64 bytes / 4096
        assert!(s.contains("m=0;"));
        assert!(iterm_seq(&[1, 2, 3], 4, 2).starts_with("\x1b]1337;File=inline=1;width=4;height=2"));
    }
    #[test]
    fn ansi_rows_reset() {
        let g = glyph_grid(&solid(8, 8, [10, 20, 30, 255]), 2, 1, false);
        let a = grid_to_ansi(&g);
        assert!(a[0].ends_with("\x1b[0m") && a[0].contains("48;2;10;20;30"));
    }

    #[test]
    fn sixel_is_dcs_wrapped_and_proto_seq_dispatches() {
        let im = DynamicImage::ImageRgba8(image::RgbaImage::from_fn(40, 40, |x, y| image::Rgba([(x * 6) as u8, (y * 6) as u8, 90, 255])));
        let s = sixel_seq(&im, 4, 2);
        assert!(s.starts_with("\x1bP") && s.ends_with("\x1b\\"), "{}", &s[..s.len().min(20)]);
        assert!(proto_seq(Proto::Sixel, &im, 4, 2).starts_with("\x1bP"));
        assert!(proto_seq(Proto::Kitty, &im, 4, 2).starts_with("\x1b_G"));
        assert!(proto_seq(Proto::None, &im, 4, 2).is_empty());
    }
}
