//! Fan speeds from hwmon: `/sys/class/hwmon/hwmon*/fan*_input` (RPM), names from `fan*_label`, maxima from
//! `fan*_max`. Every chip that reports fans counts: the board's sensor chip (nct6775, it87, …: only once its driver is
//! loaded) and graphics cards (amdgpu reports one fan). A sensor is a fan or a water cooler's pump (`Kind`): a pump is
//! detected from its label or from the board's header table, and the user can say otherwise (`resolve`).

use super::{Root, text};
use std::path::PathBuf;
use std::sync::Arc;

/// What turns on a header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Fan,
    /// A liquid cooler's pump: it never stops on purpose, so 0 RPM is a fault.
    Pump,
}

impl Kind {
    pub fn to_config(self) -> &'static str {
        match self {
            Kind::Fan => "fan",
            Kind::Pump => "pump",
        }
    }

    pub fn from_config(v: &str) -> Option<Kind> {
        match v.trim() {
            "fan" => Some(Kind::Fan),
            "pump" => Some(Kind::Pump),
            _ => None,
        }
    }
}

/// The kind shown: the user's choice wins over the detected one.
pub fn resolve(detected: Kind, chosen: Option<Kind>) -> Kind {
    chosen.unwrap_or(detected)
}

/// A label that names a pump: USB AIO drivers (nzxt-kraken3, corsair-cpro, aquacomputer) say "Pump speed" and the
/// like, boards print headers as "W_PUMP", "WP", "AIO_PUMP", "CPU_FAN2/WP".
pub fn label_is_pump(label: &str) -> bool {
    let l = label.to_ascii_lowercase();
    l.contains("pump") || l.contains("aio") || l.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == "wp")
}

/// Boards whose pump header is known: (board vendor, board name, chip, fan number). nct6775's fans carry no labels,
/// so the header comes from the board and its `sensors` output: on the owner's ASRock B850M Pro RS WiFi (nct6799)
/// fan1 turns at 5,555-5,844 RPM at 92 % duty, which no fan does: the AIO pump on CPU_FAN2/WP (2026-12-12).
pub const BOARD_PUMPS: &[(&str, &str, &str, Option<u32>)] = &[
    ("ASRock", "B850M Pro RS WiFi", "nct6799", Some(1)),
    ("ASRock", "B850M Pro RS", "nct6799", Some(1)),
];

/// The board's pump header from `table`, if this board, chip and fan are in it.
pub fn board_pump(table: &[(&str, &str, &str, Option<u32>)], board: &Board, chip: &str, fan: u32) -> bool {
    table.iter().any(|(vendor, name, c, n)| {
        board.vendor.eq_ignore_ascii_case(vendor) && board.name.eq_ignore_ascii_case(name) && chip.starts_with(c) && *n == Some(fan)
    })
}

/// `/sys/class/dmi/id/board_vendor` and `board_name` (trimmed; "ASRock" is printed as "ASRock" by DMI).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Board {
    pub vendor: String,
    pub name: String,
}

pub fn read_board(root: &Root) -> Board {
    let read = |f: &str| text::read(&root.sys(&format!("class/dmi/id/{f}"))).map(|s| s.trim().to_string()).unwrap_or_default();
    Board { vendor: read("board_vendor"), name: read("board_name") }
}

/// The detected kind of a sensor: its label first, then the board's table.
pub fn detect(label: Option<&str>, board: &Board, chip: &str, fan: u32) -> Kind {
    if label.is_some_and(label_is_pump) || board_pump(BOARD_PUMPS, board, chip, fan) { Kind::Pump } else { Kind::Fan }
}

/// One fan sensor, found once and read every tick.
#[derive(Debug, Clone, PartialEq)]
pub struct Sensor {
    /// Stable across boots (hwmon numbers are not): the chip's name, its device and the fan's number,
    /// e.g. `amdgpu.0000:03:00.0.fan1`. Renames are saved under it.
    pub key: Arc<str>,
    /// The hwmon directory's name (`hwmon1`), to match a graphics card to its fan.
    pub hwmon: Arc<str>,
    /// `fan*_label`, else "GPU" on a graphics card, else "Fan N".
    pub label: Arc<str>,
    pub gpu: bool,
    /// Detected (label, board table); the user's choice is applied by `resolve`.
    pub kind: Kind,
    input: PathBuf,
    max_file: PathBuf,
    /// A coolant temperature on the same chip (AIO drivers: "Coolant temp", "Liquid temperature"), for a pump.
    coolant: Option<PathBuf>,
}

