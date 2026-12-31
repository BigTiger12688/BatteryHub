//! A poll is one bounded transaction on one collection. Never combine data
//! from separate polls and never infer a command from a report descriptor.
use super::*;
use crate::hid::traffic::{self, Stage};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum ReportMode {
    Input,
    Feature,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum SendMode {
    Output,
    Feature,
}
fn default_timeout() -> u16 {
    500
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Query {
    #[serde(rename = "type")]
    mode: SendMode,
    #[serde(deserialize_with = "portable::bytes")]
    pub(super) bytes: Vec<u8>,
    #[serde(default = "default_timeout")]
    timeout_ms: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sequence: Option<sequence::Sequence>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    initialize: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session_polls: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    branch: Option<flow::Branch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stream: Option<flow::Stream>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    join: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    parameters: Vec<sequence::Parameter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    checksum: Option<sequence::Checksum>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct ExtraReport {
    #[serde(rename = "type")]
    mode: ReportMode,
    #[serde(deserialize_with = "portable::number")]
    pub(super) report_id: u8,
    pub(super) length: u16,
    #[serde(default)]
    #[serde(deserialize_with = "portable::bytes")]
    pub(super) prefix: Vec<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[serde(deserialize_with = "portable::bytes")]
    pub(super) prefix_mask: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    query: Option<Query>,
}

#[derive(Clone, Copy)]
struct Reply<'a> {
    mode: ReportMode,
    id: u8,
    length: u16,
    prefix: &'a [u8],
    mask: &'a [u8],
    query: Option<&'a Query>,
}

impl Reply<'_> {
    // Two patterns are disjoint only if a bit checked by both disagrees.
    fn overlaps(self, other: Self) -> bool {
        self.prefix
            .iter()
            .zip(other.prefix)
            .enumerate()
            .all(|(i, (a, b))| {
                let mask = self.mask.get(i).copied().unwrap_or(255)
                    & other.mask.get(i).copied().unwrap_or(255);
                (a ^ b) & mask == 0
            })
    }
    fn accepts(self, packet: &[u8], serial: Option<u8>) -> bool {
        if let Some(seq) = self.query.and_then(|q| q.sequence)
            && (serial.is_none() || packet.get(seq.echo).copied() != serial)
        {
            return false;
        }
        (packet.len() == usize::from(self.length)
            || (self.query.is_some_and(|q| q.stream.is_some())
                && packet.len() <= usize::from(self.length)))
            && packet.first() == Some(&self.id)
            && prefix_matches(&packet[1..], self.prefix, self.mask)
    }
}

mod dependencies;
mod sessions;
pub(super) use sessions::Session;
impl Layout {
    fn plan(&self, mode: ReportMode) -> Vec<Reply<'_>> {
        std::iter::once(Reply {
            mode,
            id: self.report_id,
            length: self.length,
            prefix: &self.prefix,
            mask: &self.prefix_mask,
            query: self.query.as_ref(),
        })
        .chain(self.reports.iter().map(|r| Reply {
            mode: r.mode,
            id: r.report_id,
            length: r.length,
            prefix: &r.prefix,
            mask: &r.prefix_mask,
            query: r.query.as_ref(),
        }))
        .collect()
    }

    pub(super) fn active_reads(&self) -> bool {
        self.has_query() || self.reports.iter().any(|r| r.mode == ReportMode::Feature)
    }
    pub(super) fn has_query(&self) -> bool {
        self.query.is_some() || self.reports.iter().any(|r| r.query.is_some())
    }

    pub(super) fn query_timeout(&self) -> Option<u64> {
        self.query.as_ref().map(|q| q.timeout_ms.into())
    }

    pub(super) fn shared_shape(&self) -> Option<std::sync::Arc<profile_policy::SharedInput>> {
        let driver = profile_policy::shared((self.vid, self.pid))?;
        self.matches_shape(&driver).then_some(driver)
    }

    pub(super) fn matches_shape(&self, driver: &profile_policy::SharedInput) -> bool {
        let Some(q) = &self.query else { return false };
        self.library_rule.is_none()
            && (self.usage_page, self.usage) == driver.collection
            && (self.report_id, self.length) == driver.report
            && self.reports.is_empty()
            && self
                .prefix_mask
                .iter()
                .take(driver.prefix.len())
                .all(|&m| m == 255)
            && self.prefix.starts_with(&driver.prefix)
            && q.sequence.is_none()
            && q.branch.is_none()
            && q.stream.is_none()
            && q.session_polls.is_none()
            && !q.initialize
            && !q.join
            && q.parameters.is_empty()
            && q.checksum.is_none()
            && q.mode == SendMode::Output
            && q.bytes.len() == driver.output.len()
            && q.bytes.first() == driver.output.first()
    }

    pub(super) fn shared_input(&self) -> Option<std::sync::Arc<profile_policy::SharedInput>> {
        let driver = self.shared_shape()?;
        let q = self.query.as_ref()?;
        (q.bytes == driver.output
            || crate::hid::engine::report_by_id(
                &crate::hid::engine::key(driver.product),
                &driver.template,
            )
            .is_some_and(|t| t.request == q.bytes))
        .then_some(driver)
    }

    pub(super) fn validate_reports(&self) -> Result<()> {
        if self.reports.len() > 7 || (!self.reports.is_empty() && self.batteries.is_none()) {
            return Err("同一接口最多组合 8 份报告，多报告需使用部件列表".into());
        }
        let mut unique: Vec<&Query> = Vec::new();
        self.check_dependencies()?;
        for r in self.plan(ReportMode::Input) {
            if !(2..=256).contains(&r.length) {
                return Err("报告长度应为 2 至 256，电量偏移须在报告 ID 之后且小于长度".into());
            }
            if !r.mask.is_empty()
                && (r.mask.len() != r.prefix.len()
                    || !r.mask.contains(&255)
                    || r.mask
                        .iter()
                        .zip(r.prefix)
                        .any(|(&m, &b)| !matches!(m, 0 | 15 | 240 | 255) || b & !m != 0))
            {
                return Err("前缀掩码须与前缀等长，至少保留一个完整字节，忽略的位须填零".into());
            }
            if r.prefix.len() > 16
                || r.prefix.len() + 1 + usize::from(!r.query.is_some_and(|q| q.initialize))
                    > usize::from(r.length)
            {
                return Err("固定前缀最多 16 字节，不能覆盖电量字节".into());
            }
            if let Some(q) = r.query {
                if !(2..=256).contains(&q.bytes.len())
                    || !(100..=1000).contains(&q.timeout_ms)
                    || r.prefix.is_empty()
                {
                    return Err(
                        "查询需指定包含 ID 的 2 至 256 字节、100 至 1000 毫秒超时和非空回包前缀"
                            .into(),
                    );
                }
                if let Some(seq) = q.sequence
                    && !seq.valid(&q.bytes, r.mask)
                {
                    return Err("序号偏移至少为 2，回显位置须为通配字节，校验值须与模板一致".into());
                }
                if let Some(previous) = unique
                    .iter()
                    .find(|v| v.mode == q.mode && v.bytes == q.bytes)
                {
                    if *previous != q {
                        return Err("同一查询的超时必须一致".into());
                    }
                } else {
                    unique.push(q);
                }
            }
        }
        if unique.iter().map(|q| q.timeout_ms).sum::<u16>() > 1400 {
            return Err("一轮查询的累计等待时间不能超过 1400 毫秒".into());
        }
        Ok(())
    }
}

impl Profile {
    fn plan(&self) -> Vec<Reply<'_>> {
        self.layout().plan(match &self.source {
            Source::Input(_) => ReportMode::Input,
            Source::Feature(_) => ReportMode::Feature,
        })
    }
    pub(super) fn validate_plan(&self) -> Result<()> {
        if self.layout().shared_input().is_some() && !matches!(self.source, Source::Input(_)) {
            return Err("共享读取需使用内置驱动的报告类型".into());
        }
        let plan = self.plan();
        for (i, r) in plan.iter().enumerate() {
            if r.mode != ReportMode::Input && r.query.is_some_and(|q| q.join || q.stream.is_some())
            {
                return Err("仅 Input 回复可按分段合并".into());
            }
            for other in &plan[..i] {
                if r.mode != other.mode || r.id != other.id || r.query != other.query {
                    continue;
                }
                if r.mode == ReportMode::Feature || r.overlaps(*other) {
                    return Err("无法区分重复报告，请检查报告 ID、查询和回包前缀".into());
                }
            }
        }
        Ok(())
    }
}
impl Descriptor {
    pub(super) fn safe_ids(&self, ty: HIDP_REPORT_TYPE) -> Vec<u8> {
        self.fields(ty)
            .map(|fields| fields.ids(true))
            .unwrap_or_default()
    }
}

