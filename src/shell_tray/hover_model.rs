//! Format the same compact battery data as the dashboard without allocating
//! the dashboard JSON, per-device diagnostics or an embedded browser.
use super::{Severity, TRAY_LANGUAGE, translate};
use batteryhub::{
    Component, Device, DeviceIcon,
    history::Forecast,
    monitor::{Monitor, hardware_warning},
};

#[derive(Default, PartialEq)]
pub(crate) struct HoverSnapshot {
    pub(super) rows: Vec<Row>,
    pub(super) dark: Option<bool>,
    pub(super) pinned: bool,
    pub(super) polling: bool,
    pub(super) locale: String,
}

#[derive(PartialEq)]
pub(super) struct Row {
    pub key: String,
    pub name: String,
    pub icon: &'static str,
    pub summary: String,
    pub runtime: String,
    pub tooltip: String,
    pub reading: String,
    pub ring: Option<i32>,
    pub quiet: bool,
}

impl HoverSnapshot {
    pub(crate) fn read(m: &Monitor, polling: bool) -> Self {
        let locale = TRAY_LANGUAGE.with_borrow(Clone::clone);
        let now = if m.demo {
            m.updated
        } else {
            chrono::Utc::now().timestamp()
        };
        Self {
            rows: m.visible().map(|d| Row::new(m, d, &locale, now)).collect(),
            dark: m.settings.dark,
            pinned: m.settings.pinned,
            polling,
            locale,
        }
    }

    pub(super) fn t(&self, zh: &'static str, en: &'static str) -> &'static str {
        translate(&self.locale, zh, en)
    }
}

// Segoe MDL2 Assets ships with Windows 10 and 11. The explicit profile icon
// takes precedence over the detected transport's generic device class.
fn icon(d: &Device) -> &'static str {
    use DeviceIcon::*;
    match d.icon.unwrap_or(match d.kind.as_str() {
        "mouse" => Mouse,
        "keyboard" => Keyboard,
        "headset" => Headset,
        "gamepad" => Gamepad,
        "microphone" => Microphone,
        "speaker" => Speaker,
        "phone" => Phone,
        "laptop" => Laptop,
        "tablet" => Tablet,
        _ => Battery,
    }) {
        Mouse => "\u{e962}",
        Keyboard => "\u{e765}",
        Headset => "\u{e7f6}",
        Gamepad => "\u{e7fc}",
        Microphone => "\u{e720}",
        Speaker => "\u{e7f5}",
        Phone => "\u{e8ea}",
        Laptop => "\u{e770}",
        Tablet => "\u{e70a}",
        Battery => "\u{e850}",
    }
}

fn level_text(locale: &str, level: &str, full: bool) -> Option<&'static str> {
    let (cn, en) = match level {
        "Empty" => ("电量耗尽", "Empty"),
        "Critical" => ("电量极低", "Critical"),
        "Low" => ("电量低", "Low"),
        "Medium" => ("电量适中", "Medium"),
        "Normal" => ("正常", "Normal"),
        "High" => ("电量较高", "High"),
        "Good" => ("电量充足", "Good"),
        "Full" if full => ("已充满", "Full"),
        "Full" => ("满格", "Full bars"),
        "Charging" => ("充电中", "Charging"),
        _ => return None,
    };
    Some(translate(locale, cn, en))
}

fn reading(locale: &str, level: &str, percent: i32, full: bool) -> String {
    if let Some(label) = level_text(locale, level, full) {
        label.into()
    } else if !level.is_empty() {
        level.into()
    } else if (0..=100).contains(&percent) {
        format!("{percent}%")
    } else {
        String::new()
    }
}

fn part<'a>(locale: &str, d: &Device, name: &'a str) -> &'a str {
    match name {
        _ if d.kind != "headset" => name,
        "Left" => translate(locale, "左耳", "Left"),
        "Right" => translate(locale, "右耳", "Right"),
        "Case" => translate(locale, "充电盒", "Case"),
        _ => name,
    }
}

