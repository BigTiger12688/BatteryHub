//! Compare confirmed status independently of list order, focus, battery
//! percentage and whether disconnected devices are visible in the panel.
use super::{
    BatteryIsland, Content, Device, Row, Settings, component_name, part_reading, single_line,
    translate,
};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Power {
    Idle,
    Charging,
    Full,
    LikelyFull,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Online(Power),
    Sleeping,
    Offline,
    SignalLost,
    Error,
}

impl State {
    fn status_event(self, config: &BatteryIsland) -> Option<Event> {
        match self {
            Self::Offline if config.on_connect => Some(Event::Status(Status::Disconnected)),
            Self::SignalLost if config.on_connect => Some(Event::Status(Status::SignalLost)),
            Self::Error if config.on_connect => Some(Event::Status(Status::Error)),
            Self::Sleeping if config.on_sleep => Some(Event::Status(Status::Sleeping)),
            _ => None,
        }
    }

    fn for_device(d: &Device) -> Option<Self> {
        // Removal may clone the last reading, including its replay/defer flags.
        // A confirmed unplug invalidates that reading regardless of its origin.
        if d.inventory_incomplete
            || ((d.connected || d.radio_silent) && (d.poll_deferred || d.holding() || d.replayed))
        {
            return None;
        }
        if !d.connected {
            return Some(if d.radio_silent {
                Self::SignalLost
            } else {
                Self::Offline
            });
        }
        if d.sleeping_for_display() {
            return Some(Self::Sleeping);
        }
        if d.fresh_charge_only() {
            return Some(Self::Online(Power::Charging));
        }
        // Some summaries exclude a real cell, e.g. the only reporting
        // cell may be a case. Track its transitions without making its
        // percentage the receiver's aggregate.
        if !d.live() && !d.current_battery_report() {
            return None;
        }
        if !d.batteries.is_empty() {
            // Never infer a charge change from a different featured cell.
            return Some(Self::Online(Power::Idle));
        }
        Some(Self::power(
            d.full,
            d.inferred_full,
            d.charging || d.level == "Charging",
        ))
    }

    fn for_part(part: &batteryhub::Component) -> Option<Self> {
        match part.status.as_str() {
            "sleeping" => Some(State::Sleeping),
            "error" => Some(State::Error),
            "unknown" => None,
            "offline" => Some(State::Offline),
            _ if !part.online => Some(State::Offline),
            _ if part.reporting() => Some(State::power(
                part.full,
                part.inferred_full,
                part.charging || part.level == "Charging",
            )),
            _ => None,
        }
    }

