use alacritty_terminal::{
    term::color::Colors,
    vte::ansi::{NamedColor, Rgb},
};
use hex_color::HexColor;
use std::{collections::HashMap, fs};

use crate::{
    config::{
        COSMIC_THEME_DARK, COSMIC_THEME_LIGHT, ColorScheme, ColorSchemeAnsi, ColorSchemeKind,
    },
    design::{self, Palette},
    ported_themes::{PORTED, Ported},
};

fn auto_colors() -> Colors {
    let mut colors = Colors::default();

    // These colors come from `ransid`: https://gitlab.redox-os.org/redox-os/ransid/-/blob/master/src/color.rs
    /* Indexed colors */
    for value in 16..=231 {
        let convert = |value: u8| -> u8 {
            match value {
                0 => 0,
                _ => value * 0x28 + 0x28,
            }
        };

        let r = convert((value - 16) / 36 % 6);
        let g = convert((value - 16) / 6 % 6);
        let b = convert((value - 16) % 6);
        colors[value as usize] = Some(Rgb { r, g, b });
    }

    /* Grays */
    for value in 232..=255 {
        let gray = (value - 232) * 10 + 8;
        colors[value as usize] = Some(Rgb {
            r: gray,
            g: gray,
            b: gray,
        });
    }

    colors
}

impl From<&ColorScheme> for Colors {
    fn from(color_scheme: &ColorScheme) -> Self {
        let mut colors = auto_colors();

        let encode_rgb = |rgb_opt: Option<HexColor>| -> Option<Rgb> {
            let rgb = rgb_opt?;
            Some(Rgb {
                r: rgb.r,
                g: rgb.g,
                b: rgb.b,
            })
        };

        // Set normal colors
        colors[NamedColor::Black] = encode_rgb(color_scheme.normal.black);
        colors[NamedColor::Red] = encode_rgb(color_scheme.normal.red);
        colors[NamedColor::Green] = encode_rgb(color_scheme.normal.green);
        colors[NamedColor::Yellow] = encode_rgb(color_scheme.normal.yellow);
        colors[NamedColor::Blue] = encode_rgb(color_scheme.normal.blue);
        colors[NamedColor::Magenta] = encode_rgb(color_scheme.normal.magenta);
        colors[NamedColor::Cyan] = encode_rgb(color_scheme.normal.cyan);
        colors[NamedColor::White] = encode_rgb(color_scheme.normal.white);

        // Set bright colors
        colors[NamedColor::BrightBlack] = encode_rgb(color_scheme.bright.black);
        colors[NamedColor::BrightRed] = encode_rgb(color_scheme.bright.red);
        colors[NamedColor::BrightGreen] = encode_rgb(color_scheme.bright.green);
        colors[NamedColor::BrightYellow] = encode_rgb(color_scheme.bright.yellow);
        colors[NamedColor::BrightBlue] = encode_rgb(color_scheme.bright.blue);
        colors[NamedColor::BrightMagenta] = encode_rgb(color_scheme.bright.magenta);
        colors[NamedColor::BrightCyan] = encode_rgb(color_scheme.bright.cyan);
        colors[NamedColor::BrightWhite] = encode_rgb(color_scheme.bright.white);

        // Set dim colors
        colors[NamedColor::DimBlack] = encode_rgb(color_scheme.dim.black);
        colors[NamedColor::DimRed] = encode_rgb(color_scheme.dim.red);
        colors[NamedColor::DimGreen] = encode_rgb(color_scheme.dim.green);
        colors[NamedColor::DimYellow] = encode_rgb(color_scheme.dim.yellow);
        colors[NamedColor::DimBlue] = encode_rgb(color_scheme.dim.blue);
        colors[NamedColor::DimMagenta] = encode_rgb(color_scheme.dim.magenta);
        colors[NamedColor::DimCyan] = encode_rgb(color_scheme.dim.cyan);
        colors[NamedColor::DimWhite] = encode_rgb(color_scheme.dim.white);

        // Set special colors
        colors[NamedColor::Foreground] = encode_rgb(color_scheme.foreground);
        colors[NamedColor::Background] = encode_rgb(color_scheme.background);
        colors[NamedColor::Cursor] = encode_rgb(color_scheme.cursor);
        colors[NamedColor::BrightForeground] = encode_rgb(color_scheme.bright_foreground);
        colors[NamedColor::DimForeground] = encode_rgb(color_scheme.dim_foreground);

        colors
    }
}

