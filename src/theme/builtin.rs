use ratatui::style::Color;

use super::Theme;

const fn rgb(hex: u32) -> Color {
    Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Dark slate surfaces with soft pastel subject tints (etudier's default palette).
pub const DEFAULT: Theme = Theme {
    background: Color::Reset,
    surface: rgb(0x1e2230),
    surface_alt: rgb(0x272c3c),
    text: rgb(0xdfe3ee),
    muted: rgb(0x7c849a),
    accent: rgb(0x8fb4ff),
    good: rgb(0x8ad6a0),
    bad: rgb(0xf38ba8),
    warn: rgb(0xf5c27a),
    subjects: [
        rgb(0xf0b45a),
        rgb(0x5fd4c4),
        rgb(0xb79cff),
        rgb(0xf28fad),
        rgb(0x8fb4ff),
        rgb(0xa6da95),
        rgb(0xeed49f),
        rgb(0x91d7e3),
    ],
    heat_ramp: [
        rgb(0x272c3c),
        rgb(0x2f4a5e),
        rgb(0x3f6f8c),
        rgb(0x5e98c0),
        rgb(0x8fc4ff),
    ],
};

/// A warm light theme for daytime study.
pub const PAPER: Theme = Theme {
    background: rgb(0xf6f1e7),
    surface: rgb(0xebe3d3),
    surface_alt: rgb(0xe2d8c4),
    text: rgb(0x2e2a24),
    muted: rgb(0x8a8173),
    accent: rgb(0x2f5d9e),
    good: rgb(0x3d7a4f),
    bad: rgb(0xb3404a),
    warn: rgb(0xa6731c),
    subjects: [
        rgb(0xb5651d),
        rgb(0x1f7a70),
        rgb(0x6b4fb3),
        rgb(0xa8345f),
        rgb(0x2f5d9e),
        rgb(0x4f7a28),
        rgb(0x8a6d1c),
        rgb(0x2a7090),
    ],
    heat_ramp: [
        rgb(0xe2d8c4),
        rgb(0xc9d8c0),
        rgb(0x9cc2a0),
        rgb(0x5e9a70),
        rgb(0x2f6e45),
    ],
};

/// Muted dusk tones in the spirit of rosé-pine.
pub const ROSE: Theme = Theme {
    background: rgb(0x191724),
    surface: rgb(0x1f1d2e),
    surface_alt: rgb(0x26233a),
    text: rgb(0xe0def4),
    muted: rgb(0x6e6a86),
    accent: rgb(0xc4a7e7),
    good: rgb(0x9ccfd8),
    bad: rgb(0xeb6f92),
    warn: rgb(0xf6c177),
    subjects: [
        rgb(0xf6c177),
        rgb(0x9ccfd8),
        rgb(0xebbcba),
        rgb(0x31748f),
        rgb(0xc4a7e7),
        rgb(0xeb6f92),
        rgb(0xe0def4),
        rgb(0x908caa),
    ],
    heat_ramp: [
        rgb(0x26233a),
        rgb(0x403d52),
        rgb(0x6e5a8a),
        rgb(0x9d7fc4),
        rgb(0xc4a7e7),
    ],
};

/// Greyscale for limited terminals.
pub const MONO: Theme = Theme {
    background: Color::Reset,
    surface: Color::Black,
    surface_alt: Color::DarkGray,
    text: Color::White,
    muted: Color::Gray,
    accent: Color::White,
    good: Color::White,
    bad: Color::Gray,
    warn: Color::White,
    subjects: [Color::White; 8],
    heat_ramp: [
        Color::Black,
        Color::DarkGray,
        Color::Gray,
        Color::White,
        Color::White,
    ],
};

pub const NAMES: &[&str] = &["default", "paper", "rose", "mono"];

pub fn by_name(name: &str) -> Option<Theme> {
    match name {
        "default" => Some(DEFAULT),
        "paper" => Some(PAPER),
        "rose" => Some(ROSE),
        "mono" => Some(MONO),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_resolves() {
        for name in NAMES {
            assert!(by_name(name).is_some());
        }
        assert!(by_name("nope").is_none());
    }
}
