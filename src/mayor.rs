//! Keyboard-accessible viewport for the upstream open-source city simulation.
use crossterm::event::KeyCode;
use image::{Rgb, RgbImage};
use std::{
    ffi::{CString, c_char, c_void},
    fs,
    io::{self, Read},
    os::{fd::FromRawFd, unix::ffi::OsStrExt},
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub fn paths() -> io::Result<(PathBuf, PathBuf)> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|v| PathBuf::from(v).join(".local/share")))
        .ok_or_else(|| io::Error::other("No data directory"))?;
    let state = base.join("audrune/mayor");
    let exe = std::env::current_exe()?;
    let bin = exe
        .parent()
        .ok_or_else(|| io::Error::other("No executable directory"))?;
    let mut candidates = vec![bin.join("assets/mayor")];
    if let Some(prefix) = bin.parent() {
        candidates.push(prefix.join("share/audrune/mayor"));
        if prefix.file_name().is_some_and(|v| v == "target") {
            if let Some(project) = prefix.parent() {
                candidates.push(project.join("assets/mayor"));
            }
        }
    }
    let assets = candidates
        .into_iter()
        .find(|p| p.join("mayor_core.so").is_file() && p.join("tiles.png").is_file())
        .ok_or_else(|| {
            io::Error::other("Mayor resources missing. Reinstall the complete Audrune package.")
        })?;
    fs::create_dir_all(&state)?;
    Ok((assets.canonicalize()?, state.canonicalize()?))
}
pub fn command(key: KeyCode) -> Option<u8> {
    Some(match key {
        KeyCode::Left => b'h',
        KeyCode::Right => b'l',
        KeyCode::Up => b'k',
        KeyCode::Down => b'j',
        KeyCode::Enter | KeyCode::Char(' ') => b' ',
        KeyCode::Esc => 27,
        KeyCode::Char(c)
            if c.is_ascii() && "123rwbpcnfo[]svztym".contains(c.to_ascii_lowercase()) =>
        {
            c.to_ascii_lowercase() as u8
        }
        _ => return None,
    })
}
const TOOLS: [(i32, &str); 19] = [
    (0, "RESIDENTIAL"),
    (1, "COMMERCIAL"),
    (2, "INDUSTRIAL"),
    (9, "ROAD"),
    (6, "POWER LINE"),
    (13, "COAL PLANT"),
    (14, "NUCLEAR PLANT"),
    (3, "FIRE STATION"),
    (4, "POLICE"),
    (11, "PARK"),
    (7, "BULLDOZER"),
    (8, "RAIL"),
    (10, "STADIUM"),
    (12, "SEAPORT"),
    (15, "AIRPORT"),
    (16, "NETWORK"),
    (17, "WATER"),
    (18, "LAND"),
    (19, "FOREST"),
];
const W: u32 = 320;
const H: u32 = 284;
const TOP: u32 = 20;
const MAP_H: u32 = 256;
// Original compact 5x7 bitmap lettering for the independent terminal HUD.
fn glyph(c: char) -> [u8; 7] {
    match c {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 18, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 19, 17, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 21, 10],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 16, 30, 1, 1, 30],
        '6' => [14, 16, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        '$' => [4, 15, 20, 14, 5, 30, 4],
        '%' => [25, 25, 2, 4, 8, 19, 19],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '+' => [0, 4, 4, 31, 4, 4, 0],
        ':' => [0, 4, 4, 0, 4, 4, 0],
        '>' => [16, 8, 4, 2, 4, 8, 16],
        '/' => [1, 2, 2, 4, 8, 8, 16],
        '.' => [0, 0, 0, 0, 0, 4, 4],
        _ => [0; 7],
    }
}
fn label(frame: &mut RgbImage, x: u32, y: u32, text: &str, color: Rgb<u8>) {
    for (i, c) in text.chars().enumerate() {
        for (row, mask) in glyph(c.to_ascii_uppercase()).into_iter().enumerate() {
            for col in 0..5 {
                let px = x + i as u32 * 6 + col;
                let py = y + row as u32;
                if px < frame.width() && py < frame.height() && mask & (1 << (4 - col)) != 0 {
                    frame.put_pixel(px, py, color);
                }
            }
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Map,
    Hall(usize),
    Budget(usize),
    Report,
    Tools(usize),
}

fn move_selection(index: usize, key: u8, count: usize) -> usize {
    match key {
        b'k' => (index + count - 1) % count,
        b'j' => (index + 1) % count,
        _ => index,
    }
}

fn fill(frame: &mut RgbImage, x: u32, y: u32, w: u32, h: u32, color: Rgb<u8>) {
    for row in y..(y + h).min(frame.height()) {
        for col in x..(x + w).min(frame.width()) {
            frame.put_pixel(col, row, color);
        }
    }
}

fn draw_menu(frame: &mut RgbImage, menu: Menu, stats: &[i32; 8], budget: &[i32; 10], report: &[i32; 8], tool: usize) {
    if menu == Menu::Map { return; }
    let pale = Rgb([220, 236, 241]);
    let mint = Rgb([104, 242, 190]);
    let gold = Rgb([255, 220, 80]);
    let muted = Rgb([143, 164, 180]);
    fill(frame, 5, 24, W-10, MAP_H-8, mint);
    fill(frame, 6, 25, W-12, MAP_H-10, Rgb([18, 25, 32]));
    let title = match menu {
        Menu::Hall(_) => "CITY HALL",
        Menu::Budget(_) => "CITY HALL / BUDGET",
        Menu::Report => "CITY HALL / CITY REPORT",
        Menu::Tools(_) => "CITY HALL / BUILD TOOLS",
        Menu::Map => unreachable!(),
    };
    label(frame, 12, 32, title, mint);
    label(frame, 12, 44, "SIMULATION PAUSED", muted);
    match menu {
        Menu::Hall(selected) => {
            for (i, (name, detail)) in [
                ("BUDGET", "TAX RATE AND SERVICE FUNDING"),
                ("CITY REPORT", "APPROVAL, CRIME, TRAFFIC, POWER"),
                ("BUILD TOOLS", "CHOOSE FROM ALL 19 TOOLS"),
            ].iter().enumerate() {
                let y = 68 + i as u32 * 48;
                if selected == i { fill(frame, 10, y-5, W-20, 38, Rgb([38, 56, 61])); }
                label(frame, 14, y, &format!("{} {}", if i == selected { ">" } else { " " }, name), if i == selected { gold } else { pale });
                label(frame, 26, y+14, detail, muted);
            }
            label(frame, 12, 255, "UP/DOWN SELECT  ENTER OPEN  M BACK", mint);
        }
        Menu::Budget(selected) => {
            label(frame, 12, 61, &format!("TREASURY: ${}", stats[0]), pale);
            label(frame, 12, 73, "SERVICE      RATE     PLANNED COST", muted);
            let service = ["TAX RATE", "ROADS/RAIL", "FIRE", "POLICE"];
            let mut projected = 0i64;
            for i in 0..4 {
                let y = 89 + i as u32 * 22;
                if selected == i { fill(frame, 10, y-4, W-20, 16, Rgb([38, 56, 61])); }
                let value = if i == 0 { stats[4] } else { budget[i+3] };
                let color = if selected == i { gold } else { pale };
                label(frame, 12, y, if selected == i { ">" } else { " " }, color);
                label(frame, 24, y, service[i], color);
                label(frame, 103, y, &format!("{value}%"), color);
                if i > 0 {
                    let cost = i64::from(budget[i]) * i64::from(value) / 100;
                    projected += cost;
                    label(frame, 156, y, &format!("${cost}"), color);
                }
            }
            let spent = budget[7..10].iter().map(|&v| i64::from(v)).sum::<i64>();
            label(frame, 12, 186, &format!("LAST TAX RECEIPTS: ${}", budget[0]), pale);
            label(frame, 12, 198, &format!("PLANNED SERVICE COST: ${projected}"), pale);
            label(frame, 12, 210, &format!("LAST SERVICE SPEND: ${spent}"), pale);
            label(frame, 12, 225, "COSTS USE LAST ANNUAL ASSESSMENT", muted);
            label(frame, 12, 237, "CHANGES APPLY AT ANNUAL COLLECTION", muted);
            label(frame, 12, 255, "UP/DOWN ROW  LEFT/RIGHT EDIT  ESC BACK", mint);
        }
        Menu::Report => {
            for (i, (name, value)) in [
                ("POPULATION", stats[1].to_string()),
                ("MAYOR APPROVAL", format!("{}%", report[1])),
                ("CITY SCORE", format!("{}/1000", report[0])),
                ("CRIME INDEX", report[2].to_string()),
                ("POLLUTION INDEX", report[3].to_string()),
                ("TRAFFIC INDEX", report[4].to_string()),
                ("LAND VALUE INDEX", report[5].to_string()),
                ("POWERED ZONES", report[6].to_string()),
                ("UNPOWERED ZONES", report[7].to_string()),
            ].iter().enumerate() {
                let y = 65 + i as u32 * 19;
                label(frame, 12, y, name, muted);
                label(frame, 162, y, value, pale);
            }
            label(frame, 12, 255, "ESC BACK  M RETURN TO CITY", mint);
        }
        Menu::Tools(selected) => {
            for (i, (_, name)) in TOOLS.iter().enumerate() {
                let col = if i < 10 { 0 } else { 1 };
                let x = 12 + col * 155;
                let y = 65 + (i % 10) as u32 * 17;
                let color = if i == selected { gold } else if i == tool { mint } else { pale };
                if i == selected { fill(frame, x-2, y-3, 148, 13, Rgb([38, 56, 61])); }
                label(frame, x, y, &format!("{} {}", if i == selected { ">" } else { " " }, name), color);
            }
            label(frame, 12, 255, "UP/DOWN SELECT  ENTER EQUIP  ESC BACK", mint);
        }
        Menu::Map => {}
    }
}

pub fn worker() -> io::Result<()> {
    let (assets, state) = paths()?;
    let sheet = image::open(assets.join("tiles.png"))
        .map_err(io::Error::other)?
        .to_rgb8();
    if sheet.width() != 256 || sheet.height() != 960 {
        return Err(io::Error::other("Invalid city tile atlas"));
    }
    let save = state.join("city.cty");
    let temp = state.join("city.cty.tmp");
    let cpath =
        |p: &std::path::Path| CString::new(p.as_os_str().as_bytes()).map_err(io::Error::other);
    let save_c = cpath(&save)?;
    let temp_c = cpath(&temp)?;
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i32;
    let mut out = unsafe {
        let fd = libc::dup(libc::STDOUT_FILENO);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let file = fs::File::from_raw_fd(fd);
        if libc::dup2(libc::STDERR_FILENO, libc::STDOUT_FILENO) < 0 {
            return Err(io::Error::last_os_error());
        }
        file
    };
    let (tx, rx) = mpsc::sync_channel(64);
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        let mut byte = [0];
        while input.read_exact(&mut byte).is_ok() {
            if tx.send(byte[0]).is_err() {
                break;
            }
        }
    });
    unsafe {
        let lib =
            libloading::Library::new(assets.join("mayor_core.so")).map_err(io::Error::other)?;
        macro_rules! sym {
            ($n:literal,$t:ty) => {
                *lib.get::<$t>(concat!($n, "\0").as_bytes())
                    .map_err(io::Error::other)?
            };
        }
        let create = sym!(
            "mayor_create",
            unsafe extern "C" fn(*const c_char, i32) -> *mut c_void
        );
        let destroy = sym!("mayor_destroy", unsafe extern "C" fn(*mut c_void));
        let tile = sym!(
            "mayor_tile",
            unsafe extern "C" fn(*mut c_void, i32, i32) -> i32
        );
        let build = sym!(
            "mayor_build",
            unsafe extern "C" fn(*mut c_void, i32, i32, i32) -> i32
        );
        let step = sym!("mayor_step", unsafe extern "C" fn(*mut c_void, i32));
        let stats = sym!("mayor_stats", unsafe extern "C" fn(*mut c_void, *mut i32));
        let tax = sym!("mayor_tax", unsafe extern "C" fn(*mut c_void, i32));
        let budget_stats = sym!("mayor_budget", unsafe extern "C" fn(*mut c_void, *mut i32));
        let funding = sym!("mayor_funding", unsafe extern "C" fn(*mut c_void, i32, i32));
        let report_stats = sym!("mayor_report", unsafe extern "C" fn(*mut c_void, *mut i32));

        let save_fn = sym!(
            "mayor_save",
            unsafe extern "C" fn(*mut c_void, *const c_char) -> i32
        );
        let city = create(save_c.as_ptr(), seed);
        if city.is_null() {
            return Err(io::Error::other("Unable to initialize city"));
        }
        // The upstream .cty loader resets/misreads service funding on some
        // platforms. Keep the three percentages with the city in a small
        // sidecar, leaving the native city file and tax serialization intact.
        let budget_file = state.join("budget.txt");
        let budget_temp = state.join("budget.txt.tmp");
        let preferences = fs::read_to_string(&budget_file).ok().and_then(|text| {
            let values = text.split_whitespace().map(str::parse::<i32>).collect::<Result<Vec<_>, _>>().ok()?;
            (values.len() == 3 && values.iter().all(|n| (0..=100).contains(n))).then(|| [values[0], values[1], values[2]])
        }).unwrap_or([100; 3]);
        let mut initial_budget = [0; 10];
        budget_stats(city, initial_budget.as_mut_ptr());
        for (i, &percentage) in preferences.iter().enumerate() {
            funding(city, i as i32, percentage - initial_budget[i+4]);
        }
        let persist = || -> io::Result<()> {
            if save_fn(city, temp_c.as_ptr()) == 0 {
                return Err(io::Error::other("City save failed"));
            }
            let mut budget = [0; 10];
            budget_stats(city, budget.as_mut_ptr());
            fs::write(&budget_temp, format!("{} {} {}\n", budget[4], budget[5], budget[6]))?;
            fs::rename(&temp, &save)?;
            fs::rename(&budget_temp, &budget_file)
        };
        // Begin on a buildable patch near the middle rather than in the river.
        let (mut x, mut y) = (60i32, 50i32);
        let mut best = i32::MAX;
        for ty in 4i32..96 {
            for tx in 4i32..116 {
                let distance = (tx - 60).abs() + (ty - 50).abs();
                if distance < best
                    && (-3..=3).all(|dy| (-3..=3).all(|dx| tile(city, tx + dx, ty + dy) == 0))
                {
                    best = distance;
                    x = tx;
                    y = ty;
                }
            }
        }
        let mut selected = 3usize;
        let mut menu = Menu::Map;
        let mut speed = 1usize;
        let mut zoom = false;
        let mut message = "ARROWS MOVE / SPACE BUILD / M MENU";
        let mut next_tick = Instant::now();
        let mut dirty = true;
        let mut running = true;
        while running {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(k) => {
                    if k == b'm' {
                        menu = if menu == Menu::Map { Menu::Hall(0) } else { Menu::Map };
                    } else if menu != Menu::Map {
                        menu = match menu {
                            Menu::Hall(i) => match k {
                                27 => Menu::Map,
                                b' ' => [Menu::Budget(0), Menu::Report, Menu::Tools(selected)][i],
                                _ => Menu::Hall(move_selection(i, k, 3)),
                            },
                            Menu::Budget(i) => match k {
                                27 | b' ' => Menu::Hall(0),
                                b'h' | b'l' => {
                                    let delta = if k == b'h' { -1 } else { 1 };
                                    if i == 0 { tax(city, delta); } else { funding(city, (i-1) as i32, delta * 5); }
                                    Menu::Budget(i)
                                }
                                _ => Menu::Budget(move_selection(i, k, 4)),
                            },
                            Menu::Report => if matches!(k, 27 | b' ') { Menu::Hall(1) } else { Menu::Report },
                            Menu::Tools(i) => match k {
                                27 => Menu::Hall(2),
                                b' ' => { selected = i; message = "TOOL SELECTED"; Menu::Map },
                                _ => Menu::Tools(move_selection(i, k, TOOLS.len())),
                            },
                            Menu::Map => Menu::Map,
                        };
                    } else {
                    match k {
                        b'h' => x = (x - 1).max(0),
                        b'l' => x = (x + 1).min(119),
                        b'k' => y = (y - 1).max(0),
                        b'j' => y = (y + 1).min(99),
                        b'1' => selected = 0,
                        b'2' => selected = 1,
                        b'3' => selected = 2,
                        b'r' => selected = 3,
                        b'w' => selected = 4,
                        b'c' => selected = 5,
                        b'n' => selected = 6,
                        b'f' => selected = 7,
                        b'o' => selected = 8,
                        b'p' => selected = 9,
                        b'b' => selected = 10,
                        b'[' => selected = (selected + TOOLS.len() - 1) % TOOLS.len(),
                        b']' => selected = (selected + 1) % TOOLS.len(),
                        b' ' => {
                            message = match build(city, TOOLS[selected].0, x, y) {
                                1 => "BUILT",
                                -2 => "NOT ENOUGH FUNDS",
                                -1 => "CLEAR AREA FIRST",
                                _ => "CANNOT BUILD HERE",
                            };
                        }
                        b'v' => speed = (speed + 1) % 4,
                        b'z' => zoom = !zoom,
                        b't' => tax(city, -1),
                        b'y' => tax(city, 1),
                        b's' => {
                            message = if persist().is_ok() {
                                "CITY SAVED"
                            } else {
                                "SAVE FAILED"
                            }
                        }
                        _ => {}
                    }
                    }
                    dirty = true;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    running = false;
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if Instant::now() >= next_tick {
                if speed > 0 && menu == Menu::Map {
                    step(city, [0, 1, 4, 12][speed]);
                    dirty = true;
                }
                next_tick = Instant::now() + Duration::from_millis(180);
            }
            if !dirty {
                continue;
            }
            dirty = false;
            let mut frame = RgbImage::from_pixel(W, H, Rgb([18, 25, 32]));
            let size = if zoom { 8 } else { 16 };
            let cols = (W / size) as i32;
            let rows = (MAP_H / size) as i32;
            let ox = (x - cols / 2).clamp(0, 120 - cols);
            let oy = (y - rows / 2).clamp(0, 100 - rows);
            for row in 0..rows {
                for col in 0..cols {
                    let index = tile(city, ox + col, oy + row).clamp(0, 959) as u32;
                    let sx = (index % 16) * 16;
                    let sy = (index / 16) * 16;
                    for dy in 0..size {
                        for dx in 0..size {
                            let pixel = *sheet.get_pixel(sx + dx * 16 / size, sy + dy * 16 / size);
                            frame.put_pixel(
                                col as u32 * size + dx,
                                TOP + row as u32 * size + dy,
                                pixel,
                            );
                        }
                    }
                }
            }
            let cx = (x - ox) as u32 * size;
            let cy = TOP + (y - oy) as u32 * size;
            for d in 0..size {
                for (px, py) in [
                    (cx + d, cy),
                    (cx + d, cy + size - 1),
                    (cx, cy + d),
                    (cx + size - 1, cy + d),
                ] {
                    frame.put_pixel(px, py, Rgb([255, 220, 80]));
                }
            }
            let mut v = [0i32; 8];
            stats(city, v.as_mut_ptr());
            let pale = Rgb([220, 236, 241]);
            let mint = Rgb([104, 242, 190]);
            label(
                &mut frame,
                3,
                2,
                &format!(
                    "${}  POP {}  {}/{} TAX {}%",
                    v[0],
                    v[1],
                    v[3] + 1,
                    v[2],
                    v[4]
                ),
                pale,
            );
            label(
                &mut frame,
                3,
                11,
                &format!(
                    "{}  R:{} C:{} I:{}  {}",
                    TOOLS[selected].1,
                    v[5],
                    v[6],
                    v[7],
                    ["PAUSE", "1X", "2X", "3X"][speed]
                ),
                mint,
            );
            if menu != Menu::Map {
                let mut budget = [0; 10];
                let mut report = [0; 8];
                budget_stats(city, budget.as_mut_ptr());
                report_stats(city, report.as_mut_ptr());
                draw_menu(&mut frame, menu, &v, &budget, &report, selected);
            }
            label(&mut frame, 3, 277, if menu == Menu::Map { message } else { "CITY HALL / M RETURN TO MAP" }, pale);
            if crate::freedoom::write_frame(&mut out, &frame).is_err() {
                break;
            }
        }
        let result = persist();
        destroy(city);
        result
    }
}