impl From<(&str, &Colors)> for ColorScheme {
    fn from(tuple: (&str, &Colors)) -> Self {
        let (name, colors) = tuple;

        let encode_rgb = |rgb_opt: Option<Rgb>| -> Option<HexColor> {
            let rgb = rgb_opt?;
            Some(HexColor::rgb(rgb.r, rgb.g, rgb.b))
        };

        Self {
            name: name.to_string(),
            foreground: encode_rgb(colors[NamedColor::Foreground]),
            background: encode_rgb(colors[NamedColor::Background]),
            cursor: encode_rgb(colors[NamedColor::Cursor]),
            bright_foreground: encode_rgb(colors[NamedColor::BrightForeground]),
            dim_foreground: encode_rgb(colors[NamedColor::DimForeground]),
            normal: ColorSchemeAnsi {
                black: encode_rgb(colors[NamedColor::Black]),
                red: encode_rgb(colors[NamedColor::Red]),
                green: encode_rgb(colors[NamedColor::Green]),
                yellow: encode_rgb(colors[NamedColor::Yellow]),
                blue: encode_rgb(colors[NamedColor::Blue]),
                magenta: encode_rgb(colors[NamedColor::Magenta]),
                cyan: encode_rgb(colors[NamedColor::Cyan]),
                white: encode_rgb(colors[NamedColor::White]),
            },
            bright: ColorSchemeAnsi {
                black: encode_rgb(colors[NamedColor::BrightBlack]),
                red: encode_rgb(colors[NamedColor::BrightRed]),
                green: encode_rgb(colors[NamedColor::BrightGreen]),
                yellow: encode_rgb(colors[NamedColor::BrightYellow]),
                blue: encode_rgb(colors[NamedColor::BrightBlue]),
                magenta: encode_rgb(colors[NamedColor::BrightMagenta]),
                cyan: encode_rgb(colors[NamedColor::BrightCyan]),
                white: encode_rgb(colors[NamedColor::BrightWhite]),
            },
            dim: ColorSchemeAnsi {
                black: encode_rgb(colors[NamedColor::DimBlack]),
                red: encode_rgb(colors[NamedColor::DimRed]),
                green: encode_rgb(colors[NamedColor::DimGreen]),
                yellow: encode_rgb(colors[NamedColor::DimYellow]),
                blue: encode_rgb(colors[NamedColor::DimBlue]),
                magenta: encode_rgb(colors[NamedColor::DimMagenta]),
                cyan: encode_rgb(colors[NamedColor::DimCyan]),
                white: encode_rgb(colors[NamedColor::DimWhite]),
            },
        }
    }
}