/// A fan's reading.
#[derive(Debug, Clone, PartialEq)]
pub struct Fan {
    pub key: Arc<str>,
    pub hwmon: Arc<str>,
    pub label: Arc<str>,
    pub gpu: bool,
    pub kind: Kind,
    pub rpm: u32,
    /// `fan*_max` when the chip reports one.
    pub max: Option<u32>,
    /// °C, for a pump whose chip reports its coolant.
    pub coolant_c: Option<f32>,
    /// A board header that has read 0 RPM since Monitor started: nothing plugged in (`mark_empty`).
    pub empty: bool,
}

/// Chips of graphics cards: their fan is the card's, and 0 RPM there means "stopped at low load".
const GPU_CHIPS: [&str; 4] = ["amdgpu", "radeon", "nouveau", "xe"];

/// Every fan sensor, board chips first (by chip, then fan number), graphics cards last.
pub fn find(root: &Root) -> Vec<Sensor> {
    let board = read_board(root);
    let mut out = Vec::new();
    let Ok(dirs) = std::fs::read_dir(root.sys("class/hwmon")) else { return Vec::new() };
    for dir in dirs.flatten() {
        let path = dir.path();
        let hwmon: Arc<str> = dir.file_name().to_string_lossy().into();
        let Some(chip) = text::read(&path.join("name")).map(|n| n.trim().to_string()) else { continue };
        let device = std::fs::canonicalize(path.join("device")).ok().and_then(|d| d.file_name().map(|n| n.to_string_lossy().into_owned()));
        let gpu = GPU_CHIPS.contains(&chip.as_str());
        let Ok(files) = std::fs::read_dir(&path) else { continue };
        let files: Vec<_> = files.flatten().collect();
        let coolant = files.iter().find_map(|f| {
            let name = f.file_name().to_string_lossy().into_owned();
            let n = name.strip_prefix("temp")?.strip_suffix("_label")?;
            let label = text::read(&f.path())?.to_ascii_lowercase();
            (label.contains("coolant") || label.contains("liquid") || label.contains("water")).then(|| path.join(format!("temp{n}_input")))
        });
        for f in &files {
            let name = f.file_name().to_string_lossy().into_owned();
            let Some(n) = name.strip_prefix("fan").and_then(|r| r.strip_suffix("_input")).and_then(|n| n.parse::<u32>().ok()) else {
                continue;
            };
            let own = text::read(&path.join(format!("fan{n}_label"))).map(|l| l.trim().to_string()).filter(|l| !l.is_empty());
            let kind = if gpu { Kind::Fan } else { detect(own.as_deref(), &board, &chip, n) };
            let label = own.unwrap_or_else(|| match (gpu, kind) {
                (true, _) => "GPU".into(),
                (false, Kind::Pump) => "Pump".into(),
                (false, Kind::Fan) => format!("Fan {n}"),
            });
            let key = match &device {
                Some(d) => format!("{chip}.{d}.fan{n}"),
                None => format!("{chip}.fan{n}"),
            };
            out.push((
                (gpu, chip.clone(), device.clone(), n),
                Sensor {
                    key: key.into(),
                    hwmon: hwmon.clone(),
                    label: label.into(),
                    gpu,
                    kind,
                    input: f.path(),
                    max_file: path.join(format!("fan{n}_max")),
                    coolant: (kind == Kind::Pump).then(|| coolant.clone()).flatten(),
                },
            ));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.into_iter().map(|(_, s)| s).collect()
}

/// The fans that report a speed now (a sensor that cannot be read is left out).
pub fn read(sensors: &[Sensor]) -> Vec<Fan> {
    sensors
        .iter()
        .filter_map(|s| {
            let rpm = text::read_num::<u32>(&s.input)?;
            let max = text::read_num::<u32>(&s.max_file).filter(|m| *m > 0);
            let coolant_c = s.coolant.as_deref().and_then(text::read_num::<i64>).map(|m| m as f32 / 1000.0);
            Some(Fan {
                key: s.key.clone(),
                hwmon: s.hwmon.clone(),
                label: s.label.clone(),
                gpu: s.gpu,
                kind: s.kind,
                rpm,
                max,
                coolant_c,
                empty: false,
            })
        })
        .collect()
}

/// Marks empty headers. A board chip lists every header it has, and one with nothing plugged in reads 0 RPM forever:
/// a board fan that has not been seen turning since start is `empty` (`seen` remembers the others; afterwards 0
/// means stopped). The UI hides empty headers unless asked. A graphics card's fan is never empty (cards stop their
/// fans at low load: "Stopped"), nor is a detected pump (one that reads 0 from the start is a fault worth seeing).
pub fn mark_empty(mut fans: Vec<Fan>, seen: &mut std::collections::HashSet<Arc<str>>) -> Vec<Fan> {
    for f in &mut fans {
        if f.rpm > 0 && !seen.contains(&f.key) {
            seen.insert(f.key.clone());
        }
        f.empty = !f.gpu && f.kind == Kind::Fan && !seen.contains(&f.key);
    }
    fans
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixture::Tree;
    use std::collections::HashSet;

    /// The owner's machine today (amdgpu only) plus a board chip with five headers, two of them empty.
    fn tree() -> Tree {
        let t = Tree::new("fans");
        t.file("sys/class/hwmon/hwmon1/name", "amdgpu\n")
            .file("sys/class/hwmon/hwmon1/fan1_input", "0\n")
            .file("sys/class/hwmon/hwmon1/fan1_max", "3600\n")
            .file("sys/class/hwmon/hwmon1/fan1_enable", "1\n")
            .file("sys/class/hwmon/hwmon2/name", "k10temp\n")
            .file("sys/class/hwmon/hwmon2/temp1_input", "50000\n")
            .file("sys/class/hwmon/hwmon9/name", "nct6799\n")
            .file("sys/class/hwmon/hwmon9/fan1_input", "960\n")
            .file("sys/class/hwmon/hwmon9/fan2_input", "1250\n")
            .file("sys/class/hwmon/hwmon9/fan2_label", "CPU_FAN1\n")
            .file("sys/class/hwmon/hwmon9/fan3_input", "0\n")
            .file("sys/class/hwmon/hwmon9/fan4_input", "0\n")
            .file("sys/class/hwmon/hwmon9/fan10_input", "975\n")
            .file("sys/class/hwmon/hwmon9/fan1_min", "0\n");
        t
    }

    #[test]
    fn finds_board_fans_then_the_graphics_card() {
        let t = tree();
        let gpu_dev = t.dir.join("sys/devices/pci0000:00/0000:03:00.0");
        std::fs::create_dir_all(&gpu_dev).unwrap();
        std::os::unix::fs::symlink(&gpu_dev, t.dir.join("sys/class/hwmon/hwmon1/device")).unwrap();
        let s = find(&t.root());
        let keys: Vec<&str> = s.iter().map(|s| &*s.key).collect();
        assert_eq!(
            keys,
            [
                "nct6799.fan1",
                "nct6799.fan2",
                "nct6799.fan3",
                "nct6799.fan4",
                "nct6799.fan10",
                "amdgpu.0000:03:00.0.fan1"
            ],
            "by chip and fan number (10 after 4), the card last; no device link: the chip's name only"
        );
        let labels: Vec<&str> = s.iter().map(|s| &*s.label).collect();
        assert_eq!(labels, ["Fan 1", "CPU_FAN1", "Fan 3", "Fan 4", "Fan 10", "GPU"]);
        assert!(s[5].gpu && !s[0].gpu);
        assert_eq!(&*s[5].hwmon, "hwmon1");

        let fans = read(&s);
        assert_eq!(fans.iter().map(|f| f.rpm).collect::<Vec<_>>(), [960, 1250, 0, 0, 975, 0]);
        assert_eq!(fans[5].max, Some(3600));
        assert_eq!(fans[0].max, None, "nct6775 has no fan*_max");
    }

    #[test]
    fn empty_headers_stay_hidden_until_a_fan_turns() {
        let t = tree();
        let s = find(&t.root());
        let mut seen = HashSet::new();
        let names = |f: &[Fan]| f.iter().filter(|f| !f.empty).map(|f| f.label.to_string()).collect::<Vec<_>>();
        let first = mark_empty(read(&s), &mut seen);
        assert_eq!(names(&first), ["Fan 1", "CPU_FAN1", "Fan 10", "GPU"], "empty headers hidden, the stopped card fan shown");
        // fan 1 stops; fan 3 starts
        t.file("sys/class/hwmon/hwmon9/fan1_input", "0\n").file("sys/class/hwmon/hwmon9/fan3_input", "700\n");
        let second = mark_empty(read(&s), &mut seen);
        assert_eq!(names(&second), ["Fan 1", "CPU_FAN1", "Fan 3", "Fan 10", "GPU"], "a fan seen turning stays when it stops");
        assert_eq!(second[0].rpm, 0);
    }

    #[test]
    fn pump_labels() {
        for l in ["Pump speed", "W_PUMP+", "AIO_PUMP", "CPU_FAN2/WP", "WP", "aio pump", "PUMP"] {
            assert!(label_is_pump(l), "{l}");
        }
        for l in ["CPU_FAN1", "Fan 1", "SYSFAN2", "Chassis 1", "GPU", "SWAP", "WPX"] {
            assert!(!label_is_pump(l), "{l}");
        }
    }

    #[test]
    fn the_board_table_names_a_header_only_when_its_number_is_known() {
        let asrock = Board { vendor: "ASRock".into(), name: "B850M Pro RS".into() };
        let table = [("ASRock", "B850M Pro RS", "nct6799", Some(2)), ("ASUS", "X", "nct6798", Some(5))];
        assert!(board_pump(&table, &asrock, "nct6799", 2));
        assert!(!board_pump(&table, &asrock, "nct6799", 3), "another header");
        assert!(!board_pump(&table, &asrock, "it8689", 2), "another chip");
        assert!(!board_pump(&table, &Board { vendor: "ASRock".into(), name: "B650M".into() }, "nct6799", 2), "another board");
        assert!(board_pump(BOARD_PUMPS, &asrock, "nct6799", 1), "the shipped table: fan1 on the owner's board");
        assert!((2..=7).all(|n| !board_pump(BOARD_PUMPS, &asrock, "nct6799", n)));
        assert_eq!(detect(None, &asrock, "nct6799", 2), Kind::Fan);
        assert_eq!(detect(Some("Pump speed"), &Board::default(), "kraken3", 1), Kind::Pump);
    }

    #[test]
    fn the_users_choice_wins() {
        assert_eq!(resolve(Kind::Fan, None), Kind::Fan);
        assert_eq!(resolve(Kind::Pump, None), Kind::Pump);
        assert_eq!(resolve(Kind::Pump, Some(Kind::Fan)), Kind::Fan, "a detected pump shown as a fan");
        assert_eq!(resolve(Kind::Fan, Some(Kind::Pump)), Kind::Pump);
        assert_eq!(Kind::from_config(" pump "), Some(Kind::Pump));
        assert_eq!(Kind::from_config(Kind::Fan.to_config()), Some(Kind::Fan));
        assert_eq!(Kind::from_config("blower"), None);
    }

    #[test]
    fn an_aio_chip_gives_a_pump_with_its_coolant() {
        let t = Tree::new("aio");
        t.file("sys/class/hwmon/hwmon4/name", "kraken3
")
            .file("sys/class/hwmon/hwmon4/fan1_input", "2100
")
            .file("sys/class/hwmon/hwmon4/fan1_label", "Pump speed
")
            .file("sys/class/hwmon/hwmon4/fan2_input", "0
")
            .file("sys/class/hwmon/hwmon4/fan2_label", "Fan speed
")
            .file("sys/class/hwmon/hwmon4/temp1_input", "31500
")
            .file("sys/class/hwmon/hwmon4/temp1_label", "Coolant temp
");
        let s = find(&t.root());
        assert_eq!(s.iter().map(|s| s.kind).collect::<Vec<_>>(), [Kind::Pump, Kind::Fan]);
        let fans = read(&s);
        assert_eq!(fans[0].coolant_c, Some(31.5));
        assert_eq!(fans[1].coolant_c, None, "the coolant goes with the pump");
        let marked = mark_empty(fans, &mut HashSet::new());
        assert_eq!(marked.iter().map(|f| f.empty).collect::<Vec<_>>(), [false, true], "the AIO fan never turned; the pump shows");
    }

    #[test]
    fn a_pump_without_a_label_is_called_pump() {
        let t = Tree::new("boardpump");
        t.file("sys/class/hwmon/hwmon9/name", "nct6799
")
            .file("sys/class/hwmon/hwmon9/fan2_input", "0
")
            .file("sys/class/hwmon/hwmon9/fan2_label", "AIO_PUMP
");
        let s = find(&t.root());
        assert_eq!((s[0].kind, &*s[0].label), (Kind::Pump, "AIO_PUMP"));
        assert!(!mark_empty(read(&s), &mut HashSet::new())[0].empty, "a pump reading 0 from the start is shown (a fault)");
    }

    /// The owner's PC on 2026-12-12 (board-fans.sh loaded nct6775): nct6799 at hwmon8, no fan6, plus amdgpu.
    #[test]
    fn the_owners_board() {
        let t = Tree::new("owner");
        t.file("sys/class/dmi/id/board_vendor", "ASRock\n")
            .file("sys/class/dmi/id/board_name", "B850M Pro RS WiFi\n")
            .file("sys/class/hwmon/hwmon1/name", "amdgpu\n")
            .file("sys/class/hwmon/hwmon1/fan1_input", "0\n")
            .file("sys/class/hwmon/hwmon1/fan1_max", "3600\n")
            .file("sys/class/hwmon/hwmon8/name", "nct6799\n")
            .file("sys/class/hwmon/hwmon8/fan1_input", "5895\n")
            .file("sys/class/hwmon/hwmon8/fan2_input", "1700\n")
            .file("sys/class/hwmon/hwmon8/fan3_input", "0\n")
            .file("sys/class/hwmon/hwmon8/fan4_input", "897\n")
            .file("sys/class/hwmon/hwmon8/fan5_input", "0\n")
            .file("sys/class/hwmon/hwmon8/fan7_input", "432\n")
            .file("sys/class/hwmon/hwmon8/temp2_label", "CPUTIN\n")
            .file("sys/class/hwmon/hwmon8/temp3_label", "AUXTIN0\n");
        let fans = mark_empty(read(&find(&t.root())), &mut HashSet::new());
        let rows: Vec<(&str, Kind, u32, bool)> = fans.iter().map(|f| (&*f.label, f.kind, f.rpm, f.empty)).collect();
        assert_eq!(
            rows,
            [
                ("Pump", Kind::Pump, 5895, false),
                ("Fan 2", Kind::Fan, 1700, false),
                ("Fan 3", Kind::Fan, 0, true),
                ("Fan 4", Kind::Fan, 897, false),
                ("Fan 5", Kind::Fan, 0, true),
                ("Fan 7", Kind::Fan, 432, false),
                ("GPU", Kind::Fan, 0, false),
            ]
        );
        assert_eq!(fans[0].coolant_c, None, "no coolant sensor on this board");
    }

    #[test]
    fn no_fan_sensors() {
        let t = Tree::new("nofans");
        t.file("sys/class/hwmon/hwmon0/name", "nvme\n").file("sys/class/hwmon/hwmon0/temp1_input", "40000\n");
        assert!(find(&t.root()).is_empty());
        let none = Tree::new("nohwmon");
        assert!(find(&none.root()).is_empty(), "no hwmon class at all");
    }

    #[test]
    fn a_sensor_that_cannot_be_read_is_left_out() {
        let t = tree();
        let s = find(&t.root());
        std::fs::remove_file(t.dir.join("sys/class/hwmon/hwmon9/fan10_input")).unwrap();
        assert_eq!(read(&s).len(), 5);
    }
}
