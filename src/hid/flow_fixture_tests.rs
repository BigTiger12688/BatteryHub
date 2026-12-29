//! Offline, data-only regression cases for the same rules used by the HID reader.
//! No handles, device writes or user data. The vectors are not bundled with the app.
use super::*;
use std::{fs, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Replay {
    id: String,
    kind: String,
    #[serde(default)]
    flow: usize,
    evidence: String,
    layout: Layout,
    #[serde(default)]
    reject_layouts: Vec<Layout>,
    #[serde(default)]
    product: Option<String>,
    #[serde(default)]
    release: Option<String>,
    queries: Vec<Query>,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    interface: i32,
    usage: String,
    sizes: [u16; 3],
}

impl Layout {
    fn matches(&self, flow: &Flow) -> bool {
        let (page, usage) = self.usage.split_once(':').unwrap();
        flow.matches_layout(self.interface, hex_word(page), hex_word(usage), self.sizes)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    replies: Vec<String>,
    expect: Outcome,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    op: Op,
    bytes: String,
    #[serde(default, rename = "padOutput")]
    pad_output: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
enum Outcome {
    Reject,
    Reading { percent: i32, charging: bool },
}

fn hex_word(s: &str) -> u16 {
    assert_eq!(s.len(), 4);
    u16::from_str_radix(s, 16).unwrap()
}

fn bytes(s: &str) -> Vec<u8> {
    s.split_ascii_whitespace()
        .map(|b| {
            assert_eq!(b.len(), 2);
            u8::from_str_radix(b, 16).unwrap()
        })
        .collect()
}

fn check_case(flow: &Flow, queries: &[Query], case: Case) {
    let name = &case.name;
    assert!(
        !case.replies.is_empty() && case.replies.len() <= queries.len(),
        "{name}"
    );
    let mut exchanges = queries.iter().zip(case.replies);
    let result = flow.execute(|step, request, _, accept| {
        let (query, reply) = exchanges
            .next()
            .unwrap_or_else(|| panic!("{name}: unexpected request"));
        assert_eq!(step.op, query.op, "{name}");
        assert_eq!(step.pad_output, query.pad_output, "{name}");
        assert_eq!(request, bytes(&query.bytes), "{name}");
        let reply = bytes(&reply);
        (step.op == Op::Send || accept(&reply)).then_some(reply)
    });
    assert!(exchanges.next().is_none(), "{name}: exchanges left over");
    match case.expect {
        Outcome::Reject => assert!(result.is_none(), "{name}"),
        Outcome::Reading { percent, charging } => {
            let d = result.unwrap_or_else(|| panic!("{name}: missing reading"));
            assert!(d.connected && !d.asleep, "{name}");
            assert_eq!((d.percent, d.charging), (percent, charging), "{name}");
        }
    }
}

#[test]
fn library_replays_use_the_real_decoder_without_device_io() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hid-replays");
    let files = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|file| file.extension().is_some_and(|ext| ext == "json"))
        .collect::<std::collections::BTreeSet<_>>();
    assert!(!files.is_empty());
    for file in files {
        let r: Replay = serde_json::from_slice(&fs::read(&file).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let rules = engine::BASE.configs.load(&r.id).unwrap();
        let flow = &rules.flows[r.flow];
        assert_eq!(flow.kind, r.kind, "{}", r.id);
        assert_eq!(flow.steps.len(), r.queries.len(), "{}", r.id);
        assert!(flow.valid() && r.layout.matches(flow), "{}", r.id);
        for other in r.reject_layouts {
            assert!(!other.matches(flow), "{}", r.id);
        }
        if let Some(product) = r.product {
            assert!(flow.alias(&product).is_some(), "{}", r.id);
        }
        if let Some(release) = r.release {
            assert_eq!(flow.release, Some(hex_word(&release)), "{}", r.id);
        }
        assert!(!r.evidence.trim().is_empty());
        assert!(
            r.cases
                .iter()
                .any(|c| matches!(c.expect, Outcome::Reading { .. }))
        );
        assert!(r.cases.iter().any(|c| matches!(c.expect, Outcome::Reject)));
        for case in r.cases {
            check_case(flow, &r.queries, case);
        }
    }
}