pub fn cosmic_dark() -> Colors {
    let mut colors = auto_colors();

    let encode_rgb = |data: u32| -> Rgb {
        Rgb {
            r: (data >> 16) as u8,
            g: (data >> 8) as u8,
            b: data as u8,
        }
    };

    colors[NamedColor::Black] = Some(encode_rgb(0x1B1B1B));
    colors[NamedColor::Red] = Some(encode_rgb(0xF16161));
    colors[NamedColor::Green] = Some(encode_rgb(0x7CB987));
    colors[NamedColor::Yellow] = Some(encode_rgb(0xDDC74C));
    colors[NamedColor::Blue] = Some(encode_rgb(0x6296BE));
    colors[NamedColor::Magenta] = Some(encode_rgb(0xBE6DEE));
    colors[NamedColor::Cyan] = Some(encode_rgb(0x49BAC8));
    colors[NamedColor::White] = Some(encode_rgb(0xBEBEBE));

    colors[NamedColor::BrightBlack] = Some(encode_rgb(0x808080));
    colors[NamedColor::BrightRed] = Some(encode_rgb(0xFF8985));
    colors[NamedColor::BrightGreen] = Some(encode_rgb(0x97D5A0));
    colors[NamedColor::BrightYellow] = Some(encode_rgb(0xFAE365));
    colors[NamedColor::BrightBlue] = Some(encode_rgb(0x7DB1DA));
    colors[NamedColor::BrightMagenta] = Some(encode_rgb(0xD68EFF));
    colors[NamedColor::BrightCyan] = Some(encode_rgb(0x49BAC8));
    colors[NamedColor::BrightWhite] = Some(encode_rgb(0xC4C4C4));

    colors[NamedColor::DimBlack] = Some(encode_rgb(0x000000));
    colors[NamedColor::DimRed] = Some(encode_rgb(0xA04040));
    colors[NamedColor::DimGreen] = Some(encode_rgb(0x5D7D62));
    colors[NamedColor::DimYellow] = Some(encode_rgb(0x9E914A));
    colors[NamedColor::DimBlue] = Some(encode_rgb(0x486073));
    colors[NamedColor::DimMagenta] = Some(encode_rgb(0x7F46A1));
    colors[NamedColor::DimCyan] = Some(encode_rgb(0x3F7F87));
    colors[NamedColor::DimWhite] = Some(encode_rgb(0x898989));

    // Set special colors
    colors[NamedColor::Foreground] = colors[NamedColor::BrightWhite];
    // Background comes from theme settings: colors[NamedColor::Background] = colors[NamedColor::Black];
    colors[NamedColor::Cursor] = colors[NamedColor::BrightWhite];
    colors[NamedColor::BrightForeground] = colors[NamedColor::BrightWhite];
    colors[NamedColor::DimForeground] = colors[NamedColor::DimWhite];

    colors
}

pub fn cosmic_light() -> Colors {
    let mut colors = auto_colors();

    let encode_rgb = |data: u32| -> Rgb {
        Rgb {
            r: (data >> 16) as u8,
            g: (data >> 8) as u8,
            b: data as u8,
        }
    };

    colors[NamedColor::Black] = Some(encode_rgb(0x1B1B1B));
    colors[NamedColor::Red] = Some(encode_rgb(0xA24F50));
    colors[NamedColor::Green] = Some(encode_rgb(0x437E4F));
    colors[NamedColor::Yellow] = Some(encode_rgb(0x7D6E1E));
    colors[NamedColor::Blue] = Some(encode_rgb(0x516D94));
    colors[NamedColor::Magenta] = Some(encode_rgb(0x9A30CA));
    colors[NamedColor::Cyan] = Some(encode_rgb(0x227A85));
    colors[NamedColor::White] = Some(encode_rgb(0xD7D7D7));

    colors[NamedColor::BrightBlack] = Some(encode_rgb(0x000000));
    colors[NamedColor::BrightRed] = Some(encode_rgb(0x890418));
    colors[NamedColor::BrightGreen] = Some(encode_rgb(0x185529));
    colors[NamedColor::BrightYellow] = Some(encode_rgb(0x534800));
    colors[NamedColor::BrightBlue] = Some(encode_rgb(0x2E496D));
    colors[NamedColor::BrightMagenta] = Some(encode_rgb(0x6B0091));
    colors[NamedColor::BrightCyan] = Some(encode_rgb(0x00525A));
    colors[NamedColor::BrightWhite] = Some(encode_rgb(0xE8E8E8));

    colors[NamedColor::DimBlack] = Some(encode_rgb(0x262626));
    colors[NamedColor::DimRed] = Some(encode_rgb(0xB25D5E));
    colors[NamedColor::DimGreen] = Some(encode_rgb(0x528D5E));
    colors[NamedColor::DimYellow] = Some(encode_rgb(0x8C7D30));
    colors[NamedColor::DimBlue] = Some(encode_rgb(0x5F7CA4));
    colors[NamedColor::DimMagenta] = Some(encode_rgb(0xAA43DB));
    colors[NamedColor::DimCyan] = Some(encode_rgb(0x358994));
    colors[NamedColor::DimWhite] = Some(encode_rgb(0xC4C4C4));

    // Set special colors
    colors[NamedColor::Foreground] = colors[NamedColor::Black];
    // Background comes from theme settings: colors[NamedColor::Background] = colors[NamedColor::BrightWhite];
    colors[NamedColor::Cursor] = colors[NamedColor::Black];
    colors[NamedColor::BrightForeground] = colors[NamedColor::BrightBlack];
    colors[NamedColor::DimForeground] = colors[NamedColor::DimBlack];

    colors
}

