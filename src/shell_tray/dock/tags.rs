//! Short identifiers for taskbar devices sharing an icon. Never use the
//! current battery order, USB addresses or account identifiers as labels.
use super::{Device, Settings, icons, over, raster_text, symbol};
use std::collections::{HashMap, HashSet};

// Transport, slot and frequency tokens are not device names. Score the
// remaining candidates regardless of where the firmware places them.
fn short_name(name: &str) -> String {
    let upper = name
        .to_ascii_uppercase()
        .replace("2.4GHZ", " ")
        .replace("2.4G", " ");
    let mut best = ("", 0);
    for part in upper
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|p| !p.is_empty())
    {
        let stem = part.trim_end_matches(|c: char| c.is_ascii_digit());
        if matches!(
            stem,
            "BT" | "BLE"
                | "BLUETOOTH"
                | "HID"
                | "USB"
                | "RF"
                | "SLOT"
                | "CH"
                | "DONGLE"
                | "RECEIVER"
                | "WIRELESS"
                | "CHANNEL"
                | "DEVICE"
                | "KEYBOARD"
                | "MOUSE"
                | "EDR"
                | "RX"
                | "TX"
                | "BTLE"
        ) || matches!(
            part,
            "2G" | "4G" | "24G" | "24GHZ" | "5GHZ" | "LE" | "PRO" | "MAX" | "MINI"
        ) || part.ends_with("HZ")
        {
            continue;
        }
        let score = if part.bytes().any(|c| c.is_ascii_digit())
            && part.bytes().any(|c| c.is_ascii_alphabetic())
        {
            if part.chars().count() <= 4 { 5 } else { 4 }
        } else if stem.is_empty() {
            if part.len() < 2 {
                continue;
            }
            3
        } else if part.chars().count() <= 3 {
            2
        } else {
            1
        };
        if score > best.1 {
            best = (part, score);
        }
    }
    let part = best.0;
    if part.len() <= 3 {
        return part.into();
    }
    let digits = part.trim_start_matches(|c: char| !c.is_ascii_digit());
    // K380 and K381 must not both become K38. Keep a complete short
    // numeric model when the series prefix will not fit.
    if digits.len() >= 3 && digits.bytes().all(|c| c.is_ascii_digit()) {
        return digits[digits.len() - 3..].into();
    }
    let start = part
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(0)
        .saturating_sub(1);
    part[start..].chars().take(3).collect()
}

pub(crate) fn device_tags<'a>(
    devices: impl Iterator<Item = &'a Device>,
    s: &Settings,
) -> HashMap<String, String> {
    let mut result = HashMap::new();
    let mut groups = HashMap::new();
    // Group the overview roster, not the transient set of shell windows.
    // Filtering by on_taskbar here would silently rename the other devices
    // on sleep, disconnect or switching one of them to tray-only.
    for d in devices {
        let p = s.devices.get(&d.key);
        if p.is_some_and(|p| p.hidden) {
            continue;
        }
        if let Some(tag) = p
            .and_then(|p| p.dock_tag.as_deref())
            .filter(|t| batteryhub::monitor::valid_taskbar_tag(t))
        {
            result.insert(d.key.clone(), tag.to_owned());
        }
        if s.dock_distinguish {
            let kind = p
                .and_then(|p| p.dock_icon.or(p.display_icon))
                .or(d.icon)
                .unwrap_or_else(|| symbol(&d.kind));
            groups.entry(kind).or_insert_with(Vec::new).push(d);
        }
    }
    for group in groups.values_mut().filter(|g| g.len() > 1) {
        group.sort_unstable_by_key(|d| &d.key);
        let mut used: HashSet<_> = group
            .iter()
            .filter_map(|d| result.get(&d.key).map(|v| v.to_uppercase()))
            .collect();
        let names: Vec<_> = group
            .iter()
            .map(|d| {
                let label = short_name(s.name(d));
                if label.is_empty() {
                    short_name(&d.name)
                } else {
                    label
                }
            })
            .collect();
        for (i, d) in group.iter().enumerate() {
            if result.contains_key(&d.key) {
                continue;
            }
            let tag = &names[i];
            let mut code = i + 1;
            let tag = if !tag.is_empty()
                && !used.contains(tag)
                && names.iter().filter(|v| *v == tag).count() == 1
            {
                tag.clone()
            } else {
                while code <= 999 && used.contains(&format!("{code:02}")) {
                    code += 1
                }
                if code > 999 {
                    continue;
                }
                format!("{code:02}")
            };
            used.insert(tag.clone());
            result.insert(d.key.clone(), tag);
        }
    }
    result
}

/// Measure the compact lower-right overlay without invoking GDI at layout
/// time. Meters with information in the corner must keep that area clear.
pub(super) struct Corner {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    font: i32,
    pad: i32,
    pub(super) symbol_lift: i32,
}

impl Corner {
    pub(super) fn new(tag: &str, side: i32, h: i32, face: icons::Face) -> Option<Self> {
        if tag.is_empty() || h < 16 {
            return None;
        }
        let font = ((h * 9 + 13) / 26).min(side / 2);
        let font = font.max(8);
        let height = (font * 5 + 3) / 4;
        let pad = (font / 9).max(1);
        // Centre the combined silhouette. A wide keyboard has more empty
        // space above its first row than a mouse. Put the tag baseline on
        // the same grid for both, independently of the percentage mask.
        let symbol_bottom = (h - side) / 2 + side - (side + 12) / 25;
        let glyph_top = symbol_bottom - font - pad;
        let (x, top, lift) = match face {
            icons::Face::Glyph(_, batteryhub::DeviceIcon::Keyboard, _) => {
                (side / 4, glyph_top, (side * 11 + 50) / 100)
            }
            icons::Face::Glyph(..) => (side / 2, glyph_top, (side + 8) / 16),
            _ => (side + pad, h / 2 - 2 * pad, 0),
        };
        let symbol_lift = lift.min((h - side).max(0) / 2);
        let y = top.min(h - height).max(0);
        let width = (super::estimate(tag, font) + pad).max(font + pad);
        Some(Self {
            symbol_lift,
            x,
            y,
            width,
            height,
            font,
            pad,
        })
    }