fn cell_status(locale: &str, c: &Component) -> &'static str {
    let (zh, en) = match c.status.as_str() {
        "offline" => ("离线", "Offline"),
        "sleeping" => ("休眠", "Asleep"),
        "error" => ("设备异常", "Device error"),
        "unknown" => ("未知", "Unknown"),
        _ if c.inferred_full => ("可能已充满", "Likely fully charged"),
        _ if c.full => ("已充满", "Full"),
        _ if c.charging => ("充电中", "Charging"),
        _ => ("在线", "online"),
    };
    translate(locale, zh, en)
}

fn component(locale: &str, d: &Device, c: &Component, show: bool) -> String {
    let name = part(locale, d, &c.name);
    if !c.online {
        return format!("{name} {}", translate(locale, "离线", "Offline"));
    }
    let mut value = if show && (0..=100).contains(&c.percent) {
        reading(locale, &c.level, c.percent, c.full)
    } else {
        cell_status(locale, c).to_owned()
    };
    if show && c.charging {
        value.push('⚡');
    } else if show && c.full && c.percent != 100 && c.level != "Full" {
        value.push('✓');
    }
    if c.muted {
        value.push_str(&format!(" {}", translate(locale, "已静音", "Muted")));
    }
    format!("{name} {value}")
}

fn status(locale: &str, d: &Device, levels: [i32; 3]) -> &'static str {
    let t = |zh, en| translate(locale, zh, en);
    if !d.connected {
        return t("未连接", "Offline");
    }
    if d.asleep && !d.holding() {
        return t("休眠", "Asleep");
    }
    if !d.live() {
        if d.cached_at.is_none() {
            return t("等待读数", "Waiting for a battery reading");
        }
        return t("已连接", "Connected");
    }
    let state = level_text(locale, &d.level, d.reported_full() == Some(true));
    if hardware_warning(d) && (state.is_some() || d.percent > levels[1]) {
        return t("硬件低电信号", "Hardware low signal");
    }
    if d.inferred_full {
        return t("可能已充满", "Likely fully charged");
    }
    if d.full {
        return t("已充满", "Full");
    }
    if d.charging {
        return t("充电中", "Charging");
    }
    if let Some(label) = state {
        return label;
    }
    match Severity::reading(&d.level, d.percent, levels) {
        Severity::Emergency => t("即将耗尽", "Almost empty"),
        Severity::Critical => t("电量不足", "Very low"),
        Severity::Low => t("电量偏低", "Low battery"),
        Severity::Normal => t("已连接", "Connected"),
    }
}

fn duration(locale: &str, hours: f64) -> String {
    let (amount, unit) = if hours >= 48. {
        ((hours / 24.).round(), translate(locale, "天", "d"))
    } else if hours >= 0.96 {
        (
            if hours < 10. {
                (hours * 2.).round() / 2.
            } else {
                hours.round()
            },
            translate(locale, "小时", "h"),
        )
    } else {
        (
            (hours * 12.).round().max(1.) * 5.,
            translate(locale, "分钟", "min"),
        )
    };
    let prefix = if hours < 5. / 60. { "<" } else { "" };
    format!("{prefix}{amount} {unit}")
}

fn runtime(locale: &str, f: &Forecast) -> String {
    let range = |lo, hi| {
        let (a, b) = (duration(locale, lo), duration(locale, hi));
        if a == b { a } else { format!("{a}–{b}") }
    };
    if let Some(minutes) = f.to_full {
        if minutes <= 0 {
            return String::new();
        }
        return translate(locale, "约 %s 充满", "Full in ~%s")
            .replace("%s", &duration(locale, minutes as f64 / 60.));
    }
    if !f.charging
        && let Some((lo, hi)) = f.learning.as_ref().and_then(|h| h.next)
    {
        return translate(locale, "约 %s 后充电", "Charge in ~%s").replace("%s", &range(lo, hi));
    }
    let Some(hours) = f.hours else {
        return String::new();
    };
    let value = if let (Some(lo), Some(hi)) = (f.low_hours, f.high_hours) {
        range(lo, hi)
    } else {
        duration(locale, hours)
    };
    if f.endpoint > 0 {
        format!("→ {}% · {value}", f.endpoint)
    } else {
        translate(locale, "约剩 %s", "~%s left").replace("%s", &value)
    }
}