// Get builtin themes
pub fn terminal_themes() -> HashMap<(String, ColorSchemeKind), Colors> {
    let mut themes = HashMap::new();
    themes.insert(
        (COSMIC_THEME_DARK.to_string(), ColorSchemeKind::Dark),
        cosmic_dark(),
    );
    themes.insert(
        (COSMIC_THEME_LIGHT.to_string(), ColorSchemeKind::Light),
        cosmic_light(),
    );
    let own = THEMED
        .iter()
        .map(|(palette, ansi)| (palette, themed(palette, palette.text, palette.text, ansi)));
    let ported = PORTED.iter().map(|ported| {
        let Ported {
            palette,
            foreground,
            cursor,
            ansi,
        } = ported;
        (palette, themed(palette, *foreground, *cursor, ansi))
    });
    for (palette, colors) in own.chain(ported) {
        let kind = if palette.dark {
            ColorSchemeKind::Dark
        } else {
            ColorSchemeKind::Light
        };
        themes.insert((palette.name.to_string(), kind), colors);
    }
    themes
}

/// Normal and bright ANSI colors, from black to white.
type Ansi = [[u32; 8]; 2];

/// Terminal colors of each interface theme, on that theme's background.
const THEMED: [(Palette, Ansi); 5] = [
    (
        design::GRAPHITE,
        [
            [
                0x2A2F3A, 0xE07A84, 0x8CC2A0, 0xD6B777, 0x7FA6DB, 0xB79AE0, 0x74BFCC, 0xC8CEDA,
            ],
            [
                0x747D90, 0xF0959D, 0xA6D8B8, 0xE8CD93, 0x9DBEEA, 0xCCB4F0, 0x93D4DF, 0xF0F3F8,
            ],
        ],
    ),
    (
        design::OBSIDIAN,
        [
            [
                0x2B2B2B, 0xDB7F7F, 0x93BF93, 0xD1B878, 0x8FAFCF, 0xBE9CC9, 0x8ABFBF, 0xCCCCCC,
            ],
            [
                0x7D7D7D, 0xEE9B9B, 0xAFD6AF, 0xE6D096, 0xABC8E4, 0xD4B6DE, 0xA6D6D6, 0xF2F2F2,
            ],
        ],
    ),
    (
        design::NORDIC,
        [
            [
                0x3B4252, 0xD8808A, 0xA3BE8C, 0xEBCB8B, 0x81A1C1, 0xC49BBB, 0x88C0D0, 0xE5E9F0,
            ],
            [
                0x7B88A1, 0xE79AA2, 0xB8D3A1, 0xF5DCA6, 0x9BBBDC, 0xD6B1CE, 0xA3D7E1, 0xF7F9FC,
            ],
        ],
    ),
    (
        design::CARBON,
        [
            [
                0x272D2E, 0xDC8080, 0x74C294, 0xD3B773, 0x7DABD0, 0xB99BD0, 0x66BFB0, 0xCAD3CE,
            ],
            [
                0x75807C, 0xEF9C9C, 0x94D9AE, 0xE7CE92, 0x9CC4E4, 0xD0B5E4, 0x88D6C8, 0xEFF5F1,
            ],
        ],
    ),
    (
        design::PAPER,
        [
            [
                0x1F2329, 0xA32633, 0x1C6540, 0x705000, 0x28589C, 0x7F358C, 0x0D626E, 0xD3D7DE,
            ],
            [
                0x5F6773, 0xBE2B39, 0x1A7747, 0x835D00, 0x2E68B8, 0x9841A8, 0x0B7280, 0xE8EAEE,
            ],
        ],
    ),
];