const TIMEOUT: &str = "设备读取超时";
const MISMATCH: &str = "报告长度、ID 或用途与设备声明不符，已停止读取";

struct Capabilities {
    input: (u16, Vec<u8>),
    feature: (u16, Vec<u8>),
    output: (u16, Vec<u8>),
}
impl Capabilities {
    fn from_descriptor(d: &Descriptor, strict: bool) -> Self {
        let ids = |ty| {
            if strict {
                d.safe_ids(ty)
            } else {
                d.report_ids(ty)
            }
        };
        Self {
            input: (d.caps.InputReportByteLength, ids(HidP_Input)),
            feature: (d.caps.FeatureReportByteLength, ids(HidP_Feature)),
            output: (d.caps.OutputReportByteLength, d.safe_ids(HidP_Output)),
        }
    }
    fn check(&self, r: Reply<'_>) -> Result<()> {
        let (len, ids) = match r.mode {
            ReportMode::Input => &self.input,
            ReportMode::Feature => &self.feature,
        };
        if r.length != *len || !ids.contains(&r.id) {
            return Err(MISMATCH.into());
        }
        if let Some(q) = r.query {
            let (size, send_ids) = match q.mode {
                SendMode::Output => &self.output,
                SendMode::Feature => &self.feature,
            };
            if q.bytes.len() != usize::from(*size) || !send_ids.contains(&q.bytes[0]) {
                return Err("查询的报告 ID、长度或用途不符合设备声明".into());
            }
        }
        Ok(())
    }
}

trait Transport {
    fn prepare(&mut self) -> Result<()> {
        Ok(())
    }
    fn prepare_stream(&mut self) -> Result<()>;
    fn input_snapshot(&mut self, r: Reply<'_>) -> Result<Option<Vec<u8>>>;
    fn fetch(&mut self, r: Reply<'_>) -> Result<Vec<u8>>;
    fn send(&mut self, q: &Query) -> Result<()>;
    fn next_serial(&mut self, pair: Product, q: &Query, seed: u8) -> Result<u8> {
        static COUNTERS: std::sync::LazyLock<Mutex<sequence::Counters>> =
            std::sync::LazyLock::new(Default::default);
        Ok(COUNTERS.lock().map_err(|_| MISMATCH)?.next(pair, q, seed))
    }
    fn receive(&mut self, unnumbered: bool, deadline: Instant) -> Result<Vec<u8>>;
}

// A handshake, retries and multiple replies belong to one logical read.
// Scope this flag to the synchronous polling thread. Discovery, a missing
// interface and a rejected permission never count as a sent query.
thread_local! {
    static ACTIVE:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
    static SNAPSHOT:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
    static FALLBACK:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
}
pub(super) fn snapshot_request(input: bool) {
    ACTIVE.set(true);
    if input {
        SNAPSHOT.set(true);
    }
}
pub(super) fn interrupt_fallback() {
    FALLBACK.set(true);
}
pub(super) fn measured(id: &str, read: impl FnOnce() -> Result<Device>) -> Result<Device> {
    use crate::energy::{Event, observe};
    ACTIVE.set(false);
    SNAPSHOT.set(false);
    FALLBACK.set(false);
    let result = read();
    let key = format!("custom:{id}");
    let fallback = FALLBACK.replace(false);
    let snapshot = SNAPSHOT.replace(false);
    if result.is_ok() && !fallback {
        // Only the complete, decoded report set confirms the last command.
        traffic::stage_reply();
    }
    crate::energy::input_snapshot(&key, snapshot && !fallback && result.is_ok());
    let active = ACTIVE.replace(false);
    crate::hid::traffic::observe_profile(
        &key,
        result.as_ref().ok().filter(|_| active && !fallback),
    );
    if result.as_ref().is_err_and(|reason| reason == TIMEOUT) {
        crate::hid::traffic::timeout();
    }
    crate::hid::traffic::finish_device(Some(&key), result.as_ref().ok());
    if active {
        observe(&key, Event::Query);
        if result.is_err() {
            observe(&key, Event::Failed);
        }
    }
    if (!active || fallback) && result.is_ok() {
        observe(&key, Event::Passive);
    }
    result
}
struct Usb<'a> {
    prepared: Option<(crate::hid::session::Slot, u64)>,
    api: &'a HidApi,
    info: &'a DeviceInfo,
    desc: &'a Descriptor,
    device: Option<hidapi::HidDevice>,
    deadline: Instant,
}

impl Transport for Usb<'_> {
    fn input_snapshot(&mut self, r: Reply<'_>) -> Result<Option<Vec<u8>>> {
        super::assistant::capture::snapshot(
            self.info,
            self.desc,
            r.id,
            r.length,
            true,
            self.deadline,
        )
    }
    fn prepare_stream(&mut self) -> Result<()> {
        // As for passive capture, never stream mixed keyboard or button input.
        let fields = self.desc.fields(HidP_Input).ok_or(MISMATCH)?;
        if !fields.buttons.is_empty() || fields.values.iter().any(|v| v.UsagePage < 0xff00) {
            return Err(MISMATCH.into());
        }
        self.prepare()
    }
    fn fetch(&mut self, r: Reply<'_>) -> Result<Vec<u8>> {
        if r.query.is_some() {
            ACTIVE.set(true);
            // Feature responses must use the same handle as the preceding request.
            let mut bytes = vec![0; usize::from(r.length)];
            bytes[0] = r.id;
            let dev = self.device.as_ref().ok_or(MISMATCH)?;
            if !crate::hid::traffic::io(false) {
                return Err(MISMATCH.into());
            }
            let n = dev
                .get_feature_report(&mut bytes)
                .map_err(|_| "无法读取查询回包")?;
            if n != bytes.len() {
                return Err(MISMATCH.into());
            }
            Ok(bytes)
        } else {
            super::assistant::capture::read_passive(
                self.api,
                self.info,
                self.desc,
                r.id,
                r.length,
                r.mode == ReportMode::Input,
                self.deadline,
            )
        }
    }
    fn prepare(&mut self) -> Result<()> {
        if let Some((slot, revision)) = self.prepared.take()
            && let Some(d) = slot.take_ready(revision)
        {
            self.device = Some(d);
            return Ok(());
        }
        // Start a fresh queue for an independent command or a new session.
        let dev = crate::hid::access::open(self.info, self.api).map_err(|_| "无法打开查询接口")?;
        self.device = Some(dev);
        Ok(())
    }
    fn send(&mut self, q: &Query) -> Result<()> {
        let dev = self.device.as_ref().ok_or(MISMATCH)?;
        if !crate::hid::traffic::io(true) {
            return Err(MISMATCH.into());
        }
        ACTIVE.set(true);
        match q.mode {
            SendMode::Output => {
                // The native hidapi backend returns 0 on synchronous WriteFile success.
                let sent = dev.write(&q.bytes).map_err(|_| "无法发送 Output 查询")?;
                if sent != 0 && sent != q.bytes.len() {
                    return Err("未完整发送查询".into());
                }
            }
            SendMode::Feature => dev
                .send_feature_report(&q.bytes)
                .map_err(|_| "无法发送 Feature 查询")?,
        }
        Ok(())
    }
    fn receive(&mut self, unnumbered: bool, deadline: Instant) -> Result<Vec<u8>> {
        let mut bytes = vec![0; 256];
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or(TIMEOUT)?;
        // Windows hidapi strips only a zero report ID. Restore it for profile offsets.
        let skip = usize::from(unnumbered);
        let n = self
            .device
            .as_ref()
            .ok_or(MISMATCH)?
            .read_timeout(&mut bytes[skip..], remaining.as_millis().max(1) as i32)
            .map_err(|_| "无法读取查询回包")?;
        if n == 0 {
            return Err(TIMEOUT.into());
        }
        bytes.truncate(n + skip);
        Ok(bytes)
    }
}

impl Profile {
    pub(super) fn require_query_consent(&self, data: &Value) -> Result<()> {
        if self.layout().has_query()
            && (data["confirmQuery"] != true
                || parse_profile(&json!({"profile":data["profile"]})).as_ref() != Ok(self))
        {
            return Err("请先在桌面核对并授权当前配置的厂商查询".into());
        }
        Ok(())
    }

