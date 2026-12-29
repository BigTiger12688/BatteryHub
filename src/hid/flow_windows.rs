//! Windows transports share the same query builder and battery field decoder.
use super::*;
use crate::windows_devices::spec::*;
#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Source {
    pub transport: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controller_feed: Option<Box<ControllerFeed>>,
    pub audio: Option<Audio>,
    pub product: Option<[u16; 2]>,
    pub serial: Option<[u32; 5]>,
    pub exclusive: String,
    pub packet: u16,
    pub frames: Vec<[u16; 3]>,
    pub services: Vec<String>,
    pub prefix: String,
    pub names: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub kind_names: Vec<(crate::DeviceIcon, Vec<String>)>,
    pub values: Vec<u32>,
    pub products: Vec<(u16, u16, String)>,
    pub exclude: Vec<[u16; 2]>,
    pub tokens: Vec<(String, String, String, Option<String>)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub broadcast: Option<Broadcast>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dedup: Option<Dedup>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub polling: Option<Polling>,
    pub usages: Vec<[u16; 2]>,
}
#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Audio {
    pub rank: u8,
    pub codec: String,
    // Keyed by the exact Bluetooth name, including explicit aliases.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub model_ids: std::collections::BTreeMap<String, u8>,
    pub needs_product: bool,
    pub vendor_tags: Vec<String>,
    pub single: Vec<String>,
    pub negotiation: Option<Negotiation>,
    pub reading: Option<ReadPlan>,
    pub allow_audio: bool,
    pub exact: bool,
    pub all_names: Vec<Vec<String>>,
    pub match_services: Vec<usize>,
    pub exclude_names: Vec<String>,
    pub prefix_match: bool,
    pub requires_service: bool,
    pub service_mask: Option<(String, u32)>,
    pub scales: Vec<(Vec<String>, u8, u8)>,
    pub codes: Vec<(Vec<String>, u8, u8)>,
    pub dual: Vec<String>,
    pub must_contain: String,
    // Read-only compatibility with pre-layout overrides.
    #[serde(skip_serializing)]
    pub legacy: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub packets: Vec<Packet>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_check: Option<RequestCheck>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<TaggedStream>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accessory: Option<Accessory>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Negotiation {
    #[serde(default)]
    pub framing: Escaped,
    #[serde(default)]
    pub capabilities: Capabilities,
    #[serde(default)]
    pub responses: Vec<Layout>,
    pub probe: usize,
    pub budget_ms: u32,
    pub branches: Vec<Branch>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Branch {
    pub min_bytes: usize,
    pub capabilities: Option<usize>,
    pub query: usize,
    pub variants: Vec<(u8, Option<u8>)>,
    #[serde(default)]
    pub prefer_pair: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ReadPlan {
    #[serde(default)]
    pub model: ModelCode,
    #[serde(default)]
    pub passive_service: usize,
    #[serde(default)]
    pub charge_value: u8,
    #[serde(default)]
    pub factors: Vec<[u8; 2]>,
    #[serde(default)]
    pub layouts: [[u8; 3]; 2],
    pub identity: usize,
    pub levels: usize,
    pub charging: usize,
    pub fallback: usize,
    pub passive: usize,
    pub command_at: usize,
}
impl Flow {
    /// Upgrade saved overrides against the matching installed flow only. Keep
    /// existing step bytes, branch choices and display mappings untouched.
    pub(crate) fn inherit_system(&mut self, base: &Self) {
        let (Some(src), Some(old)) = (self.system.as_deref_mut(), base.source()) else {
            return;
        };
        if src.transport != old.transport {
            return;
        }
        if src.kind_names.is_empty() {
            src.kind_names.clone_from(&old.kind_names);
        }
        if src.polling.is_some() {
            return;
        }
        src.polling.clone_from(&old.polling);
        if src.broadcast.is_none() {
            src.broadcast.clone_from(&old.broadcast)
        }
        if src.dedup.is_none() {
            src.dedup.clone_from(&old.dedup)
        }
        let (Some(a), Some(b)) = (&mut src.audio, &old.audio) else {
            return;
        };
        if !a.packets.is_empty() || a.stream.is_some() || a.accessory.is_some() {
            return;
        }
        a.codec.clone_from(&b.codec);
        a.legacy = None;
        a.packets.clone_from(&b.packets);
        a.request_check.clone_from(&b.request_check);
        a.stream.clone_from(&b.stream);
        a.accessory.clone_from(&b.accessory);
        if let (Some(to), Some(from)) = (&mut a.negotiation, &b.negotiation)
            && to.responses.is_empty()
        {
            to.framing.clone_from(&from.framing);
            to.capabilities.clone_from(&from.capabilities);
            to.responses.clone_from(&from.responses);
        }
        if let (Some(to), Some(from)) = (&mut a.reading, &b.reading)
            && to.factors.is_empty()
        {
            to.model.clone_from(&from.model);
            to.passive_service = from.passive_service;
            to.charge_value = from.charge_value;
            to.factors.clone_from(&from.factors);
            to.layouts = from.layouts;
        }
    }
}
pub(crate) fn part_names(id: &str) -> [String; 3] {
    let mut names = ["Left", "Right", "Case"].map(String::from);
    engine::with_config(id, |cfg| {
        for f in &cfg.flows.first()?.fields {
            if let Some(label) = &f.label
                && let Some(slot) = names.get_mut(usize::from(f.from[1]) / 2)
            {
                slot.clone_from(label);
            }
        }
        Some(())
    });
    names
}
impl Source {
    fn exact_models(&self, a: &Audio) -> bool {
        self.exact_rfcomm(a)
            && self.names.is_empty()
            && (1..=64).contains(&a.model_ids.len())
            && a.model_ids
                .iter()
                .all(|(name, &id)| !name.trim().is_empty() && name.len() <= 128 && id != 255)
    }
    fn exact_rfcomm(&self, a: &Audio) -> bool {
        self.transport == "rfcomm"
            && self.services.len() == 1
            && a.exact
            && !a.allow_audio
            && !a.needs_product
            && a.all_names.is_empty()
            && a.match_services.is_empty()
            && a.service_mask.is_none()
            && a.request_check.is_none()
    }
    pub(crate) fn supports_listen(&self) -> bool {
        match self.transport.as_str() {
            "accessory" | "gatt" => true,
            "rfcomm" => self
                .audio
                .as_ref()
                .is_some_and(|a| matches!(a.codec.as_str(), "framed" | "scaled")),
            _ => false,
        }
    }
    pub(super) fn valid(&self, steps: &[Step]) -> bool {
        (!(self.audio.is_some()
            || self.serial.is_some()
            || matches!(self.transport.as_str(), "gatt" | "batteryService"))
            || self.polling.is_some())
            && (self.transport != "gamingInput" || self.dedup.is_some())
            && match (&self.controller_feed, self.transport.as_str()) {
                (Some(feed), "controllerService") => {
                    feed.valid()
                        && steps.len() == 1
                        && steps[0].op == Op::Input
                        && steps[0].request.is_empty()
                }
                (None, "controllerService") | (Some(_), _) => false,
                (None, _) => true,
            }
            && (self.transport != "bluetooth"
                || !self.kind_names.is_empty()
                    && matches!(self.broadcast, Some(Broadcast::Service { .. })))
            && self.kind_names.len() <= 16
            && self.kind_names.iter().all(|(_, words)| {
                (1..=64).contains(&words.len())
                    && words.iter().all(|word| {
                        !word.trim().is_empty()
                            && word.len() <= 128
                            && !word.chars().any(char::is_control)
                    })
            })
            && self.broadcast.as_ref().is_none_or(Broadcast::valid)
            && self.dedup.as_ref().is_none_or(Dedup::valid)
            && self
                .polling
                .as_ref()
                .is_none_or(|p| p.valid() && (!p.listen || self.supports_listen()))
            && self.audio.as_ref().is_none_or(|a| {
                a.valid(steps)
                    && a.packets.iter().all(|p| p.valid(self.services.len()))
                    && a.reading
                        .as_ref()
                        .is_none_or(|r| r.passive_service < self.services.len())
                    && match a.codec.as_str() {
                        "framed" => {
                            !a.packets.is_empty() && a.packets.iter().all(|p| p.decoder.is_some())
                        }
                        "negotiated" => a.negotiation.is_some(),
                        "miyProperty" => {
                            self.exact_rfcomm(a)
                                && !self.names.is_empty()
                                && steps.len() == 1
                                && steps[0].op == Op::Send
                                && steps[0].request == [0x55, 0, 6, 0, 0, 0xaa]
                        }
                        "bhpBattery" => {
                            self.exact_models(a)
                                && steps.len() == 1
                                && steps[0].op == Op::Send
                                && steps[0].request == [255, 1, 0, 0, 0, 10, 3, 0]
                        }
                        "gaiaBattery" => {
                            let (version, reads) = match steps {
                                [_, _] => (4, steps),
                                [init, rest @ ..]
                                    if steps.len() == 3
                                        && init.op == Op::Send
                                        && init.request == [255, 3, 0, 0, 0, 29, 0, 1] =>
                                {
                                    (3, rest)
                                }
                                _ => return false,
                            };
                            self.exact_models(a)
                                && reads.iter().all(|s| {
                                    s.op == Op::Send
                                        && s.request.len() == 8
                                        && s.request[..4] == [0xff, version, 0, 0]
                                })
                                && reads[0].request[4..6] == reads[1].request[4..6]
                                && reads[0].request[6..] == [0x22, 0]
                                && reads[1].request[6..] == [0x22, 6]
                        }
                        "scaled" => {
                            a.reading.is_some()
                                && a.stream.is_some()
                                && a.packets.len() == 1
                                && a.packets[0].command_at.is_some()
                        }
                        "streamGatt" | "addressedGatt" => a.stream.is_some(),
                        "accessory" => {
                            a.accessory.is_some()
                                && matches!(self.broadcast, Some(Broadcast::Manufacturer { .. }))
                        }
                        _ => false,
                    }
            })
    }
    // A personal rule can edit decoders, but not redirect connections or change
    // the selected transport, discovery criteria or installed driver.
    pub(super) fn restore_compatible(&mut self, original: &Self) {
        match (&self.broadcast, &original.broadcast) {
            (
                Some(Broadcast::Manufacturer {
                    instance: a,
                    model_high: b,
                    ..
                }),
                Some(Broadcast::Manufacturer {
                    instance: c,
                    model_high: d,
                    ..
                }),
            ) if a != c || b != d => return,
            _ => self.broadcast.clone_from(&original.broadcast),
        }
        self.dedup.clone_from(&original.dedup);
        self.polling.clone_from(&original.polling);
        if let (Some(audio), Some(base)) = (&mut self.audio, &original.audio) {
            audio.packets.clone_from(&base.packets);
            audio.request_check.clone_from(&base.request_check);
            audio.stream.clone_from(&base.stream);
            audio.accessory.clone_from(&base.accessory);
            audio.negotiation.clone_from(&base.negotiation);
            audio.reading.clone_from(&base.reading);
            audio.scales.clone_from(&base.scales);
            audio.codes.clone_from(&base.codes);
            audio.dual.clone_from(&base.dual);
        }
    }
}
impl Audio {
    pub(super) fn valid(&self, steps: &[Step]) -> bool {
        let pair = |i: usize| steps.get(i).is_some_and(|s| s.request.len() == 2);
        self.request_check.as_ref().is_none_or(|check| {
            steps
                .iter()
                .all(|s| s.request.is_empty() || check.valid(s.request.len()))
        }) && self.packets.len() <= 16
            && self.accessory.as_ref().is_none_or(Accessory::valid)
            && self.stream.as_ref().is_none_or(TaggedStream::valid)
            && self.negotiation.as_ref().is_none_or(|plan| {
                plan.framing.valid()
                    && plan.capabilities.valid()
                    && valid_layouts(&plan.responses)
                    && (1..=11000).contains(&plan.budget_ms)
                    && pair(plan.probe)
                    && (1..=8).contains(&plan.branches.len())
                    && plan
                        .branches
                        .windows(2)
                        .all(|x| x[0].min_bytes > x[1].min_bytes)
                    && plan.branches.iter().all(|b| {
                        b.min_bytes <= 8192
                            && pair(b.query)
                            && b.capabilities.is_none_or(pair)
                            && (1..=16).contains(&b.variants.len())
                    })
            })
            && self.reading.as_ref().is_none_or(|r| {
                r.model.valid()
                    && !r.factors.is_empty()
                    && r.factors.len() <= 32
                    && r.layouts.iter().all(|v| (1..=2).contains(&v[2]))
                    && [r.identity, r.levels, r.charging, r.fallback]
                        .iter()
                        .all(|&i| steps.get(i).is_some_and(|s| s.request.len() > r.command_at))
                    && steps.get(r.passive).is_some_and(|s| s.request.is_empty())
            })
    }
}
// Singleton providers keep their original identity. Additional signed
// audio routes are selected through the active audio index by model.
pub(crate) fn windows_sources() -> &'static [(&'static str, &'static str)] {
    static SOURCES: std::sync::LazyLock<Vec<(&str, &str)>> = std::sync::LazyLock::new(|| {
        engine::BASE
            .adapters
            .iter()
            .filter_map(|(id, adapter)| {
                if adapter.adapter != "Windows" {
                    return None;
                }
                let src = adapter.config.flows.first()?.source()?;
                Some((src.transport.as_str(), id.as_str()))
            })
            .collect()
    });
    &SOURCES
}
pub(crate) fn active_windows_ids() -> std::collections::BTreeSet<String> {
    let active = engine::snapshot();
    windows_sources()
        .iter()
        .map(|&(_, id)| id.to_owned())
        .chain(active.audio_index.values().cloned())
        .chain(active.controller_names.values().cloned())
        .collect()
}
pub(crate) fn provider_id(transport: &str) -> Option<&'static str> {
    let mut ids = windows_sources()
        .iter()
        .filter_map(|&(t, id)| (t == transport).then_some(id));
    let id = ids.next()?;
    // Shared transports require an explicit product or model match.
    ids.next().is_none().then_some(id)
}
pub(crate) struct Provider {
    pub id: &'static str,
    pub src: Source,
}
pub(crate) fn provider(transport: &str) -> Option<Provider> {
    let id = provider_id(transport)?;
    Some(Provider {
        id,
        src: source(id)?,
    })
}
impl Provider {
    pub(crate) fn enabled(&self) -> bool {
        !super::super::custom::native::deleted(self.id)
    }
    pub(crate) fn decode(&self, report: &[u8]) -> Option<Device> {
        let mut device = decode(self.id, report)?;
        device.library_id = Some(self.id.into());
        Some(device)
    }
}
pub(crate) fn with_source<T>(id: &str, read: impl FnOnce(&Source) -> Option<T>) -> Option<T> {
    engine::with_config(id, |cfg| read(cfg.flows.first()?.source()?))
}
pub(crate) fn find_audio<T>(mut test: impl FnMut(&String, &Source) -> Option<T>) -> Option<T> {
    engine::snapshot()
        .audio_index
        .values()
        .find_map(|id| with_source(id, |src| test(id, src)))
}
pub(crate) fn manufacturer_broadcast() -> Option<(String, Broadcast)> {
    find_audio(|id, src| {
        let plan @ Broadcast::Manufacturer { .. } = src.broadcast.as_ref()? else {
            return None;
        };
        src.audio
            .as_ref()?
            .needs_product
            .then(|| (id.clone(), plan.clone()))
    })
}
pub(crate) fn revision() -> u64 {
    super::super::custom::native::revision()
}
pub(crate) fn named_controller(lower_name: &str) -> Option<String> {
    let active = engine::snapshot();
    let id = active.controller_names.get(lower_name)?;
    (!super::super::custom::native::deleted(id)).then(|| id.clone())
}
pub(crate) fn controllers() -> Vec<(String, Source)> {
    windows_sources()
        .iter()
        .filter_map(|&(transport, id)| {
            if !matches!(transport, "gatt" | "batteryService") {
                return None;
            }
            let src = source(id)?;
            (src.audio.is_none() && !src.named_controller()).then(|| (id.to_owned(), src))
        })
        .collect()
}
pub(crate) fn vendor_tags() -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    find_audio::<()>(|id, s| {
        let tags = &s.audio.as_ref()?.vendor_tags;
        if !tags.is_empty() {
            out.push((id.clone(), tags.clone()))
        }
        None
    });
    out
}
#[cfg(test)]
pub(crate) fn commands(id: &str) -> Option<Vec<(Vec<u8>, u64, u64)>> {
    routes(id).first()?.commands()
}
impl Flow {
    fn command(&self, step: &Step) -> Option<Vec<u8>> {
        let mut q = step.build(&[])?;
        if !q.is_empty()
            && let Some(check) = self
                .source()?
                .audio
                .as_ref()
                .and_then(|a| a.request_check.as_ref())
        {
            check.apply(&mut q)?;
        }
        Some(q)
    }
    pub(crate) fn commands(&self) -> Option<Vec<(Vec<u8>, u64, u64)>> {
        self.steps
            .iter()
            .map(|s| Some((self.command(s)?, s.timeout.into(), s.delay.into())))
            .collect()
    }
}
pub(crate) fn routes(id: &str) -> Vec<Flow> {
    engine::config(id).flows
}
pub(crate) fn source(id: &str) -> Option<Source> {
    with_source(id, |src| Some(src.clone()))
}
impl Source {
    pub(crate) fn named_controller(&self) -> bool {
        self.transport == "gatt"
            && self.audio.is_none()
            && self.product.is_none()
            && self.prefix.is_empty()
            && !self.names.is_empty()
    }
    /// Recheck the WinRT endpoint after discovery. An empty prefix can
    /// never authorize access to an arbitrary paired device.
    pub(crate) fn matches_controller(&self, name: &str) -> bool {
        self.transport == "gatt"
            && self.audio.is_none()
            && if self.named_controller() {
                self.names.iter().any(|n| n == name)
            } else {
                !self.prefix.trim().is_empty() && name.starts_with(&self.prefix)
            }
    }
    pub(crate) fn hardware(&self) -> Option<String> {
        let [vid, pid] = self.product?;
        Some(format!("VID_{vid:04X}&PID_{pid:04X}"))
    }
}
pub(crate) fn query(id: &str, n: usize) -> Option<(Vec<u8>, u64)> {
    let f = routes(id).into_iter().next()?;
    let s = f.steps.get(n)?;
    Some((f.command(s)?, s.timeout.into()))
}
pub(crate) fn decode(id: &str, r: &[u8]) -> Option<Device> {
    engine::with_config(id, |cfg| cfg.flows.iter().find_map(|f| f.receive(r)))
}
pub(crate) fn serial(pid: u16) -> Option<(String, Flow)> {
    let base = engine::snapshot();
    let id = base.serial_index.get(&pid)?;
    let f = routes(id)
        .into_iter()
        .find(|v| v.serial_product().is_some_and(|[_, p]| p == pid))?;
    Some((id.clone(), f))
}
impl Flow {
    pub(crate) fn source(&self) -> Option<&Source> {
        self.system.as_deref()
    }
    // Exact products only. A provider may also have vendor-wide routes or
    // name filters, neither of which denotes an individual hardware ID.
    pub(crate) fn hardware_models(&self, models: &mut Vec<String>) {
        let Some(src) = self.source() else { return };
        let mut add = |[v, p]: [u16; 2], model: &str| {
            if [v, p].iter().any(|&n| n == 0 || n == u16::MAX) {
                return;
            }
            let label = if model.trim().is_empty() {
                &self.name
            } else {
                model
            };
            models.push(format!("{v:04X}:{p:04X} {label}"));
        };
        match src.transport.as_str() {
            "gamingInput" => {
                for (v, p, model) in &src.products {
                    if !src.exclude.contains(&[*v, *p]) {
                        add([*v, *p], model);
                    }
                }
            }
            "gatt" | "batteryClass" | "batteryService" => {
                if let Some(product) = src.product {
                    add(product, &self.name);
                }
            }
            _ => {}
        }
    }
    pub(crate) fn serial_model(&self) -> Option<String> {
        let [v, p] = self.serial_product()?;
        Some(format!("{v:04X}:{p:04X} {}", self.name))
    }
    pub(crate) fn serial_product(&self) -> Option<[u16; 2]> {
        let src = self.source()?;
        src.serial?;
        src.product
    }
    pub(crate) fn receive(&self, report: &[u8]) -> Option<Device> {
        self.execute(|_, _, _, test| test(report).then(|| report.to_vec()))
    }
    pub(crate) fn stream(
        &self,
        mut exchange: impl FnMut(&[u8], u64, &dyn Fn(&[u8]) -> Option<Vec<u8>>) -> Option<Vec<u8>>,
    ) -> Option<Device> {
        let src = self.source()?;
        self.execute(|s, q, _, test| {
            let parse = |mut buf: &[u8]| {
                if src.packet != 0 {
                    return buf
                        .chunks_exact(src.packet.into())
                        .find(|r| test(r))
                        .map(|r| r.to_vec());
                }
                while !buf.is_empty() {
                    let Some(&[_, at, base]) =
                        src.frames.iter().find(|v| v[0] == u16::from(buf[0]))
                    else {
                        buf = &buf[1..];
                        continue;
                    };
                    let size = usize::from(base) + usize::from(*buf.get(at as usize)?);
                    if size == 0 {
                        return None;
                    }
                    let (r, remaining) = buf.split_at_checked(size)?;
                    if test(r) {
                        return Some(r.to_vec());
                    }
                    buf = remaining
                }
                None
            };
            exchange(q, s.timeout.into(), &parse)
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hardware_labels_respect_provider_scope_and_exclusions() {
        let mut flow = Flow {
            name: "Controller".into(),
            system: Some(Box::new(Source {
                transport: "gamingInput".into(),
                products: vec![
                    (0x1234, 0, "Family".into()),
                    (0x1234, 1, "Excluded".into()),
                    (0x1234, 2, String::new()),
                    (0x1234, u16::MAX, "Reserved".into()),
                ],
                exclude: vec![[0x1234, 1]],
                product: Some([0x1234, 3]),
                ..Source::default()
            })),
            ..Flow::default()
        };
        let mut labels = Vec::new();
        flow.hardware_models(&mut labels);
        assert_eq!(labels, ["1234:0002 Controller"]);
        flow.system.as_mut().unwrap().transport = "xInput".into();
        labels.clear();
        flow.hardware_models(&mut labels);
        assert!(labels.is_empty());
    }

    #[test]
    fn rfcomm_battery_plans_require_exact_targets_and_read_commands() {
        let send = |request: &[u8]| -> Step {
            serde_json::from_value(serde_json::json!({
                "op":"send", "request": request, "min":0, "timeout":2000, "accept":[]
            }))
            .unwrap()
        };
        let mut source: Source = serde_json::from_value(serde_json::json!({
            "transport":"rfcomm", "services":["0000110100001000800000805f9b34fb"],
            "audio":{"codec":"gaiaBattery","exact":true,"modelIds":{"test headset":8}},
            "polling":{"interval":120,"retry":[60,120],"expiry":360,"clearOnFailure":false}
        }))
        .unwrap();
        let mut steps = [
            send(&[255, 4, 0, 0, 46, 80, 34, 0]),
            send(&[255, 4, 0, 0, 46, 80, 34, 6]),
        ];
        assert!(source.valid(&steps));
        assert!(!source.valid(&steps[..1]));
        steps[1].request[7] = 7;
        assert!(!source.valid(&steps));
        steps[1].request[7] = 6;
        steps[1].request[4] = 0;
        assert!(!source.valid(&steps));
        source.audio.as_mut().unwrap().codec = "bhpBattery".into();
        let handshake = [send(&[255, 1, 0, 0, 0, 10, 3, 0])];
        assert!(source.valid(&handshake));
        assert!(!source.valid(&steps));
        source.audio.as_mut().unwrap().model_ids.clear();
        assert!(!source.valid(&handshake));
        source.audio.as_mut().unwrap().codec = "miyProperty".into();
        let discover = [send(&[85, 0, 6, 0, 0, 170])];
        assert!(!source.valid(&discover));
        source.names.push("test headset".into());
        assert!(source.valid(&discover));
        assert!(!source.valid(&handshake));
        source.audio.as_mut().unwrap().allow_audio = true;
        assert!(!source.valid(&discover));
    }

    #[test]
    fn windows_transports_keep_stable_ids_and_require_explicit_shared_matches() {
        for (transport, id) in [
            ("gamingInput", "xbox"),
            ("xInput", "xinput"),
            ("controllerService", "flydigi-station"),
            ("bluetooth", "bt"),
            ("hidUsage", "hid"),
            ("batteryClass", "hidbatt"),
            ("adaptiveCard", "phonelink"),
        ] {
            let rule = provider(transport).unwrap();
            assert_eq!(rule.id, id);
            assert_eq!(rule.src.transport, transport);
        }
        assert!(provider("rfcomm").is_none());
        assert!(provider("unknown").is_none());
        let (id, plan) = manufacturer_broadcast().unwrap();
        assert_eq!(id, "apple");
        assert!(matches!(plan, Broadcast::Manufacturer { .. }));
        let sample = provider("gamingInput").unwrap().decode(&[45, 1]).unwrap();
        assert_eq!(sample.library_id.as_deref(), Some("xbox"));
        assert_eq!(sample.via, "Xbox Wireless / Bluetooth");
        assert_eq!(sample.kind, "gamepad");
        assert_eq!(sample.name, "Xbox controller");
    }

    #[test]
    fn personal_rules_cannot_redirect_system_apis() {
        let base = routes("flydigi-station").remove(0);
        for key in ["pipe", "request"] {
            let mut edited = base.clone();
            let feed = edited
                .system
                .as_deref_mut()
                .unwrap()
                .controller_feed
                .as_mut()
                .unwrap();
            if key == "pipe" {
                feed.pipe = "different-local-service".into();
            } else {
                feed.request[0] ^= 1;
            }
            assert!(!edited.compatible(&base));
        }
        let original = routes("hidbatt").remove(0);
        let mut changed = original.clone();
        changed.system.as_deref_mut().unwrap().transport = "accessory".into();
        assert!(!changed.compatible(&original));
        let source = serde_json::to_value(original.source().unwrap()).unwrap();
        for field in ["guid", "ioctl"] {
            let mut edited = source.clone();
            edited[field] = serde_json::json!(1234);
            assert!(serde_json::from_value::<Source>(edited).is_err());
        }
    }

    #[test]
    fn upgrade_old_windows_overrides_preserves_their_edits() {
        for id in [
            "apple",
            "galaxy",
            "sony",
            "soundcore",
            "bt",
            "armorx",
            "xbox",
            "inzone",
        ] {
            let original = routes(id).remove(0);
            let mut value = serde_json::to_value(&original).unwrap();
            let src = value["system"].as_object_mut().unwrap();
            for k in ["polling", "broadcast", "dedup", "kindNames"] {
                src.remove(k);
            }
            if let Some(a) = src.get_mut("audio").and_then(|v| v.as_object_mut()) {
                for k in ["packets", "stream", "accessory", "requestCheck"] {
                    a.remove(k);
                }
                a.insert("legacy".into(), serde_json::Value::Null);
                if let Some(n) = a.get_mut("negotiation").and_then(|v| v.as_object_mut()) {
                    for k in ["framing", "capabilities", "responses"] {
                        n.remove(k);
                    }
                }
                if let Some(r) = a.get_mut("reading").and_then(|v| v.as_object_mut()) {
                    for k in [
                        "factors",
                        "layouts",
                        "chargeValue",
                        "model",
                        "passiveService",
                    ] {
                        r.remove(k);
                    }
                }
            }
            let mut loaded: Flow = serde_json::from_value(value).unwrap();
            loaded.steps[0].timeout = 701;
            loaded.inherit_system(&original);
            assert_eq!(loaded.source(), original.source(), "{id}");
            assert_eq!(loaded.steps[0].timeout, 701);
            assert!(loaded.compatible(&original), "{id}");
        }
    }
    #[test]
    fn windows_configuration_drives_operations_and_fields() {
        let mut flow = routes("apple").remove(0);
        let base = flow.clone();
        assert_eq!(
            commands("apple")
                .unwrap()
                .iter()
                .map(|(q, _, delay)| (q.len(), *delay))
                .collect::<Vec<_>>(),
            [(16, 0), (14, 150), (10, 150)]
        );
        flow.steps[1].request[4] = 0x45;
        assert!(flow.compatible(&base));
        assert_eq!(flow.steps[1].build(&[]).unwrap()[4], 0x45);
        assert_eq!(commands("apple").unwrap()[1].0[4], 0x4d);
        flow.fields.swap(0, 2);
        flow.fields.truncate(1);
        flow.fields[0].label = Some("Cradle".into());
        let d = flow.receive(&[81, 0, 95, 1, 25, 1]).unwrap();
        assert_eq!(
            (d.percent, d.charging, d.batteries[0].name.as_str()),
            (25, true, "Cradle")
        );
        assert!(flow.receive(&[81, 0, 95, 1, 255, 255]).is_none());
        assert_eq!(decode("bt", &[0]).unwrap().percent, -1);
        assert_eq!(decode("xinput", &[3]).unwrap().percent, 100);
    }
    #[test]
    fn stream_checks_sequence_and_lengths() {
        let (_, f) = serial(0xe53).unwrap();
        let run = |bad: bool| {
            f.stream(|q, _, parse| {
                let mut buf = vec![0, 0];
                buf.extend_from_slice(q);
                let mut b = [
                    4,
                    255,
                    11,
                    0,
                    150,
                    195,
                    20,
                    4,
                    16,
                    q[9] ^ u8::from(bad),
                    q[10],
                    0,
                    50,
                    0,
                ];
                b[13] = b[3..13].iter().copied().fold(0u8, u8::wrapping_add);
                buf.extend(b);
                parse(&buf)
            })
        };
        assert_eq!(run(false).unwrap().percent, 50);
        assert!(run(true).is_none());
        let (_, f) = serial(0x52c).unwrap();
        let mut r = [0; 31];
        r[..14].copy_from_slice(&[4, 14, 28, 1, 243, 255, 0, 2, 32, 36, 4, 0, 0, 55]);
        let d = f.stream(|_, _, parse| parse(&r)).unwrap();
        assert_eq!((d.percent, d.charging), (55, true));
        assert!(!f.stream(|_, _, parse| parse(&r[..30])).unwrap().connected);
        let (_, f) = serial(0x11cb).unwrap();
        let mut buf = [0; 128];
        buf[2] = 4;
        buf[4] = 1;
        buf[66] = 3;
        buf[68] = 149;
        let d = f.stream(|_, _, parse| parse(&buf)).unwrap();
        assert_eq!((d.percent, d.charging), (21, true));
    }
}