fn themed(palette: &Palette, foreground: u32, cursor: u32, ansi: &Ansi) -> Colors {
    /// How far dim text fades into the background.
    const DIM: f32 = 0.3;
    let color = |hex: u32| Rgb {
        r: (hex >> 16) as u8,
        g: (hex >> 8) as u8,
        b: hex as u8,
    };
    let dim = |hex: u32| {
        let c = design::mix(design::rgba(hex), design::rgba(palette.background), DIM);
        let byte = |v: f32| (v * 255.0).round() as u8;
        Rgb {
            r: byte(c.red),
            g: byte(c.green),
            b: byte(c.blue),
        }
    };
    let mut colors = auto_colors();
    let [normal, bright] = ansi;
    for (i, (normal, bright)) in normal.iter().zip(bright).enumerate() {
        colors[NamedColor::Black as usize + i] = Some(color(*normal));
        colors[NamedColor::BrightBlack as usize + i] = Some(color(*bright));
        colors[NamedColor::DimBlack as usize + i] = Some(dim(*normal));
    }
    // The background is left out: it is the interface theme's own.
    colors[NamedColor::Foreground] = Some(color(foreground));
    colors[NamedColor::Cursor] = Some(color(cursor));
    colors[NamedColor::BrightForeground] = Some(color(foreground));
    colors[NamedColor::DimForeground] = Some(dim(foreground));
    colors
}

// Helper function to export builtin themes to theme files
#[allow(dead_code)]
pub fn export() {
    for ((name, _color_scheme_kind), theme) in terminal_themes() {
        let color_scheme = ColorScheme::from((name.as_str(), &theme));

        // Ensure conversion to and from ColorScheme matches original theme
        {
            let theme_conv = Colors::from(&color_scheme);
            for i in 0..alacritty_terminal::term::color::COUNT {
                assert_eq!(theme[i], theme_conv[i]);
            }
        }

        let ron = match ron::ser::to_string_pretty(&color_scheme, ron::ser::PrettyConfig::new()) {
            Ok(ok) => ok,
            Err(err) => {
                log::error!("failed to export {name:?}: {err}");
                continue;
            }
        };

        let path = format!("color-schemes/{name}.ron");
        match fs::write(&path, ron) {
            Ok(()) => {
                log::info!("exported {path:?}");
            }
            Err(err) => {
                log::error!("failed to esport {path:?}: {err}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_colors_are_readable_on_their_background() {
        for (palette, ansi) in &THEMED {
            let colors = themed(palette, palette.text, palette.text, ansi);
            let ratio = |index: usize| {
                let c = colors[index].unwrap();
                let hex = u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b);
                design::contrast(design::rgba(hex), design::rgba(palette.background))
            };
            let name = palette.name;
            for i in 1..=6 {
                assert!(ratio(i) >= 4.5, "{name} {i}: {}", ratio(i));
                assert!(ratio(8 + i) >= 4.5, "{name} bright {i}: {}", ratio(8 + i));
                let dim = ratio(NamedColor::DimBlack as usize + i);
                assert!(dim >= 3.0, "{name} dim {i}: {dim}");
            }
            // Comments, hints and suggestions.
            assert!(ratio(8) >= 3.5, "{name} bright black: {}", ratio(8));
            assert!(ratio(NamedColor::Foreground as usize) >= 7.0, "{name} text");
        }
    }
}
