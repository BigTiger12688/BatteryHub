//! Windows transports share the same query builder and battery field decoder.
use super::*;
#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Source {
    pub transport: String,
    pub audio: Option<Audio>,
    pub product: Option<[u16; 2]>,
    pub serial: Option<[u32; 5]>,
    pub exclusive: String,
    pub packet: u16,
    pub frames: Vec<[u16; 3]>,
    pub services: Vec<String>,
    pub prefix: String,
    pub names: Vec<String>,
    pub values: Vec<u32>,
    pub products: Vec<(u16, u16, String)>,
    pub exclude: Vec<[u16; 2]>,
    pub tokens: Vec<(String, String, String, Option<String>)>,
    pub usages: Vec<[u16; 2]>,
}
#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Audio {
    pub rank: u8,
    pub codec: String,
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
    pub legacy: Option<usize>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Negotiation {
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
    pub identity: usize,
    pub levels: usize,
    pub charging: usize,
    pub fallback: usize,
    pub passive: usize,
    pub command_at: usize,
}
impl Audio {
    pub(super) fn valid(&self, steps: &[Step]) -> bool {
        let pair = |i: usize| steps.get(i).is_some_and(|s| s.request.len() == 2);
        self.negotiation.as_ref().is_none_or(|plan| {
            (1..=11000).contains(&plan.budget_ms)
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
        }) && self.reading.as_ref().is_none_or(|r| {
            [r.identity, r.levels, r.charging, r.fallback]
                .iter()
                .all(|&i| steps.get(i).is_some_and(|s| s.request.len() > r.command_at))
                && steps.get(r.passive).is_some_and(|s| s.request.is_empty())
        })
    }
}
pub(crate) fn find_audio<T>(mut test: impl FnMut(&String, &Source) -> Option<T>) -> Option<T> {
    let db = engine::snapshot();
    db.audio_index
        .values()
        .find_map(|id| test(id, db.configs.get(id)?.flows.first()?.source()?))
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
    pub(crate) fn commands(&self) -> Option<Vec<(Vec<u8>, u64, u64)>> {
        self.steps
            .iter()
            .map(|s| Some((s.build(&[])?, s.timeout.into(), s.delay.into())))
            .collect()
    }
}
pub(crate) fn routes(id: &str) -> Vec<Flow> {
    engine::config(id).flows
}
pub(crate) fn source(id: &str) -> Option<Source> {
    engine::snapshot()
        .configs
        .get(id)?
        .flows
        .first()?
        .source()
        .cloned()
}
impl Source {
    pub(crate) fn hardware(&self) -> Option<String> {
        let [vid, pid] = self.product?;
        Some(format!("VID_{vid:04X}&PID_{pid:04X}"))
    }
}
pub(crate) fn query(id: &str, n: usize) -> Option<(Vec<u8>, u64)> {
    let f = routes(id).into_iter().next()?;
    let s = f.steps.get(n)?;
    Some((s.build(&[])?, s.timeout.into()))
}
pub(crate) fn decode(id: &str, r: &[u8]) -> Option<Device> {
    routes(id).into_iter().find_map(|f| f.receive(r))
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