    pub(super) fn collect(
        &self,
        id: &str,
        api: &HidApi,
        info: &DeviceInfo,
        desc: &Descriptor,
        deadline: Instant,
        permission: impl Fn() -> bool,
    ) -> Result<Device> {
        let plan = self.plan();
        // Only stateless single Output -> Input polls share this cache.
        // Manual trials have a separate inventory. Stateful protocols keep
        // their original validation, session, sequence and expiry semantics.
        if let [reply] = plan.as_slice()
            && reply.mode == ReportMode::Input
            && reply.query.is_some_and(|q| {
                q.mode == SendMode::Output
                    && !q.initialize
                    && q.sequence.is_none()
                    && q.branch.is_none()
                    && q.stream.is_none()
                    && q.parameters.is_empty()
            })
            && let Some(slot) = crate::hid::discovery::session(info, api)
        {
            let revision = super::native::revision();
            let _guard = profile_policy::pause(self.ids())?;
            let mut usb = Usb {
                api,
                info,
                desc,
                device: None,
                deadline,
                prepared: Some((slot.clone(), revision)),
            };
            let frames = self.read_plan(
                &Capabilities::from_descriptor(desc, true),
                &mut usb,
                deadline,
                || !blocked(info) && info.release_number() == desc.release && permission(),
            )?;
            let row = self.decode_set(id, &frames)?;
            if let Some(d) = usb.device {
                slot.keep(revision, d);
            }
            Ok(row)
        } else {
            let frames = self.collect_frames(id, api, info, desc, deadline, permission)?;
            self.decode_set(id, &frames)
        }
    }

    pub(super) fn collect_frames(
        &self,
        id: &str,
        api: &HidApi,
        info: &DeviceInfo,
        desc: &Descriptor,
        deadline: Instant,
        permission: impl Fn() -> bool,
    ) -> Result<Vec<Vec<u8>>> {
        let _guard = profile_policy::pause(self.ids())?;
        let strict = self.layout().has_query() || !self.layout().reports.is_empty() || id == "test";
        let caps = Capabilities::from_descriptor(desc, strict);
        let mut transport = Usb {
            prepared: None,
            api,
            info,
            desc,
            device: None,
            deadline,
        };
        self.read_plan(&caps, &mut transport, deadline, || {
            !blocked(info) && info.release_number() == desc.release && permission()
        })
    }

    #[cfg(test)]
    fn run_plan(
        &self,
        id: &str,
        caps: &Capabilities,
        io: &mut impl Transport,
        deadline: Instant,
        allowed: impl Fn() -> bool,
    ) -> Result<Device> {
        let frames = self.read_plan(caps, io, deadline, allowed)?;
        self.decode_set(id, &frames)
    }

    fn read_plan(
        &self,
        caps: &Capabilities,
        io: &mut impl Transport,
        deadline: Instant,
        allowed: impl Fn() -> bool,
    ) -> Result<Vec<Vec<u8>>> {
        self.read_round(caps, io, deadline, allowed, None)
    }

    fn read_round(
        &self,
        caps: &Capabilities,
        io: &mut impl Transport,
        deadline: Instant,
        allowed: impl Fn() -> bool,
        prior: Option<(&[u8], u16)>,
    ) -> Result<Vec<Vec<u8>>> {
        self.validate()?;
        let plan = self.plan();
        // Authorize the complete plan before the first hardware operation.
        for &r in &plan {
            caps.check(r)?;
        }
        let guard = |end| -> Result<()> {
            if Instant::now() >= end {
                return Err(TIMEOUT.into());
            }
            if !allowed() {
                return Err("设备已被忽略或配置已变更".into());
            }
            Ok(())
        };
        // A receiver may bind initialization and reply parameters to one
        // open handle. Only a validated session may resume that handle.
        let linked = plan.iter().any(|r| {
            r.query
                .is_some_and(|q| q.initialize || q.branch.is_some() || !q.parameters.is_empty())
        });
        let mut frames = vec![Vec::new(); plan.len()];
        if let Some((ack, poll)) = prior {
            if poll == 0
                || self
                    .layout()
                    .session_polls()
                    .is_none_or(|limit| poll >= limit)
                || !plan[0].accepts(ack, None)
            {
                return Err(MISMATCH.into());
            }
            frames[0] = ack.to_vec();
        }
        // Only a *new*, validated response can pace another command. A
        // retained session ACK, passive report or second fragment cannot.
        let gap =
            Duration::from_millis(self.power_policy.unwrap_or_default().command_gap_ms.into());
        let mut previous_reply: Option<Instant> = None;
        for (i, &r) in plan.iter().enumerate() {
            if !frames[i].is_empty() {
                continue;
            }
            guard(deadline)?;
            let Some(query) = r.query else {
                if r.mode == ReportMode::Input {
                    // Keep all prefixes for a multiplexed ID together, even
                    // across a command. Independent IDs wait for their turn.
                    let in_batch = |id| {
                        plan[i..]
                            .iter()
                            .take_while(|x| x.query.is_none())
                            .any(|x| x.mode == r.mode && x.id == id)
                    };
                    let slots: Vec<_> = plan
                        .iter()
                        .enumerate()
                        .skip(i)
                        .filter(|(j, x)| {
                            frames[*j].is_empty()
                                && x.query.is_none()
                                && x.mode == r.mode
                                && (x.id == 0) == (r.id == 0)
                                && in_batch(x.id)
                        })
                        .map(|(j, _)| j)
                        .collect();
                    if slots.len() > 1 {
                        passive_inputs(io, &plan, &mut frames, &slots, deadline, guard)?;
                        continue;
                    }
                }
                let packet = io.fetch(r)?;
                if !r.accepts(&packet, None) {
                    return Err(MISMATCH.into());
                }
                frames[i] = packet;
                continue;
            };
            // Admission may wait for input to settle. Do not charge that
            // time against the reply timeout, nor outlive the outer deadline.
            if !crate::hid::traffic::reserve() {
                return Err(MISMATCH.into());
            }
            // Unique queries are issued once, even for joined reports.
            // There is no resend window to borrow from in this protocol.
            traffic::stage_command(if query.initialize {
                Stage::Other
            } else {
                Stage::Measurement
            });
            guard(deadline)?;
            let end = deadline.min(Instant::now() + Duration::from_millis(query.timeout_ms.into()));
            if !gap.is_zero()
                && let Some(last) = previous_reply
            {
                let wait = gap
                    .saturating_sub(last.elapsed())
                    .min(end.saturating_duration_since(Instant::now()) / 3);
                if !wait.is_zero() {
                    traffic::stage_gap(wait.as_millis() as u64, false);
                    std::thread::sleep(wait);
                    guard(end)?;
                }
            }
            if !linked || i == 0 {
                io.prepare()?;
            }
            // Device opening may block. Recheck both the deadline and approval
            // before writing, even if the caller already timed out.
            guard(end)?;
            let mut outbound = query.clone();
            let serial = if let Some(seq) = query.sequence {
                let seed = query.bytes[seq.offset];
                Some(if self.layout().session_polls().is_some() {
                    seed.wrapping_add(prior.map_or(0, |(_, poll)| poll as u8))
                } else {
                    io.next_serial(self.ids(), query, seed)?
                })
            } else {
                None
            };
            outbound.bytes = flow::request(
                &query.bytes,
                query.branch.as_ref(),
                &query.parameters,
                query.sequence,
                serial,
                query.checksum,
                &frames,
            )
            .ok_or(MISMATCH)?;
            guard(end)?;
            io.send(&outbound)?;
            if let Some(stream) = query.stream {
                let mut fragments = flow::Fragments::default();
                for _ in 0..64 {
                    guard(end)?;
                    let packet = io.receive(r.id == 0, end)?;
                    if !r.accepts(&packet, serial)
                        || !sequence::echoes(&query.parameters, &outbound.bytes, &packet)
                    {
                        continue;
                    }
                    fragments.push(stream, &packet).ok_or(MISMATCH)?;
                    if fragments.complete() {
                        break;
                    }
                }
                guard(end)?;
                frames[i] = fragments.finish(stream).ok_or(MISMATCH)?;
                if frames.iter().any(Vec::is_empty) {
                    traffic::stage_reply();
                }
                previous_reply = Some(Instant::now());
                continue;
            }
            let mut pending = Vec::new();
            // Each command executes once, even when it produces multiple replies.
            for (j, &reply) in plan
                .iter()
                .enumerate()
                .filter(|(_, x)| x.query == Some(query))
            {
                if reply.mode == ReportMode::Input {
                    pending.push(j);
                } else {
                    guard(end)?;
                    let packet = io.fetch(reply)?;
                    if !reply.accepts(&packet, serial)
                        || !sequence::echoes(&query.parameters, &outbound.bytes, &packet)
                    {
                        return Err(MISMATCH.into());
                    }
                    frames[j] = packet;
                }
            }
            receive_slots(
                io,
                &plan,
                &mut frames,
                pending,
                end,
                guard,
                Some((&outbound, serial)),
            )?;
            if frames.iter().any(Vec::is_empty) {
                traffic::stage_reply();
            }
            previous_reply = Some(Instant::now());
        }
        guard(deadline)?;
        Ok(frames)
    }
}

