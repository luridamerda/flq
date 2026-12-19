use ratatui::style::{Color, Modifier, Style};

#[derive(Clone, Debug)]
pub struct Theme {
    pub name: &'static str,
    /// Background painted over the whole screen (None = keep the terminal's own).
    pub bg: Option<Color>,
    pub fg: Color,
    pub dim: Color,
    pub accent: Color,
    pub accent2: Color,
    pub up: Color,
    pub down: Color,
    pub warn: Color,
    pub border: Color,
    pub sel_bg: Color,
    pub chip_fg: Color,
    /// Per-slide colour cycle for the Recap stories (the app rotates through 7 tones).
    pub recap: [Color; 7],
}

pub const NAMES: [&str; 4] = ["terminal", "purple", "light", "mono"];

impl Theme {
    pub fn by_name(n: &str) -> Theme {
        match n {
            // Uses the terminal's own ANSI palette → follows whatever colour scheme is configured.
            "terminal" => Theme {
                name: "terminal",
                bg: None,
                fg: Color::Reset,
                dim: Color::DarkGray,
                accent: Color::Magenta,
                accent2: Color::Cyan,
                up: Color::Green,
                down: Color::Red,
                warn: Color::Yellow,
                border: Color::DarkGray,
                sel_bg: Color::Indexed(8),
                chip_fg: Color::Black,
                recap: [Color::Magenta, Color::Cyan, Color::Yellow, Color::Green, Color::Blue, Color::Red, Color::LightMagenta],
            },
            // The web/Android app's dark purple (#2D2731) with Material-style tones.
            "purple" => Theme {
                name: "purple",
                bg: Some(Color::Rgb(0x2D, 0x27, 0x31)),
                fg: Color::Rgb(0xE6, 0xE0, 0xE9),
                dim: Color::Rgb(0x9A, 0x93, 0xA1),
                accent: Color::Rgb(0xD0, 0xBC, 0xFF),
                accent2: Color::Rgb(0xEF, 0xB8, 0xC8),
                up: Color::Rgb(0x81, 0xC9, 0x95),
                down: Color::Rgb(0xF2, 0xB8, 0xB5),
                warn: Color::Rgb(0xFF, 0xD5, 0x80),
                border: Color::Rgb(0x57, 0x4F, 0x5E),
                sel_bg: Color::Rgb(0x4A, 0x44, 0x58),
                chip_fg: Color::Rgb(0x38, 0x1E, 0x72),
                recap: [Color::Rgb(0xD0, 0xBC, 0xFF), Color::Rgb(0xEF, 0xB8, 0xC8), Color::Rgb(0x81, 0xC9, 0x95), Color::Rgb(0xFF, 0xD5, 0x80), Color::Rgb(0x8A, 0xB4, 0xF8), Color::Rgb(0xF2, 0xB8, 0xB5), Color::Rgb(0x9A, 0xDB, 0xD8)],
            },
            "light" => Theme {
                name: "light",
                bg: Some(Color::Rgb(0xFE, 0xF7, 0xFF)),
                fg: Color::Rgb(0x1D, 0x1B, 0x20),
                dim: Color::Rgb(0x79, 0x74, 0x7E),
                accent: Color::Rgb(0x67, 0x50, 0xA4),
                accent2: Color::Rgb(0x7D, 0x52, 0x60),
                up: Color::Rgb(0x1B, 0x7F, 0x3B),
                down: Color::Rgb(0xB3, 0x26, 0x1E),
                warn: Color::Rgb(0x9A, 0x6B, 0x00),
                border: Color::Rgb(0xCA, 0xC4, 0xD0),
                sel_bg: Color::Rgb(0xE8, 0xDE, 0xF8),
                chip_fg: Color::Rgb(0xFF, 0xFF, 0xFF),
                recap: [Color::Rgb(0x67, 0x50, 0xA4), Color::Rgb(0x7D, 0x52, 0x60), Color::Rgb(0x1B, 0x7F, 0x3B), Color::Rgb(0x9A, 0x6B, 0x00), Color::Rgb(0x1A, 0x5F, 0xB4), Color::Rgb(0xB3, 0x26, 0x1E), Color::Rgb(0x00, 0x69, 0x6B)],
            },
            _ => Theme {
                name: "mono",
                bg: None,
                fg: Color::Reset,
                dim: Color::DarkGray,
                accent: Color::Reset,
                accent2: Color::Reset,
                up: Color::Reset,
                down: Color::Reset,
                warn: Color::Reset,
                border: Color::DarkGray,
                sel_bg: Color::DarkGray,
                chip_fg: Color::Reset,
                recap: [Color::Reset; 7],
            },
        }
    }
    pub fn next(&self) -> Theme {
        let i = NAMES.iter().position(|n| *n == self.name).unwrap_or(0);
        Theme::by_name(NAMES[(i + 1) % NAMES.len()])
    }
    /// Colour of slide `i` (cycles through the seven tones).
    pub fn slide_color(&self, i: usize) -> Color {
        self.recap[i % 7]
    }
    pub fn base(&self) -> Style {
        let s = Style::new().fg(self.fg);
        match self.bg {
            Some(b) => s.bg(b),
            None => s,
        }
    }
    pub fn dim(&self) -> Style {
        Style::new().fg(self.dim)
    }
    pub fn accent(&self) -> Style {
        Style::new().fg(self.accent)
    }
    pub fn bold(&self) -> Style {
        Style::new().fg(self.fg).add_modifier(Modifier::BOLD)
    }
    pub fn border(&self) -> Style {
        Style::new().fg(self.border)
    }
    pub fn selected(&self) -> Style {
        Style::new().bg(self.sel_bg).add_modifier(Modifier::BOLD)
    }
    /// Filled "pill" for the active tab / key caps.
    pub fn chip(&self) -> Style {
        Style::new().fg(self.chip_fg).bg(self.accent).add_modifier(Modifier::BOLD)
    }
    pub fn keycap(&self) -> Style {
        Style::new().fg(self.accent).add_modifier(Modifier::BOLD)
    }
    pub fn vote(&self, my: i64) -> Style {
        match my {
            1 => Style::new().fg(self.up).add_modifier(Modifier::BOLD),
            -1 => Style::new().fg(self.down).add_modifier(Modifier::BOLD),
            _ => self.dim(),
        }
    }
}

/// SGR parameters for printing with this colour in plain ANSI (CLI card).
pub fn sgr_fg(c: Color) -> String {
    match c {
        Color::Reset => "39".into(),
        Color::Black => "30".into(),
        Color::Red => "31".into(),
        Color::Green => "32".into(),
        Color::Yellow => "33".into(),
        Color::Blue => "34".into(),
        Color::Magenta => "35".into(),
        Color::Cyan => "36".into(),
        Color::Gray => "37".into(),
        Color::DarkGray => "90".into(),
        Color::LightRed => "91".into(),
        Color::LightGreen => "92".into(),
        Color::LightYellow => "93".into(),
        Color::LightBlue => "94".into(),
        Color::LightMagenta => "95".into(),
        Color::LightCyan => "96".into(),
        Color::White => "97".into(),
        Color::Rgb(r, g, b) => format!("38;2;{r};{g};{b}"),
        Color::Indexed(i) => format!("38;5;{i}"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cycles_all_themes() {
        let mut t = Theme::by_name("terminal");
        let mut seen = vec![];
        for _ in 0..4 {
            seen.push(t.name);
            t = t.next();
        }
        assert_eq!(t.name, "terminal");
        assert_eq!(seen, NAMES);
        assert_eq!(sgr_fg(Color::Rgb(1, 2, 3)), "38;2;1;2;3");
    }
}