    pub(super) fn end(&self) -> i32 {
        self.x + self.width
    }

    pub(super) fn overlaps(&self, x: i32, y: i32) -> bool {
        x >= self.x - self.pad && y >= self.y + self.pad
    }

    pub(super) fn paint(
        &self,
        image: &mut [u8],
        w: i32,
        left: i32,
        tag: &str,
        light: bool,
        current: bool,
    ) {
        let ink = if current {
            icons::foreground(light)
        } else if light {
            [90, 99, 111]
        } else {
            [184, 193, 210]
        };
        let width = self.width.min(w - left - self.x);
        if width <= 0 {
            return;
        }
        // Measure from an unconstrained mask. DT_END_ELLIPSIS on the
        // estimated width can turn Q10 into Q… at fractional DPI.
        let stride = (self.font * 6).max(width);
        let mask = raster_text(
            2,
            "",
            tag,
            stride,
            self.height,
            self.font,
            0,
            "Segoe UI",
            500,
            "left",
        );
        let used = mask
            .chunks_exact(stride as usize)
            .filter_map(|row| row.iter().rposition(|&a| a > 0))
            .max()
            .map_or(0, |x| x + 1);
        let target = used.min(width as usize);
        for (row, src) in mask.chunks_exact(stride as usize).enumerate() {
            for col in 0..target {
                let x = left + self.x + col as i32;
                let y = self.y + row as i32;
                let p = ((y * w + x) * 4) as usize;
                let a = src[col * used / target..(col + 1) * used / target]
                    .iter()
                    .copied()
                    .max()
                    .unwrap_or(0);
                over(&mut image[p..p + 4], ink, a);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identify_models_independently_of_transport_order() {
        for name in [
            "S21-BT1",
            "BT1-S21",
            "Bluetooth 5.0 S21 USB",
            "2.4GHz S21-BLE2",
            "BT2 S21-BT1",
        ] {
            assert_eq!(short_name(name), "S21");
        }
        assert_eq!(short_name("Wireless Keyboard BT1"), "");
        assert_eq!(short_name("蓝牙键盘-BT2"), "");
        assert_eq!(short_name("键盘-123456"), "456");
        assert_eq!(short_name("Keychron Q10 Max"), "Q10");
        assert_eq!(short_name("USB HID K380"), "380");
        assert_eq!(short_name("BT3-罗技K87"), "K87");
    }
    #[test]
    fn same_symbol_devices_are_disambiguated_by_model_or_stable_key() {
        let mut s = Settings {
            dock_enabled: true,
            show_offline_icons: true,
            ..Default::default()
        };
        let a = Device {
            key: "a".into(),
            name: "Keychron Q10 Max".into(),
            kind: "keyboard".into(),
            ..Default::default()
        };
        let b = Device {
            key: "b".into(),
            name: "S21-BT1".into(),
            connected: false,
            ..a.clone()
        };
        let c = Device {
            key: "c".into(),
            kind: "mouse".into(),
            ..a.clone()
        };
        let group = [&b, &c, &a];
        let tags = device_tags(group.into_iter(), &s);
        assert_eq!((&tags["a"][..], &tags["b"][..]), ("Q10", "S21"));
        assert!(!tags.contains_key("c"));
        assert!(device_tags([&a].into_iter(), &s).is_empty());
        s.edit("b").alias = "Q10".into();
        let tags = device_tags(group.into_iter(), &s);
        assert_eq!((&tags["a"][..], &tags["b"][..]), ("01", "02"));
        assert_eq!(tags, device_tags(group.into_iter().rev(), &s));
        s.edit("b").alias = "副键盘".into();
        assert_eq!(device_tags(group.into_iter(), &s)["b"], "S21");
        s.edit("a").dock_tag = Some("Key".into());
        assert_eq!(device_tags(group.into_iter(), &s)["a"], "Key");
        s.edit("a").dock_tag = None;
        s.show_offline_icons = false;
        assert!(!s.on_taskbar(&b));
        let stable = device_tags(group.into_iter(), &s);
        assert_eq!(stable["a"], "Q10");
        assert_eq!(stable["b"], "S21");
        let mut second = b.clone();
        second.connected = true;
        assert_eq!(stable, device_tags([&a, &second, &c].into_iter(), &s));
        second.asleep = true;
        s.show_sleeping_icons = false;
        assert!(!s.on_taskbar(&second));
        assert_eq!(stable, device_tags([&a, &second, &c].into_iter(), &s));
        s.edit("b").display_location = batteryhub::monitor::DisplayLocation::Tray;
        assert_eq!(stable, device_tags(group.into_iter(), &s));
        s.edit("b").hidden = true;
        assert!(device_tags(group.into_iter(), &s).is_empty());
        s.edit("b").hidden = false;
        s.edit("b").alias = "Q10".into();
        let twins = device_tags(group.into_iter(), &s);
        assert_eq!(twins["a"], "01");
        assert_eq!(twins["b"], "02");
        assert_eq!(twins, device_tags([&second, &a, &c].into_iter(), &s));
        s.show_offline_icons = true;
        s.dock_distinguish = false;
        assert!(device_tags(group.into_iter(), &s).is_empty());
    }
}
