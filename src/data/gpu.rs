//! Graphics cards through DRM sysfs and their hwmon. A card that reports no
//! load and no memory is left out, so the UI hides it instead of showing zeros.

use super::{Root, text};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    /// `/sys/class/drm/cardN/device`
    pub device: PathBuf,
    pub name: String,
    /// PCI slot, e.g. `0000:03:00.0`, matches `drm-pdev` in fdinfo.
    pub pdev: String,
    hwmon: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Reading {
    pub busy: Option<f32>,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    pub temp_c: Option<f32>,
    pub power_w: Option<f32>,
}

impl Reading {
    pub fn is_useful(&self) -> bool {
        self.busy.is_some() || self.vram_total.is_some()
    }
}

/// Finds the cards once; the name lookup reads pci.ids, which is slow.
pub fn find_cards(root: &Root, pci_ids: &[PathBuf]) -> Vec<Card> {
    let Ok(rd) = std::fs::read_dir(root.sys("class/drm")) else { return Vec::new() };
    let mut names: Vec<String> = rd
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.strip_prefix("card").is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit())))
        .collect();
    names.sort();
    let ids = pci_ids.iter().find_map(|p| text::read(p)).unwrap_or_default();
    let mut cards = Vec::new();
    for n in names {
        let device = root.sys(&format!("class/drm/{n}/device"));
        let vendor = hex(&device.join("vendor"));
        let dev = hex(&device.join("device"));
        let sub_vendor = hex(&device.join("subsystem_vendor"));
        let sub_dev = hex(&device.join("subsystem_device"));
        let Some(vendor) = vendor else { continue };
        let name = text::read(&device.join("product_name"))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| dev.and_then(|d| pci_name(&ids, vendor, d, sub_vendor.zip(sub_dev))))
            .unwrap_or_else(|| vendor_name(vendor).to_string());
        let pdev = std::fs::canonicalize(&device)
            .ok()
            .and_then(|p| p.file_name().map(|f| f.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let hwmon = std::fs::read_dir(device.join("hwmon")).ok().and_then(|mut r| r.next()).and_then(|e| e.ok()).map(|e| e.path());
        cards.push(Card { device, name, pdev, hwmon });
    }
    cards
}

pub fn read(card: &Card) -> Reading {
    let d = &card.device;
    let mut r = Reading {
        busy: text::read_num::<f32>(&d.join("gpu_busy_percent")).map(|p| (p / 100.0).clamp(0.0, 1.0)),
        vram_used: text::read_num(&d.join("mem_info_vram_used")),
        vram_total: text::read_num(&d.join("mem_info_vram_total")).filter(|t: &u64| *t > 0),
        ..Default::default()
    };
    if let Some(h) = &card.hwmon {
        r.temp_c = text::read_num::<i64>(&h.join("temp1_input")).map(|m| m as f32 / 1000.0);
        r.power_w = text::read_num::<u64>(&h.join("power1_average"))
            .or_else(|| text::read_num(&h.join("power1_input")))
            .map(|uw| uw as f32 / 1e6);
    }
    r
}

fn hex(path: &Path) -> Option<u16> {
    let s = text::read(path)?;
    u16::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok()
}

fn vendor_name(v: u16) -> &'static str {
    match v {
        0x1002 => "AMD Radeon",
        0x10de => "NVIDIA",
        0x8086 => "Intel Graphics",
        _ => "Graphics",
    }
}

/// Looks a device up in `pci.ids`. The marketing name is the part in
/// brackets ("Navi 44 [Radeon RX 9060 XT]" -> "Radeon RX 9060 XT").
pub fn pci_name(ids: &str, vendor: u16, device: u16, subsys: Option<(u16, u16)>) -> Option<String> {
    let vkey = format!("{vendor:04x}");
    let dkey = format!("{device:04x}");
    let mut in_vendor = false;
    let mut dev_name: Option<&str> = None;
    for line in ids.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if !line.starts_with('\t') {
            if in_vendor {
                break;
            }
            in_vendor = line.starts_with(&vkey);
            continue;
        }
        if !in_vendor {
            continue;
        }
        if let Some(rest) = line.strip_prefix('\t') {
            if !rest.starts_with('\t') {
                if dev_name.is_some() {
                    break;
                }
                if rest.starts_with(&dkey) {
                    dev_name = Some(rest[4..].trim());
                }
            } else if let (Some(_), Some((sv, sd))) = (dev_name, subsys) {
                let rest = rest.trim_start();
                if rest.starts_with(&format!("{sv:04x} {sd:04x}")) {
                    let n = rest[9..].trim();
                    if n.contains("Radeon") || n.contains("GeForce") || n.contains("Arc") {
                        return Some(marketing(n));
                    }
                }
            }
        }
    }
    dev_name.map(marketing)
}