    fn power(full: bool, inferred: bool, charging: bool) -> Self {
        Self::Online(if full {
            Power::Full
        } else if inferred {
            Power::LikelyFull
        } else if charging {
            Power::Charging
        } else {
            Power::Idle
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Sample {
    // A missing reading cannot prove a new state. Keep the last confirmed
    // baseline for the next comparison, not as a new reading to display.
    last: Option<State>,
    current: bool,
    initial_gap: bool,
    row: Row,
}

type Source = (String, Option<String>);

// Several monitor publications can share one desktop wakeup. Retain only
// the last two distinct confirmed states, never a cached gauge or a card.
#[derive(Default)]
pub(crate) struct LinkHistory(BTreeMap<Source, (State, Option<State>, Instant)>);

impl LinkHistory {
    pub fn record(&mut self, m: &super::Monitor, now: Instant, waiting: impl Fn(&str) -> bool) {
        let duration = Duration::from_secs(u64::from(m.settings.island.duration_sec));
        self.0.retain(|_, (_, _, at)| *at + duration > now);
        let mut record = |id: Source, state: State| {
            let entry = self.0.entry(id).or_insert((state, None, now));
            if matches!((entry.0, state), (State::Online(_), State::Online(_))) {
                // A charging flag in the wake report's follow-up must not
                // displace the last link transition before the GUI reads it.
                entry.0 = state;
            } else if entry.0 != state {
                *entry = (state, Some(entry.0), now);
            }
        };
        let selected = m.settings.island.devices.as_ref().map(|ids| {
            ids.iter()
                .map(String::as_str)
                .collect::<std::collections::HashSet<_>>()
        });
        for d in m.visible().filter(|d| {
            selected
                .as_ref()
                .is_none_or(|ids| ids.contains(d.key.as_str()))
        }) {
            let Some(state) = State::for_device(d) else {
                continue;
            };
            // Restored inventory is offline until its own worker has run.
            if state == State::Offline && waiting(&d.key) {
                continue;
            }
            record((d.key.clone(), None), state);
            if matches!(state, State::Online(_)) {
                for part in &d.batteries {
                    if let Some(state) = State::for_part(part) {
                        record((d.key.clone(), Some(part.name.clone())), state);
                    }
                }
            }
        }
    }

    fn previous(
        &self,
        source: &Source,
        current: Option<State>,
        now: Instant,
        duration: Duration,
    ) -> Option<State> {
        let &(last, prior, at) = self.0.get(source)?;
        if now >= at + duration {
            return None;
        }
        if Some(last) == current {
            prior
        } else {
            Some(last)
        }
    }
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub(super) struct Observations(
    BTreeMap<Source, Sample>,
    // Last confirmed component states during a receiver gap. Never carry
    // rows, percentages or timestamps into the new view.
    BTreeMap<Source, State>,
);

impl Observations {
    fn baseline(&self, source: &Source) -> Option<State> {
        self.0
            .get(source)
            .and_then(|s| s.last)
            .or_else(|| self.1.get(source).copied())
    }

    fn bridge_gaps(&mut self, old: &Self) {
        let pending: std::collections::BTreeSet<_> = self
            .0
            .iter()
            .filter(|((_, part), sample)| part.is_none() && !sample.current)
            .map(|((key, _), _)| key.as_str())
            .collect();
        if pending.is_empty() {
            return;
        }
        // An absent, sleeping, unplugged or newly confirmed parent resets
        // its children. A missing receiver sample alone proves no change.
        let known = old
            .0
            .iter()
            .filter_map(|(id, sample)| Some((id, sample.last?)));
        for (id, state) in known.chain(old.1.iter().map(|(id, state)| (id, *state))) {
            if id.1.is_some() && pending.contains(id.0.as_str()) {
                self.1.insert(id.clone(), state);
            }
        }
    }

    pub(super) fn capture(&mut self, d: &Device, settings: &Settings, locale: &str) {
        let state = State::for_device(d);
        let parent = Row::capture(d, settings, locale);
        self.0.insert(
            (d.key.clone(), None),
            Sample {
                last: state,
                current: state.is_some(),
                initial_gap: false,
                row: parent,
            },
        );
        if !matches!(state, Some(State::Online(_))) {
            return;
        }
        for part in &d.batteries {
            let state = State::for_part(part);
            let mut device = part_reading(d, part);
            device.icon = d.icon;
            let mut row = Row::capture(&device, settings, locale);
            row.name = single_line(&format!(
                "{} · {}",
                settings.name(d),
                component_name(locale, &d.kind, &part.name)
            ));
            self.0.insert(
                (d.key.clone(), Some(part.name.clone())),
                Sample {
                    last: state,
                    current: state.is_some(),
                    initial_gap: false,
                    row,
                },
            );
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Connected,
    Status(Status),
    Wake,
    Charging,
    Stopped,
    Full,
    LikelyFull,
}

impl Event {
    fn label(self, locale: &str) -> &str {
        match self {
            Self::Connected => translate(locale, "已连接", "Connected"),
            Self::Status(Status::Disconnected) => translate(locale, "已断开", "Disconnected"),
            Self::Status(Status::Sleeping) => translate(locale, "休眠", "Asleep"),
            Self::Wake => translate(locale, "已唤醒", "Woke up"),
            Self::Status(Status::SignalLost) => {
                translate(locale, "等待无线信号", "Waiting for signal")
            }
            Self::Status(Status::Error) => translate(locale, "设备错误", "Device error"),
            Self::Charging => translate(locale, "充电中", "Charging"),
            Self::Stopped => translate(locale, "已停止充电", "Charging stopped"),
            Self::Full => translate(locale, "已充满", "Fully charged"),
            Self::LikelyFull => translate(locale, "可能已充满", "Likely fully charged"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pulse(pub(super) Row, Source, Option<(State, Event)>);

/// Only confirmed states without a live reading use a status-only layout.
/// Battery notices and power transitions keep their reading and gauge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Disconnected,
    Sleeping,
    SignalLost,
    Error,
}

impl Pulse {
    pub fn status_only(&self) -> bool {
        self.status().is_some()
    }

    pub(super) fn status(&self) -> Option<Status> {
        match self.2?.1 {
            Event::Status(status) => Some(status),
            _ => None,
        }
    }

    pub fn notice(
        settings: &Settings,
        locale: &str,
        device: &Device,
        name: &str,
        label: &str,
    ) -> Self {
        let mut row = Row::capture(device, settings, locale);
        row.name = single_line(name);
        row.subtitle = single_line(label);
        let part = match device.batteries.as_slice() {
            [cell] => Some(cell.name.clone()),
            _ => None,
        };
        Self(row, (device.key.clone(), part), None)
    }

    fn event(source: &Source, state: State, event: Event, sample: &Sample, locale: &str) -> Self {
        let mut row = sample.row.clone();
        row.subtitle = event.label(locale).to_owned();
        if !matches!(state, State::Online(_)) {
            // Never show a stale gauge or a placeholder zero as current.
            row.value.clear();
            row.gauge = None;
            row.live = false;
            row.charging = false;
        }
        Self(row, source.clone(), Some((state, event)))
    }

    pub fn refreshed(&self, next: &Content) -> Option<Self> {
        let (state, event) = self.2.as_ref()?;
        let enabled = match event {
            Event::Status(Status::Sleeping) | Event::Wake => next.config.on_sleep,
            Event::Full | Event::LikelyFull => next.config.on_charge && next.full_alerts,
            Event::Charging | Event::Stopped => next.config.on_charge,
            Event::Connected
            | Event::Status(Status::Disconnected | Status::SignalLost | Status::Error) => {
                next.config.on_connect
            }
        };
        if !enabled {
            return None;
        }
        let source = &self.1;
        let sample = next.observations.0.get(source)?;
        let current = sample.last?;
        let still_online = matches!(event, Event::Connected | Event::Wake)
            && matches!(current, State::Online(_))
            && !next.config.on_charge;
        (sample.current && !sample.row.muted && (current == *state || still_online))
            .then(|| Self::event(source, current, *event, sample, &next.locale))
    }

    #[cfg(test)]
    pub fn label(&self) -> &str {
        &self.0.subtitle
    }

    pub fn same_source(&self, other: &Self) -> bool {
        self.1 == other.1
    }
}

impl Content {
    /// Preview a real inactive state when there is no live reading. The
    /// preview never queues a change or invents a disconnect for a live device.
    pub(super) fn preview_status(&self) -> Option<Pulse> {
        if self.featured.is_some() {
            return None;
        }
        self.observations.0.iter().find_map(|(source, sample)| {
            if !sample.current || sample.row.muted {
                return None;
            }
            let state = sample.last?;
            let event = state.status_event(&self.config)?;
            Some(Pulse::event(source, state, event, sample, &self.locale))
        })
    }

    pub fn confirmed_link(&self, key: &str) -> bool {
        matches!(
            self.observations.baseline(&(key.to_owned(), None)),
            Some(State::Online(_) | State::Sleeping | State::SignalLost)
        )
    }

    #[cfg(test)]
    pub fn changes_from(&mut self, old: &Self) -> Vec<Pulse> {
        self.changes_since(Some(old), &LinkHistory::default(), Instant::now(), |_| {
            false
        })
    }

    pub fn changes_since(
        &mut self,
        old: Option<&Self>,
        history: &LinkHistory,
        now: Instant,
        initializing: impl Fn(&str) -> bool,
    ) -> Vec<Pulse> {
        let c = &self.config;
        let duration = Duration::from_secs(u64::from(c.duration_sec));
        let Some(old) = old else {
            for ((key, _), sample) in &mut self.observations.0 {
                sample.initial_gap = !sample.current && initializing(key);
            }
            return Vec::new();
        };
        // Selecting other devices establishes a new baseline. Appearance and
        // placement changes must not hide a real transition in the same frame.
        if c.devices != old.config.devices || c.enabled != old.config.enabled {
            return Vec::new();
        }
        self.observations.bridge_gaps(&old.observations);
        // A confirmed receiver interruption resets every child. Do not
        // interpret the first cell reports after it as power transitions.
        let reset: std::collections::BTreeSet<_> = history
            .0
            .iter()
            .filter(|((_, part), (last, prior, at))| {
                part.is_none()
                    && *at + duration > now
                    && (!matches!(last, State::Online(_)) || prior.is_some())
            })
            .map(|((key, _), _)| key.as_str())
            .collect();
        self.observations
            .1
            .retain(|(key, _), _| !reset.contains(key.as_str()));
        let mut changes = Vec::new();
        for (source, sample) in &mut self.observations.0 {
            if source.1.is_some() && reset.contains(source.0.as_str()) {
                continue;
            }
            let intermediate = history.previous(source, sample.last, now, duration);
            let previous = intermediate.or_else(|| old.observations.baseline(source));
            let initial = initializing(&source.0)
                || old
                    .observations
                    .0
                    .get(source)
                    .is_some_and(|s| s.initial_gap);
            if !sample.current {
                sample.last = previous;
                sample.initial_gap = initial && matches!(previous, None | Some(State::Offline));
                continue;
            }
            let Some(state) = sample.last else { continue };
            if sample.row.muted || previous == Some(state) {
                continue;
            }
            // First observation of a component establishes its baseline. A
            // reconnect of the parent must not generate one pulse per cell.
            if previous.is_none() && (source.1.is_some() || !matches!(state, State::Online(_))) {
                continue;
            }
            // The first confirmed report (including sleep or radio loss)
            // replaces a saved offline placeholder without generating an edge.
            if initial && intermediate.is_none() && matches!(previous, None | Some(State::Offline))
            {
                continue;
            }
            let event = match (previous, state) {
                (_, State::Offline | State::SignalLost | State::Error | State::Sleeping) => {
                    let Some(event) = state.status_event(c) else {
                        continue;
                    };
                    event
                }
                (Some(State::Sleeping), State::Online(_)) if c.on_sleep => Event::Wake,
                (_, State::Online(Power::Charging)) if c.on_charge => Event::Charging,
                (Some(State::Online(_)), State::Online(Power::Full))
                    if c.on_charge && self.full_alerts =>
                {
                    Event::Full
                }
                (Some(State::Online(_)), State::Online(Power::LikelyFull))
                    if c.on_charge && self.full_alerts =>
                {
                    Event::LikelyFull
                }
                (Some(State::Online(Power::Charging)), State::Online(Power::Idle))
                    if c.on_charge =>
                {
                    Event::Stopped
                }
                (Some(State::Online(_) | State::Sleeping), _) => continue,
                (_, State::Online(_)) if c.on_connect => Event::Connected,
                _ => continue,
            };
            changes.push(Pulse::event(source, state, event, sample, &self.locale));
        }
        changes
    }
}