fn passive_inputs(
    io: &mut impl Transport,
    plan: &[Reply<'_>],
    frames: &mut [Vec<u8>],
    slots: &[usize],
    deadline: Instant,
    guard: impl Fn(Instant) -> Result<()>,
) -> Result<()> {
    // GET_INPUT_REPORT cannot distinguish multiple slots on one ID. Start
    // their queue first, before a singleton's snapshot can delay a reply.
    let (mut pending, singles): (Vec<_>, Vec<_>) = slots
        .iter()
        .copied()
        .partition(|&j| slots.iter().any(|&k| k != j && plan[k].id == plan[j].id));
    if !pending.is_empty() {
        io.prepare_stream()?;
    }
    for j in singles {
        guard(deadline)?;
        if let Some(packet) = io.input_snapshot(plan[j])? {
            if !plan[j].accepts(&packet, None) {
                return Err(MISMATCH.into());
            }
            frames[j] = packet;
        } else {
            // A separate fallback queue per ID would discard other early
            // frames. Open at most one, only when a snapshot is unavailable.
            if pending.is_empty() {
                guard(deadline)?;
                io.prepare_stream()?;
            }
            pending.push(j);
        }
    }
    if pending.is_empty() {
        return guard(deadline);
    }
    let end = deadline.min(Instant::now() + Duration::from_millis(1000));
    receive_slots(io, plan, frames, pending, end, guard, None)
}

fn receive_slots(
    io: &mut impl Transport,
    plan: &[Reply<'_>],
    frames: &mut [Vec<u8>],
    mut pending: Vec<usize>,
    end: Instant,
    guard: impl Fn(Instant) -> Result<()>,
    sent: Option<(&Query, Option<u8>)>,
) -> Result<()> {
    let accepts = |j: usize, packet: &[u8]| {
        plan[j].accepts(packet, sent.and_then(|(_, s)| s))
            && sent.is_none_or(|(q, _)| sequence::echoes(&q.parameters, &q.bytes, packet))
    };
    for _ in 0..64 {
        if pending.is_empty() {
            break;
        }
        guard(end)?;
        let packet = io.receive(plan[pending[0]].id == 0, end)?;
        if let Some((q, _)) = sent
            && (q.join || q.sequence.is_some() || !q.parameters.is_empty())
            && frames.iter().enumerate().any(|(j, f)| {
                !f.is_empty()
                    && plan[j].mode == ReportMode::Input
                    && plan[j].query == plan[pending[0]].query
                    && accepts(j, &packet)
                    && *f != packet
            })
        {
            return Err(MISMATCH.into());
        }
        if let Some(pos) = pending.iter().position(|&j| accepts(j, &packet)) {
            let j = pending.swap_remove(pos);
            frames[j] = packet;
        }
    }
    if !pending.is_empty() {
        return Err(TIMEOUT.into());
    }
    guard(end)
}

#[cfg(test)]
mod tests {
    use super::*;
    const LARK: &str = include_str!("../../../docs/custom-device.lark-a2.json");
    const MULTI: &str = include_str!("../../../docs/custom-device.multi-report.json");
    fn profile(s: &str) -> Profile {
        parse_profile(&json!({"json":s})).unwrap()
    }

    #[test]
    #[ignore = "One documented HEART_GET on the attached LARK A2 PC receiver only"]
    fn attached_custom_lark() {
        let p = profile(LARK);
        assert!(p.layout().shared_input().is_some());
        let info = command("inspect", json!({"vid":0x3547,"pid":0x0411})).unwrap();
        eprintln!("reported capabilities: {}", info["reports"]);
        assert!(
            info["reports"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["type"] == "input"
                    && r["reportId"] == 85
                    && r["outputIds"].as_array().unwrap().contains(&json!(85)))
        );
        let reading = bounded(move |api| {
            let (c, d) = open_report(api, p.layout())?;
            p.collect(
                "test",
                api,
                c,
                &d,
                Instant::now() + Duration::from_millis(1550),
                || true,
            )
        })
        .unwrap();
        eprintln!("LARK A2 components: {:?}", reading.batteries);
        assert_eq!(reading.batteries.len(), 2);
        assert!(
            reading
                .batteries
                .iter()
                .all(|c| c.online == (0..=100).contains(&c.percent))
        );
    }

    use std::collections::VecDeque;
    #[derive(Default)]
    struct Mock {
        monitored: bool,
        opens: usize,
        snapshots: Vec<u8>,
        counters: sequence::Counters,
        sends: Vec<Vec<u8>>,
        incoming: VecDeque<Vec<u8>>,
        passive: VecDeque<Vec<u8>>,
    }
    impl Transport for Mock {
        fn input_snapshot(&mut self, r: Reply<'_>) -> Result<Option<Vec<u8>>> {
            self.snapshots.push(r.id);
            Ok(self.passive.pop_front())
        }
        fn prepare(&mut self) -> Result<()> {
            self.opens += 1;
            Ok(())
        }
        fn next_serial(&mut self, pair: Product, q: &Query, seed: u8) -> Result<u8> {
            Ok(self.counters.next(pair, q, seed))
        }
        fn prepare_stream(&mut self) -> Result<()> {
            self.prepare()
        }
        fn send(&mut self, q: &Query) -> Result<()> {
            if self.monitored {
                assert!(traffic::io(true));
                ACTIVE.set(true);
            }
            self.sends.push(q.bytes.clone());
            Ok(())
        }
        fn receive(&mut self, _: bool, _: Instant) -> Result<Vec<u8>> {
            self.incoming.pop_front().ok_or(TIMEOUT.into())
        }
        fn fetch(&mut self, r: Reply<'_>) -> Result<Vec<u8>> {
            self.snapshots.push(r.id);
            self.passive.pop_front().ok_or(TIMEOUT.into())
        }
    }
    #[test]
    fn session_transport_matches_unknown_wire_commands_through_wrap_and_reconnect() {
        let (_, mut invoke) = crate::assist::lab_tools("/sessionLab");
        let lab = invoke("cycleLab", json!({})).unwrap();
        let spec = crate::assist::cycle_client::solve_session(&lab);
        let p = profile(&spec.to_string());
        let mut doc =
            json!({"schema":1,"version":1,"rules":[{"id":"session","release":257,"profile":p}]});
        assert!(catalog::parse(&serde_json::to_vec(&doc).unwrap()).is_err());
        doc["rules"][0]["review"] =
            json!({"issue":42,"samples":4,"fingerprint":support_trial::fingerprint(&p).unwrap()});
        let (mut rules, _) = catalog::parse(&serde_json::to_vec(&doc).unwrap()).unwrap();
        let p = rules.remove(0).profile;
        for sample in lab["samples"].as_array().unwrap() {
            let rows = sample["rows"].as_array().unwrap();
            let id = |n: usize| rows[n][3][0].as_u64().unwrap() as u8;
            let caps = Capabilities {
                input: (12, vec![id(1)]),
                output: (4, vec![id(0)]),
                feature: (6, vec![id(4)]),
            };
            let mut io = Mock::default();
            let mut expected = vec![];
            for row in rows {
                let bytes: Vec<u8> = serde_json::from_value(row[3].clone()).unwrap();
                if row[2] == true {
                    io.incoming.push_back(bytes)
                } else {
                    expected.push(bytes)
                }
            }
            let mut ack = None::<Vec<u8>>;
            for poll in 0..4 {
                let frames = p
                    .read_round(
                        &caps,
                        &mut io,
                        Instant::now() + Duration::from_secs(2),
                        || true,
                        ack.as_deref().map(|a| (a, poll)),
                    )
                    .unwrap();
                p.decode_set("mock", &frames).unwrap();
                ack = Some(frames[0].clone());
            }
            // Expired, foreign and revoked sessions must fail before sending.
            for (ack, poll, allowed) in [
                (ack.as_deref().unwrap(), 4, true),
                (&[0u8; 12][..], 1, true),
                (ack.as_deref().unwrap(), 1, false),
            ] {
                assert!(
                    p.read_round(
                        &caps,
                        &mut io,
                        Instant::now() + Duration::from_secs(2),
                        || allowed,
                        Some((ack, poll))
                    )
                    .is_err()
                );
            }
            assert_eq!(io.opens, 1);
            assert!(io.incoming.is_empty());
            assert_eq!(io.sends, expected);
        }
    }

    #[test]
    fn reject_unsafe_session_fields_and_overlapping_writes_before_io() {
        let (_, mut invoke) = crate::assist::lab_tools("/sessionLab");
        let lab = invoke("cycleLab", json!({})).unwrap();
        let spec = crate::assist::cycle_client::solve_session(&lab);
        let slot = &spec["source"]["reports"][1]["query"];
        for (key, value) in [
            ("/query/sessionPolls", json!(1025)),
            ("/reports/1/query/branch/report", json!(2)),
            ("/reports/1/query/branch/otherwise", slot["bytes"].clone()),
            (
                "/reports/1/query/parameters/0/offset",
                slot["sequence"]["offset"].clone(),
            ),
            (
                "/reports/1/query/parameters/0/echo",
                slot["sequence"]["echo"].clone(),
            ),
            ("/reports/1/query/stream/minLength", json!(100000000)),
            (
                "/reports/1/query/stream/index",
                slot["stream"]["length"].clone(),
            ),
            ("/reports/1/query/stream/base", json!(2)),
            ("/batteries/0/report", json!(0)),
            ("/batteries/0/offset", json!(6)),
        ] {
            let mut invalid = spec.clone();
            *invalid["source"].pointer_mut(key).unwrap() = value;
            assert!(parse_profile(&json!({"profile":invalid})).is_err(), "{key}");
        }
    }

    fn caps() -> Capabilities {
        Capabilities {
            input: (4, vec![2, 3]),
            feature: (4, vec![3, 9]),
            output: (4, vec![7]),
        }
    }
    fn reply() -> Vec<u8> {
        vec![2, 161, 75, 33]
    }
    fn status() -> Vec<u8> {
        vec![3, 177, 3, 2]
    }
    fn request() -> Value {
        json!({"type":"output","bytes":[7,32,0,0]})
    }
    fn queried() -> Value {
        let mut v = json!(profile(MULTI));
        v["source"]["query"] = request();
        v["source"]["reports"][0]["type"] = json!("input");
        v["source"]["reports"][0]["query"] = request();
        v
    }
    fn run(p: &Profile, io: &mut Mock) -> Result<Device> {
        p.run_plan(
            "trial",
            &caps(),
            io,
            Instant::now() + Duration::from_secs(1),
            || true,
        )
    }
    #[test]
    fn a_joined_query_counts_one_write_and_needs_every_valid_reply() {
        let id = "test-joined-transport";
        let key = format!("custom:{id}");
        let p = profile(&queried().to_string());
        for complete in [false, true] {
            let _batch = traffic::known(
                (0x7110, 0xAA12),
                &key,
                PowerPolicy {
                    first_reply_extra_ms: 1000,
                    ..Default::default()
                },
            );
            let mut io = Mock {
                monitored: true,
                incoming: VecDeque::from([reply()]),
                ..Default::default()
            };
            if complete {
                io.incoming.push_back(status());
            }
            assert_eq!(measured(id, || run(&p, &mut io)).is_ok(), complete);
            let d = json!(traffic::snapshot(&key).unwrap());
            traffic::forget(Some(&key));
            assert_eq!(io.sends.len(), 1);
            let m = &d["stages"][0];
            assert_eq!(m["stage"], "measurement");
            assert_eq!(m["firstAttempts"], 1);
            assert_eq!(m["firstResponses"], u64::from(complete));
            assert_eq!(m["firstTimeouts"], u64::from(!complete));
            assert_eq!(m["firstReplyExtraMs"], 0);
            assert_eq!(m["retries"], 0);
        }
    }
    #[test]
    fn library_override_uses_the_personal_query_and_parts_without_touching_hardware() {
        let mut doc = queried();
        let source = &mut doc["source"];
        source["libraryRule"] = json!("3434:D030");
        source["vid"] = json!(0x3434);
        source["pid"] = json!(0xd030);
        source["query"]["bytes"][1] = json!(67);
        source["reports"][0]["query"]["bytes"][1] = json!(67);
        source["batteries"][0]["name"] = json!("Desk");
        let rule = profile(&doc.to_string());
        let mut io = Mock {
            incoming: VecDeque::from([status(), reply()]),
            ..Default::default()
        };
        let read = run(&rule, &mut io).unwrap();
        assert_eq!(io.sends, vec![vec![7, 67, 0, 0]]);
        assert_eq!(read.batteries[0].name, "Desk");
        assert_eq!(read.batteries[1].percent, 33);
        let mut state = State::default();
        state
            .apply("save", &json!({"profile":doc,"confirmQuery":true}), |_| {
                Ok(())
            })
            .unwrap();
        assert!(!state.records[0].enabled);
        doc["source"]["pid"] = json!(1);
        assert!(parse_profile(&json!({"profile":doc})).is_err());
    }
    #[test]
    fn one_query_matches_out_of_order_duplicates_and_ignores_unrelated_reports() {
        let p = profile(&queried().to_string());
        let mut io = Mock {
            incoming: VecDeque::from([vec![2, 162, 1, 2], status(), status(), reply()]),
            ..Default::default()
        };
        let d = run(&p, &mut io).unwrap();
        assert_eq!(io.sends, vec![vec![7, 32, 0, 0]]);
        assert_eq!(d.percent, 33);
        assert!(d.charging && d.batteries[1].charging && !d.batteries[0].charging);
        assert_eq!(d.batteries[0].percent, 75);
        // A new poll cannot borrow the missing status from the successful one.
        io.incoming.push_back(reply());
        assert!(run(&p, &mut io).is_err());
        assert_eq!(io.sends.len(), 2);
    }
    fn dependent_profile() -> Value {
        let q = json!({"type":"feature","bytes":[9,64,5,69],"timeoutMs":400,"parameters":[
            {"report":0,"from":2,"offset":2,"echo":2}],"checksum":{"type":"sum8","start":1,"offset":3},"join":true});
        json!({"name":"Unlisted kit","kind":"other","intervalSec":30,"source":{
            "vid":4660,"pid":49154,"type":"input","usagePage":65281,"usage":1,"reportId":2,"length":4,
            "query":{"type":"output","bytes":[7,22,0,0],"initialize":true,"timeoutMs":400},"prefix":[160],
            "reports":[
                {"type":"input","reportId":3,"length":4,"prefix":[201,0],"prefixMask":[255,0],"query":q},
                {"type":"input","reportId":3,"length":4,"prefix":[202,0],"prefixMask":[255,0],"query":q}
            ],
            "batteries":[{"name":"Battery","report":1,"offset":3,"mask":65535,"min":0,"max":10000,"encoding":"u16le"}]
        }})
    }

    #[test]
    fn personal_gap_does_not_duplicate_a_multi_report_command() {
        let mut v = dependent_profile();
        v["powerPolicy"] = json!({"mode":"normal","idleIntervalSec":30,"commandGapMs":12});
        let p = profile(&v.to_string());
        let mut io = Mock::default();
        io.incoming.extend([
            vec![2, 160, 5, 0],
            vec![3, 202, 5, 0x1d],
            vec![3, 201, 5, 0x4c],
        ]);
        let start = Instant::now();
        assert_eq!(run(&p, &mut io).unwrap().percent, 75);
        assert!(start.elapsed() >= Duration::from_millis(12));
        assert_eq!(io.sends, [vec![7, 22, 0, 0], vec![9, 64, 5, 69]]);
    }

    #[test]
    fn live_transport_builds_from_fresh_ack_and_reassembles_in_declared_order() {
        let v = dependent_profile();
        let p = profile(&v.to_string());
        let mut io = Mock::default();
        // Bad ACK: the subsequent Feature request must never leave the host.
        io.incoming.push_back(vec![2, 159, 8, 0]);
        assert!(run(&p, &mut io).is_err());
        assert_eq!(io.sends, [vec![7, 22, 0, 0]]);
        for token in [5u8, 250, 0] {
            io.incoming.extend([
                vec![2, 160, token, 0],
                vec![3, 201, token.wrapping_sub(1), 0],
                vec![3, 202, token, 0x1d],
                vec![3, 201, token, 0x4c],
            ]);
            assert_eq!(run(&p, &mut io).unwrap().percent, 75);
            assert_eq!(
                io.sends[io.sends.len() - 2..],
                [
                    vec![7, 22, 0, 0],
                    vec![9, 64, token, token.wrapping_add(64)]
                ]
            );
        }
        assert_eq!(io.opens, 4);
        io.incoming
            .extend([vec![2, 160, 1, 0], vec![3, 202, 1, 0x1d]]);
        assert!(run(&p, &mut io).is_err());
        io.incoming.extend([
            vec![2, 160, 2, 0],
            vec![3, 201, 2, 1],
            vec![3, 201, 2, 2],
            vec![3, 202, 2, 3],
        ]);
        assert!(run(&p, &mut io).is_err());
        let mut bad = dependent_profile();
        for r in bad["source"]["reports"].as_array_mut().unwrap() {
            r["query"]["bytes"][0] = json!(8);
        }
        let mut io = Mock::default();
        assert!(run(&profile(&bad.to_string()), &mut io).is_err());
        assert!(io.sends.is_empty());
    }

    #[test]
    fn third_step_copies_two_bytes_from_different_physical_replies() {
        let mut v = dependent_profile();
        v["source"]["reports"].as_array_mut().unwrap().push(
            json!({"type":"input","reportId":2,"length":4,
            "prefix":[99],"query":{"type":"output","bytes":[7,33,5,29],"timeoutMs":400,
            "parameters":[{"report":0,"from":2,"offset":2},{"report":2,"from":3,"offset":3}]}}),
        );
        v["source"]["batteries"][0]["charge"] = json!({"report":3,"offset":2,"mask":4});
        let p = profile(&v.to_string());
        let mut io = Mock::default();
        io.incoming.extend([
            vec![2, 160, 9, 0],
            vec![3, 201, 9, 0x4c],
            vec![3, 202, 9, 0x1d],
            vec![2, 99, 4, 0],
        ]);
        let d = run(&p, &mut io).unwrap();
        assert_eq!(io.opens, 1);
        assert!(d.charging);
        assert_eq!(
            io.sends,
            [vec![7, 22, 0, 0], vec![9, 64, 9, 73], vec![7, 33, 9, 29]]
        );
    }

    #[test]
    fn reject_unsafe_references_before_transport() {
        for (path, n) in [
            ("/parameters/0/report", 1),
            ("/parameters/0/from", 0),
            ("/parameters/0/from", 4),
            ("/parameters/0/offset", 1),
            ("/parameters/0/echo", 1),
            ("/parameters/0/echo", 0),
            ("/checksum/offset", 2),
            ("/checksum/start", 3),
            ("/bytes/3", 77),
        ] {
            let mut v = dependent_profile();
            for r in v["source"]["reports"].as_array_mut().unwrap() {
                *r["query"].pointer_mut(path).unwrap() = json!(n);
            }
            assert!(parse_profile(&json!({"profile":v})).is_err(), "{path}");
        }
        let mut v = dependent_profile();
        v["source"]["batteries"][0]["report"] = json!(2);
        assert!(parse_profile(&json!({"profile":v})).is_err());
    }

    #[test]
    fn archived_trial_survives_new_flow_and_mock_checks_both_echo_bytes() {
        let raw = include_str!(
            "../../../tests/fixtures/device-trials/BatteryHub-7-b1c23d6acfab92d0.json"
        );
        // Installing a flow for the same collection must not strand older
        // personal files or change the receipt already shared on GitHub.
        let archived: Profile = serde_json::from_str(raw).unwrap();
        assert_eq!(archived.ids(), (0x17EF, 0x627F));
        assert!(
            support_trial::fingerprint(&archived)
                .unwrap()
                .starts_with("b1c23d6acfab92d0")
        );
        let checked = command("trialProfile", json!({"json":raw})).unwrap();
        assert_eq!(
            checked["fingerprint"],
            support_trial::fingerprint(&archived).unwrap()
        );
        assert_eq!(command("trialProfile", checked.clone()).unwrap(), checked);
        let imported = parse_personal(&json!({"json":raw}), true).unwrap();
        assert_eq!(imported.layout().library_rule.as_deref(), Some("17EF:627F"));
        assert_eq!(json!(imported), checked["profile"]);
        let state = decode_store(
            json!([{"id":"ab","profile":archived,"enabled":true}])
                .to_string()
                .as_bytes(),
        )
        .unwrap();
        assert_eq!(state.records[0].profile, imported);
        assert!(state.records[0].enabled);
        let mut different = json!(archived);
        different["source"]["usage"] = json!("0093");
        assert!(parse_personal(&json!({"profile":different}), true).is_err());
        let mut mock: Value = serde_json::from_str(raw).unwrap();
        mock["source"]["pid"] = json!("6280");
        let checked = command("trialProfile", json!({"profile":mock})).unwrap();
        let p = parse_profile(&checked).unwrap();
        assert_eq!(p.ids(), (0x17EF, 0x6280));
        let caps = Capabilities {
            input: (64, vec![4]),
            output: (64, vec![4]),
            feature: (0, vec![]),
        };
        let frame = |lo, hi, level, state| {
            let mut bytes = vec![0; 64];
            bytes[..10].copy_from_slice(&[4, lo, hi, 0x1A, 2, 0, 0, 0, level, state]);
            bytes
        };
        let mut io = Mock {
            incoming: VecDeque::from([
                frame(2, 0, 99, 0), // wrong low byte
                frame(1, 0, 72, 0),
                frame(1, 0, 99, 0), // stale high byte
                frame(1, 1, 74, 1),
                frame(1, 2, 75, 2),
            ]),
            ..Default::default()
        };
        let read = |io: &mut Mock, caps: &Capabilities| {
            p.run_plan(
                "trial",
                caps,
                io,
                Instant::now() + Duration::from_secs(1),
                || true,
            )
        };
        for (i, (percent, charging)) in [(72, false), (74, true), (75, true)]
            .into_iter()
            .enumerate()
        {
            let d = read(&mut io, &caps).unwrap();
            assert_eq!((d.percent, d.charging), (percent, charging));
            assert_eq!(io.sends[i], frame(1, i as u8, 0, 0));
        }
        let wrong_id = Capabilities {
            output: (64, vec![5]),
            ..caps
        };
        assert!(read(&mut io, &wrong_id).is_err());
        assert_eq!(io.sends.len(), 3);
    }

    fn sequenced_pair() -> Profile {
        let query = json!({"type":"output","bytes":[7,32,255,31],"sequence":{
            "offset":2,"echo":2,"checksum":{"type":"sum8","start":1,"offset":3}
        }});
        let v = json!({"name":"Receiver","intervalSec":30,"kind":"other","source":{
            "vid":4660,"pid":49154,"type":"input","usagePage":65281,"usage":1,
            "reportId":2,"length":4,"prefix":[161,0],"prefixMask":[255,0],"query":query,
            "reports":[{"type":"input","reportId":3,"length":4,
                "prefix":[177,0],"prefixMask":[255,0],"query":query}],
            "batteries":[
                {"name":"A","report":0,"offset":3,"mask":255,"min":0,"max":100},
                {"name":"B","report":1,"offset":3,"mask":255,"min":0,"max":100}
            ]
        }});
        profile(&v.to_string())
    }

    #[test]
    fn shared_sequence_replay_requires_a_single_echo_across_all_parts() {
        let p = sequenced_pair();
        for seq in [0, 255u8] {
            let mut parts = [[2, 161, seq, 77], [3, 177, seq, 20]];
            assert_eq!(p.decode_set("mock", &parts).unwrap().batteries.len(), 2);
            parts[1][2] = seq.wrapping_add(1);
            assert!(p.decode_set("mock", &parts).is_err());
        }
    }

    #[test]
    fn sequenced_parts_reject_conflicting_duplicates_without_resending() {
        let p = sequenced_pair();
        let mut io = Mock::default();
        io.incoming.extend([
            vec![2, 161, 255, 76],
            vec![2, 161, 255, 12],
            vec![3, 177, 255, 60],
        ]);
        assert!(run(&p, &mut io).is_err());
        assert_eq!(io.sends.len(), 1);
        io.incoming.extend([
            vec![3, 177, 0, 31],
            vec![3, 177, 0, 31],
            vec![2, 161, 0, 85],
        ]);
        let row = run(&p, &mut io).unwrap();
        assert_eq!(
            (row.batteries[0].percent, row.batteries[1].percent),
            (85, 31)
        );
        assert_eq!(io.sends.len(), 2);
    }

    #[test]
    fn sequence_updates_checksum_wraps_and_rejects_stale_echoes() {
        let mut v = json!({"name":"Receiver","intervalSec":30,"kind":"other","source":{
            "vid":4660,"pid":49154,"type":"input","usagePage":65281,"usage":1,"reportId":2,"length":4,
            "prefix":[161,0],"prefixMask":[255,0],"offset":3,"mask":255,"min":0,"max":100,
            "query":{"type":"output","bytes":[7,32,255,31],"sequence":{"offset":2,"echo":2,
                "checksum":{"type":"sum8","start":1,"offset":3}}}
        }});
        let p = profile(&v.to_string());
        let mut io = Mock {
            incoming: VecDeque::from([
                vec![2, 161, 254, 5],
                vec![2, 161, 255, 62],
                vec![2, 161, 255, 5],
                vec![2, 161, 0, 58],
            ]),
            ..Default::default()
        };
        assert_eq!(run(&p, &mut io).unwrap().percent, 62);
        assert_eq!(run(&p, &mut io).unwrap().percent, 58);
        assert_eq!(io.sends, [vec![7, 32, 255, 31], vec![7, 32, 0, 32]]);
        io.incoming.push_back(vec![2, 161, 0, 58]);
        assert!(run(&p, &mut io).is_err());
        for (path, value) in [
            ("/sequence/offset", 1),
            ("/sequence/offset", 4),
            ("/sequence/echo", 1),
            ("/sequence/echo", 0),
            ("/sequence/checksum/start", 3),
            ("/sequence/checksum/offset", 2),
            ("/bytes/3", 99),
        ] {
            let mut bad = v.clone();
            *bad["source"]["query"].pointer_mut(path).unwrap() = json!(value);
            assert!(parse_profile(&json!({"profile":bad})).is_err());
        }
        v["source"]["query"]["sequence"]["checksum"]["type"] = json!("negSum8");
        v["source"]["query"]["bytes"][3] = json!(225);
        profile(&v.to_string());
    }
    #[test]
    fn masked_headers_route_shared_ids_without_accepting_ambiguous_frames() {
        let mut v = queried();
        let s = &mut v["source"];
        s["length"] = json!(6);
        s["prefix"] = json!([161, 0, 1]);
        s["prefixMask"] = json!([255, 0, 255]);
        let extra = &mut s["reports"][0];
        extra["reportId"] = json!(2);
        extra["length"] = json!(6);
        extra["prefix"] = json!([161, 0, 2]);
        extra["prefixMask"] = json!([255, 0, 255]);
        for (i, part) in s["batteries"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            part["offset"] = json!(4 + i);
            part["online"]["offset"] = json!(4);
            part["charge"]["offset"] = json!(5);
        }
        let p = profile(&v.to_string());
        for counter in [0, 18, 255] {
            let a = [2, 161, counter, 1, 75, 33];
            let b = [2, 161, 31, 2, 3, 2];
            let d = p.decode_set("mock", &[a, b]).unwrap();
            assert_eq!(d.percent, 33);
            assert!(d.batteries[1].charging);
            assert!(p.decode_set("mock", &[b, a]).is_err());
        }
        for mask in [
            json!([255]),
            json!([0, 0, 0]),
            json!([255, 12, 255]),
            json!([255, 0, 240]),
        ] {
            let mut bad = v.clone();
            bad["source"]["prefixMask"] = mask;
            assert!(parse_profile(&json!({"profile":bad})).is_err());
        }
        v["source"]["prefix"] = json!([161, 0, 0]);
        v["source"]["prefixMask"] = json!([255, 0, 0]);
        assert!(parse_profile(&json!({"profile":v})).is_err());
    }
    #[test]
    fn shared_id_distinguishes_prefixes_and_rejects_overlapping_matches() {
        let mut v = queried();
        v["source"]["reports"][0]["reportId"] = json!(2);
        let p = profile(&v.to_string());
        let mut io = Mock {
            incoming: VecDeque::from([vec![2, 177, 3, 2], reply()]),
            ..Default::default()
        };
        assert_eq!(run(&p, &mut io).unwrap().percent, 33);
        v["source"]["reports"][0]["prefix"] = json!([161]);
        assert!(parse_profile(&json!({"profile":v})).is_err());
    }
    #[test]
    fn passive_multiplexed_input_uses_one_stream_with_no_command_or_stale_slots() {
        let mut v = json!(profile(MULTI));
        v["source"]["reports"][0]["type"] = json!("input");
        v["source"]["reports"][0]["reportId"] = json!(2);
        let p = profile(&v.to_string());
        let mut io = Mock {
            incoming: VecDeque::from([
                vec![2, 177, 3, 2],
                vec![2, 177, 3, 0],
                vec![2, 160, 0, 0],
                reply(),
            ]),
            ..Default::default()
        };
        let reading = run(&p, &mut io).unwrap();
        assert_eq!(reading.percent, 33);
        assert!(reading.batteries[1].charging);
        io.incoming.push_back(reply());
        assert!(run(&p, &mut io).is_err());
        assert!(io.sends.is_empty());
        v["source"]["reports"][0]["prefix"] = json!([]);
        assert!(parse_profile(&json!({"profile":v})).is_err());
    }
    #[test]
    fn multiplexed_passive_ids_accept_interleaved_frames_without_reopening() {
        let mut v = json!(profile(MULTI));
        let source = &mut v["source"];
        source["reports"] = json!([
            {"type":"input","reportId":2,"length":4,"prefix":[162]},
            {"type":"input","reportId":3,"length":4,"prefix":[177]},
            {"type":"input","reportId":3,"length":4,"prefix":[178]}
        ]);
        source["batteries"] =
            json!((0..4).map(|i| json!({
            "name":format!("Cell {i}"),"report":i,"offset":2,"mask":255,"min":0,"max":100
        })).collect::<Vec<_>>());
        let p = profile(&v.to_string());
        let mut io = Mock {
            incoming: VecDeque::from([
                vec![3, 178, 65, 0],
                vec![2, 161, 77, 0],
                vec![3, 177, 0, 0],
                vec![2, 162, 83, 0],
            ]),
            ..Default::default()
        };
        let row = run(&p, &mut io).unwrap();
        assert_eq!(
            row.batteries.iter().map(|b| b.percent).collect::<Vec<_>>(),
            [77, 83, 0, 65]
        );
        assert!(io.sends.is_empty() && io.passive.is_empty());
        assert_eq!(io.opens, 1);
        io.incoming.extend([
            vec![3, 177, 82, 0],
            vec![2, 161, 99, 0],
            vec![2, 162, 90, 0],
        ]);
        assert!(run(&p, &mut io).is_err());
    }
    #[test]
    fn reverse_singleton_interrupts_share_a_stream_only_when_snapshots_are_unavailable() {
        let mut v = json!(profile(MULTI));
        v["source"]["reports"][0]["type"] = json!("input");
        let p = profile(&v.to_string());
        for snapshots in 0..=2 {
            let mut io = Mock {
                incoming: VecDeque::from([status(), reply()]),
                passive: [reply(), status()].into_iter().take(snapshots).collect(),
                ..Default::default()
            };
            assert_eq!(run(&p, &mut io).unwrap().percent, 33);
            assert_eq!(io.snapshots, [2, 3]);
            assert_eq!(io.opens, usize::from(snapshots < 2));
            assert!(io.sends.is_empty());
            if snapshots == 2 {
                assert_eq!(io.incoming.len(), 2);
            }
        }
    }
    #[test]
    fn multiplexed_input_keeps_an_early_singleton_interrupt_without_extra_reads() {
        let mut v = json!(profile(MULTI));
        let source = &mut v["source"];
        source["reports"] = json!([
            {"type":"input","reportId":2,"length":4,"prefix":[162]},
            {"type":"input","reportId":3,"length":4,"prefix":[177]}
        ]);
        source["batteries"] =
            json!((0..3).map(|i| json!({
            "name":format!("Cell {i}"),"report":i,"offset":2,"mask":255,"min":0,"max":100
        })).collect::<Vec<_>>());
        let p = profile(&v.to_string());
        let mut io = Mock {
            incoming: VecDeque::from([vec![3, 177, 50, 0], vec![2, 162, 34, 0], reply()]),
            ..Default::default()
        };
        let d = run(&p, &mut io).unwrap();
        assert_eq!(
            d.batteries.iter().map(|b| b.percent).collect::<Vec<_>>(),
            [75, 34, 50]
        );
        assert_eq!(io.opens, 1);
        assert_eq!(io.snapshots, [3]);
        assert!(io.sends.is_empty());
    }
    #[test]
    fn mixed_command_plan_never_snapshots_a_multiplexed_id_or_reorders_queries() {
        let mut v = json!(profile(MULTI));
        let source = &mut v["source"];
        source["reports"] = json!([
            {"type":"input","reportId":3,"length":4,"prefix":[177],"query":request()},
            {"type":"input","reportId":2,"length":4,"prefix":[162]}
        ]);
        source["batteries"] =
            json!((0..3).map(|i| json!({
            "name":format!("Cell {i}"),"report":i,"offset":2,"mask":255,"min":0,"max":100
        })).collect::<Vec<_>>());
        let p = profile(&v.to_string());
        let mut io = Mock {
            incoming: VecDeque::from([vec![2, 162, 34, 0], reply(), vec![3, 177, 50, 0]]),
            ..Default::default()
        };
        let d = run(&p, &mut io).unwrap();
        assert_eq!(
            d.batteries.iter().map(|b| b.percent).collect::<Vec<_>>(),
            [75, 50, 34]
        );
        assert_eq!(io.opens, 2);
        assert!(io.snapshots.is_empty());
        assert_eq!(io.sends, [vec![7, 32, 0, 0]]);
    }
    #[test]
    fn snapshots_and_interrupt_fallback_have_distinct_activity() {
        let id = "energy-snapshot-fallback";
        let key = format!("custom:{id}");
        let get = || {
            snapshot_request(true);
            Ok(Device::default())
        };
        measured(id, get).unwrap();
        assert!(crate::energy::uses_input_snapshot(&key));
        measured(id, || {
            snapshot_request(true);
            interrupt_fallback();
            Ok(Device::default())
        })
        .unwrap();
        assert!(!crate::energy::uses_input_snapshot(&key));
        measured(id, || Ok(Device::default())).unwrap();
        assert!(measured(id, || Err("missing".into())).is_err());
        assert!(
            measured(id, || {
                snapshot_request(false);
                Err("unavailable".into())
            })
            .is_err()
        );
        let r = crate::energy::report(&key).unwrap();
        assert_eq!(r["active"], 3);
        assert_eq!(r["passive"], 2);
        assert_eq!(r["failed"], 1);
    }
    #[test]
    fn passive_input_and_feature_read_on_one_collection_without_any_send() {
        let mut io = Mock {
            passive: VecDeque::from([reply(), status()]),
            ..Default::default()
        };
        assert_eq!(run(&profile(MULTI), &mut io).unwrap().percent, 33);
        assert_eq!(io.snapshots, [2, 3]);
        assert_eq!(io.opens, 0);
        assert!(io.sends.is_empty());
    }
    #[test]
    fn distinct_queries_can_use_output_and_feature_in_the_same_cycle() {
        let mut v = json!(profile(MULTI));
        v["source"]["query"] = request();
        v["source"]["reports"][0]["query"] = json!({"type":"feature","bytes":[9,3,0,0]});
        let mut io = Mock {
            incoming: VecDeque::from([reply()]),
            passive: VecDeque::from([status()]),
            ..Default::default()
        };
        let d = run(&profile(&v.to_string()), &mut io).unwrap();
        assert_eq!(d.percent, 33);
        assert_eq!(io.sends, [vec![7, 32, 0, 0], vec![9, 3, 0, 0]]);
        v["source"]["query"]["timeoutMs"] = json!(1000);
        assert!(parse_profile(&json!({"profile":v})).is_err());
    }
    #[test]
    fn validate_every_destination_before_first_send_and_honor_expiry() {
        let p = profile(&queried().to_string());
        let mut io = Mock::default();
        let time = Instant::now() + Duration::from_secs(1);
        let mut invalid = caps();
        invalid.input.1.pop();
        assert!(
            p.run_plan("trial", &invalid, &mut io, time, || true)
                .is_err()
        );
        invalid = caps();
        invalid.output.1.clear();
        assert!(
            p.run_plan("trial", &invalid, &mut io, time, || true)
                .is_err()
        );
        invalid = caps();
        invalid.output.0 = 3;
        assert!(
            p.run_plan("trial", &invalid, &mut io, time, || true)
                .is_err()
        );
        assert!(
            p.run_plan("trial", &caps(), &mut io, time, || false)
                .is_err()
        );
        assert!(
            p.run_plan("trial", &caps(), &mut io, Instant::now(), || true)
                .is_err()
        );
        let first = std::cell::Cell::new(true);
        assert!(
            p.run_plan("trial", &caps(), &mut io, time, || first.replace(false))
                .is_err()
        );
        assert!(io.sends.is_empty());
    }
    #[test]
    fn command_requires_exact_review_and_cannot_use_unsigned_import_consent() {
        let v = queried();
        let p = profile(&v.to_string());
        let mut data = json!({"profile":v,"confirm":true});
        assert!(p.require_query_consent(&data).is_err());
        data["confirmQuery"] = json!(true);
        assert!(p.require_query_consent(&data).is_ok());
        data["profile"]["source"]["query"]["bytes"][1] = json!(19);
        assert!(p.require_query_consent(&data).is_err());
        let doc =
            json!({"schema":1,"version":1,"rules":[{"id":"no-sends","release":1,"profile":p}]});
        assert!(validate_library(&serde_json::to_vec(&doc).unwrap()).is_err());
        let mut state = State::default();
        state
            .apply(
                "save",
                &json!({"profile":v,"enabled":true,"confirmQuery":true}),
                |_| Ok(()),
            )
            .unwrap();
        let r = state.records[0].clone();
        assert!(!r.enabled);
        state.verified.insert(r.id.clone());
        let mut attempt = json!({"id":r.id,"enabled":true,"confirm":true,"profile":v});
        assert!(state.replace("toggle", &attempt).is_err());
        attempt["confirmQuery"] = json!(true);
        assert!(state.replace("toggle", &attempt).unwrap()[0].enabled);
    }
    #[test]
    fn active_lark_rule_keeps_the_native_identity_transport_and_timeout() {
        let mut v = json!(profile(LARK));
        v["source"]["query"]["timeoutMs"] = json!(600);
        v["source"].as_object_mut().unwrap().remove("connection");
        v["source"]["batteries"][0]["name"] = json!("Host");
        let rule = PollOverride(profile(&v.to_string()));
        assert_eq!(rule.timeout(), 600);
        let mut sample = [0u8; 64];
        sample[..14].copy_from_slice(&[0x55, 0xbb, 0xdd, 0x10, 0x80, 0, 16, 1, 0, 96, 0, 0, 0, 2]);
        let device = rule.decode(&sample, "lark:a2:physical").unwrap();
        assert_eq!(device.key, "lark:a2:physical");
        assert_eq!(device.via, "2.4 GHz");
        assert_eq!(device.batteries[0].name, "Host");
        assert_eq!(device.detail, "3547:0411");
        assert_eq!(device.percent, 96);
        sample[6] = 15;
        assert!(rule.decode(&sample, "lark:a2:physical").is_none());
    }
    #[test]
    fn camera_and_other_lark_commands_always_rejected() {
        let p = profile(LARK);
        let mut raw = json!(p);
        raw["source"]["pid"] = json!(0x0412);
        assert!(parse_profile(&json!({"profile":raw})).is_err());
        for (key, value) in [
            ("length", json!(63)),
            ("type", json!("feature")),
            ("usage", json!(2)),
            ("prefix", json!([])),
            ("reportId", json!(1)),
        ] {
            let mut v = json!(p);
            v["source"][key] = value;
            assert!(parse_profile(&json!({"profile":v})).is_err());
        }
        for i in [0, 1, 3, 4, 63] {
            let mut v = json!(p);
            v["source"]["query"]["bytes"][i] = json!(1);
            assert!(parse_profile(&json!({"profile":v})).is_err());
        }
    }
}