impl Row {
    fn new(m: &Monitor, d: &Device, locale: &str, now: i64) -> Self {
        let s = &m.settings;
        let name = s.name(d).to_owned();
        let pending = d.pending_until.is_some_and(|until| until > now);
        let quiet = pending || (!d.live() && !d.holding());
        let mut details = vec![name.clone()];
        let mut summary = status(locale, d, s.display_levels(&d.key)).to_owned();
        if pending {
            summary = translate(locale, "等待读数", "Waiting for a battery reading").to_owned();
            details.push(summary.clone());
        } else if !d.batteries.is_empty() && d.connected && (!d.asleep || d.holding()) {
            let cells = d
                .batteries
                .iter()
                .map(|c| component(locale, d, c, s.hover_percent))
                .collect::<Vec<_>>();
            details.extend(cells.iter().cloned());
            summary =
                if cells.len() > 3 || cells.iter().map(|s| s.chars().count()).sum::<usize>() > 32 {
                    let index = d
                        .batteries
                        .iter()
                        .position(|c| {
                            c.online
                                && c.percent == d.percent
                                && c.level == d.level
                                && c.charging == d.charging
                        })
                        .or_else(|| d.batteries.iter().position(|c| c.online))
                        .unwrap_or_default();
                    if cells.len() > 1 {
                        format!("{} +{}", cells[index], cells.len() - 1)
                    } else {
                        cells[index].clone()
                    }
                } else {
                    cells.join("  ")
                };
        } else {
            details.push(summary.clone());
        }
        let mut eta = String::new();
        if s.record && s.hover_runtime && d.live() && !pending {
            let f = m.forecast(d, now);
            eta = runtime(locale, &f);
            if !eta.is_empty() {
                if !f.part.is_empty() {
                    eta = format!("{} · {eta}", part(locale, d, &f.part));
                }
                details.push(eta.clone());
            }
        }
        if let Some(timestamp) = d
            .cached_at
            .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
        {
            details.push(format!(
                "{} {}",
                translate(locale, "上次更新", "Updated"),
                timestamp
                    .with_timezone(&chrono::Local)
                    .format("%Y-%m-%d %H:%M")
            ));
        }
        let reading = if s.hover_percent && (0..=100).contains(&d.percent) {
            reading(locale, &d.level, d.percent, d.reported_full() == Some(true))
        } else {
            String::new()
        };
        let ring = (!quiet
            && level_text(locale, &d.level, false).is_none()
            && reading.chars().count() <= 5)
            .then_some(d.percent);
        Self {
            key: d.key.clone(),
            name,
            icon: icon(d),
            summary,
            runtime: eta,
            tooltip: details.join("\n"),
            reading,
            ring,
            quiet,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_estimates_handle_ranges_charge_and_all_locales() {
        for &(lang, _) in batteryhub::localize::builtin_languages() {
            let mut f = Forecast {
                hours: Some(5.5),
                low_hours: Some(5.),
                high_hours: Some(6.),
                ..Default::default()
            };
            let value = runtime(lang, &f);
            assert!(
                value.contains('5') && value.contains('6') && !value.contains("%s"),
                "{lang}: {value}"
            );
            f.to_full = Some(15);
            assert!(runtime(lang, &f).contains("15"), "{lang}");
            f.to_full = Some(0);
            assert!(runtime(lang, &f).is_empty());
        }
    }

    #[test]
    fn compact_rows_honor_alias_hidden_and_ordinal_measurements() {
        let mut m = Monitor::default();
        m.devices = vec![Device {
            key: "mouse".into(),
            percent: 40,
            level: "Normal".into(),
            connected: true,
            ..Default::default()
        }];
        m.settings.edit("mouse").alias = "Desk".into();
        let row = Row::new(&m, &m.devices[0], "en", 1);
        assert_eq!(row.name, "Desk");
        assert_eq!(row.reading, "Normal");
        assert!(row.ring.is_none());
        m.settings.hover_percent = false;
        assert!(Row::new(&m, &m.devices[0], "en", 1).reading.is_empty());
        m.settings.edit("mouse").hidden = true;
        assert!(HoverSnapshot::read(&m, false).rows.is_empty());
    }
}
