// SPDX-License-Identifier: GPL-3.0-only

//! Themes with the color schemes of Zashterminal, by the same author.
//!
//! The terminal colors are the original ones. The interface uses the same
//! background and hues; where its text would be hard to read, the panel, text,
//! accent and state colors are the nearest ones that pass the contrast tests.

use crate::design::Palette;

pub struct Ported {
    pub palette: Palette,
    pub foreground: u32,
    pub cursor: u32,
    /// Normal and bright ANSI colors, from black to white.
    pub ansi: [[u32; 8]; 2],
}

pub const PORTED: [Ported; 27] = [
    Ported {
        palette: Palette {
            name: "Ayu Mirage",
            dark: true,
            background: 0x1F2430,
            panel: 0x252B3B,
            surface: 0x2F3543,
            text: 0xCCCAC2,
            accent: 0x73D0FF,
            success: 0xB8CC52,
            warning: 0xFFCC66,
            error: 0xFFA5A5,
        },
        foreground: 0xCCCAC2,
        cursor: 0xFFCC66,
        ansi: [
            [
                0x191E2A, 0xFF6666, 0xB8CC52, 0xFFCC66, 0x73D0FF, 0xD4BFFF, 0x95E6CB, 0xE6E1CF,
            ],
            [
                0x707A8C, 0xFF6666, 0xB8CC52, 0xFFD173, 0x73D0FF, 0xDFBFFF, 0x95E6CB, 0xF3F4F5,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Catppuccin Latte",
            dark: false,
            background: 0xEFF1F5,
            panel: 0xE6E9EF,
            surface: 0xDDE0E7,
            text: 0x4C4F69,
            accent: 0x1E66F5,
            success: 0x246016,
            warning: 0x784A02,
            error: 0xAC062C,
        },
        foreground: 0x4C4F69,
        cursor: 0xDC8A78,
        ansi: [
            [
                0x5C5F77, 0xD20F39, 0x40A02B, 0xDF8E1D, 0x1E66F5, 0xEA76CB, 0x179299, 0xACB0BE,
            ],
            [
                0x6C6F85, 0xD20F39, 0x40A02B, 0xDF8E1D, 0x1E66F5, 0xEA76CB, 0x179299, 0x4C4F69,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Catppuccin Mocha",
            dark: true,
            background: 0x1E1E2E,
            panel: 0x181825,
            surface: 0x252430,
            text: 0xF5E0DC,
            accent: 0x89B4FA,
            success: 0xA6E3A1,
            warning: 0xEAD4A5,
            error: 0xF38BA8,
        },
        foreground: 0xF5E0DC,
        cursor: 0xF5E0DC,
        ansi: [
            [
                0x45475A, 0xF38BA8, 0xA6E3A1, 0xF9E2AF, 0x89B4FA, 0xF5C2E7, 0x94E2D5, 0xBAC2DE,
            ],
            [
                0x585B70, 0xF38BA8, 0xA6E3A1, 0xF9E2AF, 0x89B4FA, 0xF5C2E7, 0x94E2D5, 0xCDD6F4,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Dracula",
            dark: true,
            background: 0x282A36,
            panel: 0x3A3C4E,
            surface: 0x454758,
            text: 0xF8F8F2,
            accent: 0xBD93F9,
            success: 0x4EF377,
            warning: 0xD4DC7B,
            error: 0xFFC6C6,
        },
        foreground: 0xF8F8F2,
        cursor: 0xF8F8F2,
        ansi: [
            [
                0x000000, 0xFF5555, 0x50FA7B, 0xF1FA8C, 0xBD93F9, 0xFF79C6, 0x8BE9FD, 0xBFBFBF,
            ],
            [
                0x4D4D4D, 0xFF6E67, 0x5AF78E, 0xF4F99D, 0xCAA9FA, 0xFF92D0, 0x9AEDFE, 0xE6E6E6,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Everforest Dark",
            dark: true,
            background: 0x2B3339,
            panel: 0x22282D,
            surface: 0x2D3236,
            text: 0xDCD3BC,
            accent: 0x7FBBB3,
            success: 0xB5CE95,
            warning: 0xDFC48B,
            error: 0xF7AAAB,
        },
        foreground: 0xD3C6AA,
        cursor: 0xD3C6AA,
        ansi: [
            [
                0x4B565C, 0xE67E80, 0xA7C080, 0xDBBC7F, 0x7FBBB3, 0xD699B6, 0x83C092, 0xD3C6AA,
            ],
            [
                0x5C6A72, 0xF85552, 0x8DA101, 0xDFA000, 0x3A94C5, 0xDF69BA, 0x35A77C, 0xE4E1CD,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Everforest Green",
            dark: true,
            background: 0x2F383A,
            panel: 0x23292B,
            surface: 0x303638,
            text: 0xFFFFFF,
            accent: 0x57E389,
            success: 0xA7D17E,
            warning: 0xDECA60,
            error: 0xFFA8AB,
        },
        foreground: 0xFFFFFF,
        cursor: 0xFFFFFF,
        ansi: [
            [
                0x000000, 0xED333B, 0x4E9A06, 0xC4A000, 0x3465A4, 0x7FE07B, 0x06989A, 0xD3D7CF,
            ],
            [
                0x555753, 0xF66151, 0x8AE234, 0xFCE94F, 0x57E389, 0x8BBD80, 0x2EC27E, 0xEEEEEC,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Everforest Light",
            dark: false,
            background: 0xFDF6E3,
            panel: 0xF5ECD6,
            surface: 0xECE4D0,
            text: 0x5A676F,
            accent: 0x2E7CA5,
            success: 0x515C00,
            warning: 0x725000,
            error: 0x9E2F2E,
        },
        foreground: 0x5C6A72,
        cursor: 0x5C6A72,
        ansi: [
            [
                0xF3EAD3, 0xF85552, 0x8DA101, 0xDFA000, 0x3A94C5, 0xDF69BA, 0x35A77C, 0x5C6A72,
            ],
            [
                0xA6B0A0, 0xE66868, 0x93B259, 0xD8A657, 0x5F9EA0, 0xD699B6, 0x83C092, 0x4F5B58,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "GitHub Dark",
            dark: true,
            background: 0x0D1117,
            panel: 0x161B22,
            surface: 0x21262D,
            text: 0xC9D1D9,
            accent: 0x58A6FF,
            success: 0x3FB950,
            warning: 0xD29922,
            error: 0xFF7B72,
        },
        foreground: 0xC9D1D9,
        cursor: 0x58A6FF,
        ansi: [
            [
                0x484F58, 0xFF7B72, 0x3FB950, 0xD29922, 0x58A6FF, 0xBC8CFF, 0x39C5CF, 0xB1BAC4,
            ],
            [
                0x6E7681, 0xFFA198, 0x56D364, 0xE3B341, 0x79C0FF, 0xD2A8FF, 0x56D4DD, 0xF0F6FC,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "GitHub Light",
            dark: false,
            background: 0xFFFFFF,
            panel: 0xF6F8FA,
            surface: 0xE9ECEE,
            text: 0x24292F,
            accent: 0x0969DA,
            success: 0x136A2D,
            warning: 0x7E5400,
            error: 0xB51C28,
        },
        foreground: 0x24292F,
        cursor: 0x0969DA,
        ansi: [
            [
                0x24292F, 0xCF222E, 0x1A7F37, 0x9A6700, 0x0969DA, 0x8250DF, 0x1B7C83, 0x57606A,
            ],
            [
                0x6E7781, 0xA40E26, 0x1F883D, 0xBF8700, 0x218BFF, 0xA475F9, 0x3192AA, 0xFFFFFF,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Gruvbox Dark Hard",
            dark: true,
            background: 0x1D2021,
            panel: 0x282828,
            surface: 0x343330,
            text: 0xEBDBB2,
            accent: 0x83A598,
            success: 0xBBBB64,
            warning: 0xE1AE4E,
            error: 0xF1A29F,
        },
        foreground: 0xEBDBB2,
        cursor: 0xEBDBB2,
        ansi: [
            [
                0x1D2021, 0xCC241D, 0x98971A, 0xD79921, 0x458588, 0xB16286, 0x689D6A, 0xA89984,
            ],
            [
                0x928374, 0xFB4934, 0xB8BB26, 0xFABD2F, 0x83A598, 0xD3869B, 0x8EC07C, 0xEBDBB2,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Gruvbox Light",
            dark: false,
            background: 0xFBF1C7,
            panel: 0xEBDBB2,
            surface: 0xE0D1AB,
            text: 0x3C3836,
            accent: 0x076678,
            success: 0x504F00,
            warning: 0x644601,
            error: 0x971710,
        },
        foreground: 0x3C3836,
        cursor: 0x3C3836,
        ansi: [
            [
                0xFBF1C7, 0xCC241D, 0x98971A, 0xD79921, 0x458588, 0xB16286, 0x689D6A, 0x7C6F64,
            ],
            [
                0x928374, 0x9D0006, 0x79740E, 0xB57614, 0x076678, 0x8F3F71, 0x427B58, 0x3C3836,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Horizon Dark",
            dark: true,
            background: 0x1C1E26,
            panel: 0x232530,
            surface: 0x2D2F3A,
            text: 0xCBCED0,
            accent: 0x26BBD9,
            success: 0x29D398,
            warning: 0xFAB795,
            error: 0xFC94AA,
        },
        foreground: 0xCBCED0,
        cursor: 0xF9CEC3,
        ansi: [
            [
                0x16161C, 0xE95678, 0x29D398, 0xFAB795, 0x26BBD9, 0xEE64AC, 0x59E3E3, 0xD5D8DA,
            ],
            [
                0x5B5858, 0xEC6A88, 0x3FDAA4, 0xFBC3A7, 0x3FC4DE, 0xF075B5, 0x6BE6E6, 0xD5D8DA,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Kanagawa Wave",
            dark: true,
            background: 0x1F1F28,
            panel: 0x2A2A37,
            surface: 0x35343F,
            text: 0xDCD7BA,
            accent: 0x7E9CD8,
            success: 0xADC1A5,
            warning: 0xD1B78C,
            error: 0xEAAAAB,
        },
        foreground: 0xDCD7BA,
        cursor: 0xC8C093,
        ansi: [
            [
                0x090618, 0xC34043, 0x76946A, 0xC0A36E, 0x7E9CD8, 0x957FB8, 0x6A9589, 0xC8C093,
            ],
            [
                0x727169, 0xE82424, 0x98BB6C, 0xE6C384, 0x7FB4CA, 0x938AA9, 0x7AA89F, 0xDCD7BA,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Material Ocean",
            dark: true,
            background: 0x0F111A,
            panel: 0x191B24,
            surface: 0x242631,
            text: 0xC8D3F5,
            accent: 0x82AAFF,
            success: 0xBFE38A,
            warning: 0xFFC777,
            error: 0xFF7B85,
        },
        foreground: 0xC8D3F5,
        cursor: 0x82AAFF,
        ansi: [
            [
                0x1B1D2B, 0xFF757F, 0xC3E88D, 0xFFC777, 0x82AAFF, 0xC099FF, 0x86E1FC, 0x828BB8,
            ],
            [
                0x444A73, 0xFF8B92, 0xDDFFA7, 0xFFD8AB, 0x9AB8FF, 0xCAABFF, 0xB2EBFF, 0xC8D3F5,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Monokai",
            dark: true,
            background: 0x272822,
            panel: 0x3A3B34,
            surface: 0x45463F,
            text: 0xF8F8F2,
            accent: 0x66D9EF,
            success: 0xA6E22E,
            warning: 0xF8C781,
            error: 0xFFBDD8,
        },
        foreground: 0xF8F8F2,
        cursor: 0xF8F8F2,
        ansi: [
            [
                0x272822, 0xF92672, 0xA6E22E, 0xF4BF75, 0x66D9EF, 0xAE81FF, 0xA1EFE4, 0xF8F8F2,
            ],
            [
                0x75715E, 0xF92672, 0xA6E22E, 0xF4BF75, 0x66D9EF, 0xAE81FF, 0xA1EFE4, 0xF9F8F5,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Moonfly",
            dark: true,
            background: 0x080808,
            panel: 0x121121,
            surface: 0x1C1B2B,
            text: 0xBDBBC0,
            accent: 0x80A0FF,
            success: 0x8CC85F,
            warning: 0xE3C78A,
            error: 0xFF6868,
        },
        foreground: 0xBDBBC0,
        cursor: 0x9E9ECB,
        ansi: [
            [
                0x323437, 0xFF5454, 0x8CC85F, 0xE3C78A, 0x80A0FF, 0xCF87E8, 0x79DAC8, 0xC6C6C6,
            ],
            [
                0x949494, 0xFF5189, 0x36C692, 0xBFBF97, 0x74B2FF, 0xAE81FF, 0x85DC85, 0xE4E4E4,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Night Owl",
            dark: true,
            background: 0x011627,
            panel: 0x0B253A,
            surface: 0x173045,
            text: 0xD6DEEB,
            accent: 0x82AAFF,
            success: 0x22DA6E,
            warning: 0xC3E277,
            error: 0xFF8C8A,
        },
        foreground: 0xD6DEEB,
        cursor: 0x80A4C2,
        ansi: [
            [
                0x011627, 0xEF5350, 0x22DA6E, 0xC5E478, 0x82AAFF, 0xC792EA, 0x21C7A8, 0xFFFFFF,
            ],
            [
                0x575656, 0xEF5350, 0x22DA6E, 0xFFEB95, 0x82AAFF, 0xC792EA, 0x7FDBCA, 0xFFFFFF,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Nord",
            dark: true,
            background: 0x2E3440,
            panel: 0x22262F,
            surface: 0x2E323B,
            text: 0xE2E8F3,
            accent: 0x88C0D0,
            success: 0xB9D1A7,
            warning: 0xEDCE91,
            error: 0xE3B0B5,
        },
        foreground: 0xD8DEE9,
        cursor: 0xD8DEE9,
        ansi: [
            [
                0x3B4252, 0xBF616A, 0xA3BE8C, 0xEBCB8B, 0x81A1C1, 0xB48EAD, 0x88C0D0, 0xE5E9F0,
            ],
            [
                0x4C566A, 0xBF616A, 0xA3BE8C, 0xEBCB8B, 0x81A1C1, 0xB48EAD, 0x8FBCBB, 0xECEFF4,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "One Dark Pro",
            dark: true,
            background: 0x282C34,
            panel: 0x2F343F,
            surface: 0x363C47,
            text: 0xABB2BF,
            accent: 0x61AFEF,
            success: 0xAFD39A,
            warning: 0xE7C481,
            error: 0xFDB6BC,
        },
        foreground: 0xABB2BF,
        cursor: 0xABB2BF,
        ansi: [
            [
                0x282C34, 0xE06C75, 0x98C379, 0xE5C07B, 0x61AFEF, 0xC678DD, 0x56B6C2, 0xDCDFE4,
            ],
            [
                0x5C6370, 0xE06C75, 0x98C379, 0xE5C07B, 0x61AFEF, 0xC678DD, 0x56B6C2, 0xFFFFFF,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Oxocarbon Dark",
            dark: true,
            background: 0x161616,
            panel: 0x222222,
            surface: 0x2D2D2E,
            text: 0xDDE1E6,
            accent: 0x78A9FF,
            success: 0x4EC46F,
            warning: 0xEBD671,
            error: 0xFD86B6,
        },
        foreground: 0xDDE1E6,
        cursor: 0x78A9FF,
        ansi: [
            [
                0x161616, 0xEE5396, 0x42BE65, 0xFFE97B, 0x78A9FF, 0xBE95FF, 0x33B1FF, 0xF2F4F8,
            ],
            [
                0x525252, 0xFF7EB6, 0x42BE65, 0xFFE97B, 0x78A9FF, 0xBE95FF, 0x82CFFF, 0xFFFFFF,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Palenight",
            dark: true,
            background: 0x292D3E,
            panel: 0x1F222F,
            surface: 0x282B39,
            text: 0xBAC0D7,
            accent: 0xC792EA,
            success: 0xBFE38A,
            warning: 0xFFCB6B,
            error: 0xFF9DA2,
        },
        foreground: 0xA6ACCD,
        cursor: 0xFFCC00,
        ansi: [
            [
                0x292D3E, 0xF07178, 0xC3E88D, 0xFFCB6B, 0x82AAFF, 0xC792EA, 0x89DDFF, 0xD0D0D0,
            ],
            [
                0x434758, 0xFF8B92, 0xDDFFA7, 0xFFE585, 0x9AB8FF, 0xD6ACFF, 0xA3F7FF, 0xFFFFFF,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Pink Light",
            dark: false,
            background: 0xFFE4EC,
            panel: 0xFFD0DD,
            surface: 0xF4C5D4,
            text: 0x4A2040,
            accent: 0xCC307E,
            success: 0x085932,
            warning: 0x724000,
            error: 0x91222C,
        },
        foreground: 0x4A2040,
        cursor: 0xD63384,
        ansi: [
            [
                0x4A2040, 0xD63384, 0x198754, 0xCC7A00, 0x0D6EFD, 0x8B5CF6, 0x0DCAF0, 0x6C757D,
            ],
            [
                0x5C3D52, 0xE83E8C, 0x20C997, 0xFFC107, 0x6EA8FE, 0xA78BFA, 0x6EDFF6, 0x495057,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Rosé Pine",
            dark: true,
            background: 0x191724,
            panel: 0x1F1D2E,
            surface: 0x2B293A,
            text: 0xE0DEF4,
            accent: 0xC4A7E7,
            success: 0x9CCFD8,
            warning: 0xF6C177,
            error: 0xF58DA9,
        },
        foreground: 0xE0DEF4,
        cursor: 0xEBBCBA,
        ansi: [
            [
                0x26233A, 0xEB6F92, 0x9CCFD8, 0xF6C177, 0x31748F, 0xC4A7E7, 0xEBBCBA, 0xE0DEF4,
            ],
            [
                0x6E6A86, 0xEB6F92, 0x9CCFD8, 0xF6C177, 0x31748F, 0xC4A7E7, 0xEBBCBA, 0xE0DEF4,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Solarized Dark",
            dark: true,
            background: 0x002B36,
            panel: 0x022E3A,
            surface: 0x0A3440,
            text: 0x899A9C,
            accent: 0x3091D4,
            success: 0xB3C058,
            warning: 0xD5B75C,
            error: 0xFC9F9E,
        },
        foreground: 0x839496,
        cursor: 0x839496,
        ansi: [
            [
                0x073642, 0xDC322F, 0x859900, 0xB58900, 0x268BD2, 0xD33682, 0x2AA198, 0xEEE8D5,
            ],
            [
                0x002B36, 0xCB4B16, 0x586E75, 0x657B83, 0x839496, 0x6C71C4, 0x93A1A1, 0xFDF6E3,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Solarized Light",
            dark: false,
            background: 0xFDF6E3,
            panel: 0xF1EBD8,
            surface: 0xE8E3D2,
            text: 0x56666E,
            accent: 0x2079B8,
            success: 0x505C00,
            warning: 0x6E5200,
            error: 0xA42522,
        },
        foreground: 0x657B83,
        cursor: 0x657B83,
        ansi: [
            [
                0x073642, 0xDC322F, 0x859900, 0xB58900, 0x268BD2, 0xD33682, 0x2AA198, 0xEEE8D5,
            ],
            [
                0x002B36, 0xCB4B16, 0x586E75, 0x657B83, 0x839496, 0x6C71C4, 0x93A1A1, 0xFDF6E3,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "Tokyo Night",
            dark: true,
            background: 0x1A1B26,
            panel: 0x1F2335,
            surface: 0x292D41,
            text: 0xC0CAF5,
            accent: 0x7AA2F7,
            success: 0x9ECE6A,
            warning: 0xE0AF68,
            error: 0xFF91A5,
        },
        foreground: 0xC0CAF5,
        cursor: 0xC0CAF5,
        ansi: [
            [
                0x15161E, 0xF7768E, 0x9ECE6A, 0xE0AF68, 0x7AA2F7, 0xBB9AF7, 0x7DCFFF, 0xA9B1D6,
            ],
            [
                0x414868, 0xF7768E, 0x9ECE6A, 0xE0AF68, 0x7AA2F7, 0xBB9AF7, 0x7DCFFF, 0xC0CAF5,
            ],
        ],
    },
    Ported {
        palette: Palette {
            name: "VS Code Dark+",
            dark: true,
            background: 0x1E1E1E,
            panel: 0x252526,
            surface: 0x303030,
            text: 0xD4D4D4,
            accent: 0x3B8EEA,
            success: 0x30CA8E,
            warning: 0xDEDE10,
            error: 0xEC9D9D,
        },
        foreground: 0xD4D4D4,
        cursor: 0xAEAFAD,
        ansi: [
            [
                0x000000, 0xCD3131, 0x0DBC79, 0xE5E510, 0x2472C8, 0xBC3FBC, 0x11A8CD, 0xE5E5E5,
            ],
            [
                0x666666, 0xF14C4C, 0x23D18B, 0xF5F543, 0x3B8EEA, 0xD670D6, 0x29B8DB, 0xE5E5E5,
            ],
        ],
    },
];
