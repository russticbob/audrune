use ratatui::style::Color;
use std::{fs, io};
#[derive(Clone, Copy)]
pub struct Theme {
    pub name: &'static str,
    pub accent: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub gauge: Color,
}
pub const THEMES: &[Theme] = &[
    Theme {
        name: "Audrune",
        accent: Color::Rgb(239, 35, 60),
        border: Color::Rgb(163, 13, 37),
        text: Color::Rgb(255, 255, 255),
        muted: Color::Rgb(170, 170, 175),
        gauge: Color::Rgb(23, 23, 25),
    },
    Theme {
        name: "GOSTARS",
        // Victory Green is the primary frame color, with a brighter tint
        // for highlighted text so it stays readable against true black.
        accent: Color::Rgb(76, 190, 139),
        border: Color::Rgb(0, 104, 71),
        text: Color::Rgb(255, 255, 255),
        muted: Color::Rgb(190, 190, 190),
        gauge: Color::Rgb(0, 50, 34),
    },
    Theme {
        name: "Tokyo Night",
        accent: Color::Rgb(125, 207, 255),
        border: Color::Rgb(187, 154, 247),
        text: Color::Rgb(192, 202, 245),
        muted: Color::Rgb(86, 95, 137),
        gauge: Color::Rgb(41, 46, 66),
    },
    Theme {
        name: "Tokyo Afterglow",
        accent: Color::Rgb(168, 197, 216),
        border: Color::Rgb(221, 168, 181),
        text: Color::Rgb(244, 232, 213),
        muted: Color::Rgb(185, 173, 211),
        gauge: Color::Rgb(56, 51, 66),
    },
    Theme {
        name: "Crimson Noir",
        accent: Color::Rgb(255, 36, 62),
        border: Color::Rgb(255, 255, 255),
        text: Color::Rgb(255, 255, 255),
        muted: Color::Rgb(136, 136, 136),
        gauge: Color::Rgb(40, 40, 40),
    },
    Theme {
        name: "Nebula",
        accent: Color::Rgb(125, 207, 255),
        border: Color::Rgb(255, 121, 198),
        text: Color::Rgb(229, 217, 255),
        muted: Color::Rgb(187, 154, 247),
        gauge: Color::Rgb(53, 37, 74),
    },
    Theme {
        name: "Catppuccin Mocha",
        accent: Color::Rgb(137, 180, 250),
        border: Color::Rgb(203, 166, 247),
        text: Color::Rgb(205, 214, 244),
        muted: Color::Rgb(147, 153, 178),
        gauge: Color::Rgb(49, 50, 68),
    },
    Theme {
        name: "Nord",
        accent: Color::Rgb(136, 192, 208),
        border: Color::Rgb(129, 161, 193),
        text: Color::Rgb(236, 239, 244),
        muted: Color::Rgb(123, 136, 161),
        gauge: Color::Rgb(59, 66, 82),
    },
    Theme {
        name: "Gruvbox",
        accent: Color::Rgb(250, 189, 47),
        border: Color::Rgb(254, 128, 25),
        text: Color::Rgb(235, 219, 178),
        muted: Color::Rgb(146, 131, 116),
        gauge: Color::Rgb(60, 56, 54),
    },
    Theme {
        name: "Dracula",
        accent: Color::Rgb(139, 233, 253),
        border: Color::Rgb(189, 147, 249),
        text: Color::Rgb(248, 248, 242),
        muted: Color::Rgb(146, 149, 176),
        gauge: Color::Rgb(68, 71, 90),
    },
    Theme {
        name: "Glacier",
        accent: Color::Rgb(101, 199, 255),
        border: Color::Rgb(169, 228, 255),
        text: Color::Rgb(255, 255, 255),
        muted: Color::Rgb(100, 139, 166),
        gauge: Color::Rgb(32, 53, 72),
    },
    Theme {
        name: "Amber CRT",
        accent: Color::Rgb(255, 176, 0),
        border: Color::Rgb(232, 155, 53),
        text: Color::Rgb(255, 213, 128),
        muted: Color::Rgb(167, 122, 54),
        gauge: Color::Rgb(56, 38, 13),
    },
    Theme {
        name: "Green Phosphor",
        accent: Color::Rgb(102, 255, 102),
        border: Color::Rgb(50, 205, 50),
        text: Color::Rgb(184, 255, 184),
        muted: Color::Rgb(101, 153, 101),
        gauge: Color::Rgb(21, 53, 21),
    },
    Theme {
        name: "Whimsigoth",
        accent: Color::Rgb(213, 181, 255),
        border: Color::Rgb(200, 164, 93),
        text: Color::Rgb(238, 224, 201),
        muted: Color::Rgb(160, 139, 185),
        gauge: Color::Rgb(56, 43, 80),
    },
    Theme {
        name: "Frutiger Aero",
        accent: Color::Rgb(101, 216, 255),
        border: Color::Rgb(145, 220, 114),
        text: Color::Rgb(234, 255, 255),
        muted: Color::Rgb(131, 174, 188),
        gauge: Color::Rgb(32, 70, 90),
    },
];
pub fn load() -> usize {
    crate::locations::config_path()
        .ok()
        .and_then(|p| fs::read_to_string(p.with_file_name("theme")).ok())
        .and_then(|s| THEMES.iter().position(|t| t.name == s.trim()))
        .unwrap_or(0)
}
pub fn save(index: usize) -> io::Result<()> {
    let path = crate::locations::config_path()?.with_file_name("theme");
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, THEMES[index].name)
}
