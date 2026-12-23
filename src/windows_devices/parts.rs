use crate::Device;
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Level {
    pub percent: u8,
    pub charging: bool,
}

impl Level {
    pub fn new(percent: u8, charging: bool) -> Option<Self> {
        (percent <= 100).then_some(Self { percent, charging })
    }
    pub fn packed(raw: u8) -> Option<Self> {
        Self::new(raw & 127, raw & 128 != 0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Parts {
    pub single: bool,
    pub speaker: bool,
    pub levels: [Option<Level>; 3],
}

impl Parts {
    pub fn buds(levels: [Option<Level>; 3]) -> Option<Self> {
        levels.iter().any(Option::is_some).then_some(Self {
            levels,
            ..Default::default()
        })
    }
    pub fn single(level: Level, speaker: bool) -> Self {
        Self {
            levels: [Some(level), None, None],
            single: true,
            speaker,
        }
    }
    pub fn configure(self, rule: &str, device: &mut Device) -> Option<()> {
        let mut report = [255; 6];
        for (i, v) in self.levels.iter().enumerate() {
            if let Some(b) = v {
                report[2 * i] = b.percent;
                report[2 * i + 1] = u8::from(b.charging);
            }
        }
        let mapped = crate::hid::system::decode(rule, &report)?;
        device.percent = mapped.percent;
        device.charging = mapped.charging;
        if !self.single || mapped.batteries.len() > 1 {
            device.batteries = mapped.batteries;
            device.battery_summary = crate::BatterySummary::DischargingBuds;
            if !device.batteries.is_empty() {
                device.summarize_batteries();
            }
        }
        Some(())
    }
    pub fn apply(self, device: &mut Device) {
        device.batteries.clear();
        if self.single
            && let Some(level) = self.levels[0]
        {
            device.percent = i32::from(level.percent);
            device.charging = level.charging;
        }
        device.kind = if self.speaker { "speaker" } else { "headset" }.into();
        if !self.single {
            device.batteries = ["Left", "Right", "Case"]
                .into_iter()
                .zip(self.levels)
                .filter_map(|(name, level)| {
                    let level = level?;
                    Some(crate::Component {
                        name: name.into(),
                        percent: level.percent.into(),
                        charging: level.charging,
                        full_signal: false,
                        inferred_full: false,
                        full: false,
                        ..Default::default()
                    })
                })
                .collect();
            device.battery_summary = crate::BatterySummary::DischargingBuds;
            device.summarize_batteries();
        }
    }
}