fn marketing(name: &str) -> String {
    match (name.find('['), name.rfind(']')) {
        (Some(a), Some(b)) if b > a + 1 => name[a + 1..b].trim().to_string(),
        _ => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixture::Tree;

    const IDS: &str = "# comment\n1000  Broadcom\n\t0001  Thing\n1002  Advanced Micro Devices, Inc. [AMD/ATI]\n\
\t7480  Navi 33 [Radeon RX 7600/7600 XT/7600M XT/7600S/7700S / PRO W7600]\n\
\t\t1002 0e4d  Radeon RX 7600\n\
\t7590  Navi 44 [Radeon RX 9060 XT]\n\
\t7591  Other\n10de  NVIDIA Corporation\n\t2684  AD102 [GeForce RTX 4090]\n";

    #[test]
    fn pci_names() {
        assert_eq!(pci_name(IDS, 0x1002, 0x7590, None).as_deref(), Some("Radeon RX 9060 XT"));
        assert_eq!(pci_name(IDS, 0x1002, 0x7480, Some((0x1002, 0x0e4d))).as_deref(), Some("Radeon RX 7600"));
        assert_eq!(pci_name(IDS, 0x10de, 0x2684, None).as_deref(), Some("GeForce RTX 4090"));
        assert_eq!(pci_name(IDS, 0x1002, 0x7591, None).as_deref(), Some("Other"));
        assert_eq!(pci_name(IDS, 0x1002, 0x1234, None), None);
        assert_eq!(pci_name(IDS, 0x1000, 0x7590, None), None);
    }

    fn amd_card(t: &Tree) {
        let d = "sys/class/drm/card1/device";
        t.file(&format!("{d}/vendor"), "0x1002\n")
            .file(&format!("{d}/device"), "0x7590\n")
            .file(&format!("{d}/gpu_busy_percent"), "34\n")
            .file(&format!("{d}/mem_info_vram_used"), "5000\n")
            .file(&format!("{d}/mem_info_vram_total"), "16000\n")
            .file(&format!("{d}/hwmon/hwmon1/temp1_input"), "53000\n")
            .file(&format!("{d}/hwmon/hwmon1/power1_average"), "58000000\n")
            .file("sys/class/drm/card1-DP-1/status", "connected\n")
            .file("sys/class/drm/renderD128/dev", "226:128\n");
    }

    #[test]
    fn reads_amd_card() {
        let t = Tree::new("gpu");
        amd_card(&t);
        let ids = t.dir.join("pci.ids");
        std::fs::write(&ids, IDS).unwrap();
        let cards = find_cards(&t.root(), &[t.dir.join("missing.ids"), ids]);
        assert_eq!(cards.len(), 1, "connectors and render nodes are not cards");
        assert_eq!(cards[0].name, "Radeon RX 9060 XT");
        let r = read(&cards[0]);
        assert_eq!(r.busy, Some(0.34));
        assert_eq!((r.vram_used, r.vram_total), (Some(5000), Some(16000)));
        assert_eq!(r.temp_c, Some(53.0));
        assert_eq!(r.power_w, Some(58.0));
        assert!(r.is_useful());
    }

    #[test]
    fn card_without_metrics_is_not_useful() {
        let t = Tree::new("gpu-nv");
        t.file("sys/class/drm/card0/device/vendor", "0x10de\n");
        let cards = find_cards(&t.root(), &[]);
        assert_eq!(cards[0].name, "NVIDIA");
        assert!(!read(&cards[0]).is_useful());
    }

    #[test]
    fn no_drm_dir_means_no_cards() {
        assert!(find_cards(&Tree::new("nodrm").root(), &[]).is_empty());
    }
}
