//! Admission checks for exact new device rules in an authenticated catalog.
//! The signed document is checked once on activation. No query, discovery,
//! personal override or device enumeration is involved in this decision.
use super::{Adapter, BTreeSet, Config, Snapshot};
use crate::hid::{custom::valid_label, models, profile_policy, vendor::Radio};

impl Snapshot {
    /// Validate the complete local set of templates, never a global fallback
    /// with the same name. The number of templates is bounded by Config.
    fn extension_wires(&self, id: &str, c: &Config) -> bool {
        c.reports.iter().collect::<BTreeSet<_>>().len() == c.reports.len()
            && c.reports.iter().all(|key| {
                valid_label(key, 128)
                    && self.wire(id, key).is_some_and(|wire| {
                        wire.collection.0 >= 0xff00
                            && wire.request.len() <= 1024
                            && (1..=24).contains(&wire.frames.len())
                            && wire.frames.iter().all(|frame| frame.valid())
                    })
            })
    }

    pub(super) fn audio_priorities_preserved(&self, base: &Self) -> bool {
        // The first matching audio rule owns the session. A downloaded
        // route may only follow every bundled one, with a new exact name.
        let mut seen = BTreeSet::new();
        for (&rank, id) in &self.audio_index {
            let Some(src) = self
                .configs
                .get(id)
                .and_then(|c| c.flows.first())
                .and_then(|f| f.source())
            else {
                return false;
            };
            if base.audio_index.get(&rank) == Some(id) {
                seen.extend(src.audio_names());
            } else if base
                .audio_index
                .last_key_value()
                .is_some_and(|(&last, _)| rank <= last)
                || src.audio_names().any(|name| !seen.insert(name))
            {
                return false;
            }
        }
        true
    }

    fn audio_extension(&self, id: &str, c: &Config) -> bool {
        let (Some(a), [flow]) = (self.adapters.get(id), c.flows.as_slice()) else {
            return false;
        };
        (1..=80).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && id.starts_with(|c: char| c.is_ascii_lowercase())
            && a.adapter == "Windows"
            && valid_label(&a.name, 128)
            && a.shared.is_none()
            && a.poll.is_none()
            && a.pair.is_none()
            && c.wireless.is_none()
            && c.radio.is_none()
            && c.notification.is_none()
            && c.reports.is_empty()
            && c.endpoints.is_empty()
            && c.transactions.is_empty()
            && flow.audio_extension(id)
    }

    pub(super) fn extension(&self, id: &str, c: &Config) -> bool {
        let Some(pair) = models::pair(id) else {
            return self.audio_extension(id, c);
        };
        if matches!(pair.0, 0 | 65535)
            || matches!(pair.1, 0 | 65535)
            || profile_policy::reserved(pair)
            || !c.transactions.is_empty()
            || !c.valid()
            || !self.extension_wires(id, c)
        {
            return false;
        }
        let Some(a) = self.adapters.get(id) else {
            // Native bindings are also checked against the model registry.
            return !c.reports.is_empty()
                && c.flows.is_empty()
                && c.radio.is_none()
                && c.notification.is_none()
                && (!c.endpoints.is_empty()
                    || c.wireless
                        .as_ref()
                        .is_some_and(|w| w.discovery.is_none() && !w.routes.is_empty()));
        };

        if !valid_label(&a.name, 96)
            || !valid_label(&a.adapter, 96)
            || a.shared.as_ref().is_some_and(|name| !valid_label(name, 96))
            || c.wireless.is_some()
            || !c.flows.iter().all(crate::hid::flow::Flow::exact_hid)
            || !c.endpoints.iter().all(|e| e.extension_route(&c.flows))
        {
            return false;
        }
        self.adapter_extension(pair.1, a, c)
    }

    fn adapter_extension(&self, pid: u16, a: &Adapter, c: &Config) -> bool {
        // A single receiver must not acquire two independent monitoring
        // loops. Endpoints may delegate to matching, already-validated flows.
        match (&a.poll, &c.notification, c.radio.as_deref()) {
            (Some(spec), None, None) => {
                a.pair.is_none()
                    && spec.exclude.is_empty()
                    && c.flows.is_empty()
                    && c.endpoints.is_empty()
                    && c.reports
                        .first()
                        .and_then(|k| self.wire(&a.id, k))
                        .is_some_and(|wire| spec.fits(c, &wire))
            }
            (None, Some(n), None) => {
                c.flows.is_empty()
                    && c.endpoints.is_empty()
                    && c.reports.len() == 1
                    && self.wire(&a.id, &c.reports[0]).is_some_and(|wire| {
                        n.extension_route(pid, a.pair.as_ref(), wire.request.len())
                    })
            }
            (None, None, Some(Radio::Channels(_))) => {
                a.pair.is_none()
                    && c.flows.is_empty()
                    && c.endpoints.is_empty()
                    && !c.reports.is_empty()
            }
            (None, None, None) => {
                a.pair.is_none()
                    && if c.endpoints.is_empty() {
                        c.reports.is_empty() && !c.flows.is_empty()
                    } else {
                        !c.reports.is_empty()
                    }
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::engine::BASE;
    use serde_json::{Value, json};

    // Build a full wire document from the fixture, with no registry entry
    // for it in the "installed" snapshot. Use the same compact file index
    // and the same per-device template resolution as catalog activation.
    fn row(id: &str) -> Value {
        let mut item = BASE.adapters[id].clone();
        item.config = BASE.configs.load(id).unwrap();
        item.templates = item
            .config
            .reports
            .iter()
            .map(|k| (k.clone(), BASE.wire(id, k).unwrap()))
            .collect();
        serde_json::to_value(item).unwrap()
    }
    fn incoming(value: Value) -> Option<Snapshot> {
        let mut a: Adapter = serde_json::from_value(value).ok()?;
        let mut proposed = Snapshot::default();
        proposed.register(&a.id, std::mem::take(&mut a.templates));
        proposed
            .insert(&a.id, &mut a.config, a.shared.clone(), |_| Ok(()))
            .ok()?;
        proposed.adapters.insert(a.id.clone(), a);
        Some(proposed)
    }
    fn admits(value: Value) -> bool {
        incoming(value).is_some_and(|new| new.check_against(&Snapshot::default()))
    }

    #[test]
    fn signed_hid_extensions_are_independent_of_the_bundled_product_list() {
        for id in [
            "24AE:144A",
            "24AE:464A",
            "0B05:1D6A",
            "3434:D024",
            "3434:0233",
            "0171:0419",
            "373B:1325",
            "047D:80D6",
            "258A:0193",
            "1B1C:0A40",
            "0ECB:214B",
            "1D57:FA50",
            "260D:0037",
            "248A:FF10",
            "373B:1278",
        ] {
            let proposed = incoming(row(id)).unwrap();
            assert!(proposed.check_against(&Snapshot::default()), "{id}");
            assert!(proposed.check_against(&proposed), "{id}");
            assert!(proposed.configs.load(id).is_some());
        }
        let mut next = row("0B05:1D6A");
        next["id"] = json!("F9AD:BEA1");
        next["config"]["radio"]["channels"][0]["canonical"] = json!("BEA1");
        assert!(admits(next));
    }
    #[test]
    fn extension_cannot_lend_a_template_or_claim_a_peer_or_system_transport() {
        let mut bad = row("24AE:144A");
        bad["pair"]["receiver"] = json!("0111");
        assert!(!admits(bad));
        let mut bad = row("24AE:144A");
        bad["config"]["notification"]["trigger"] = json!([1, 6, 9]);
        assert!(!admits(bad));
        let mut bad = row("0B05:1D6A");
        bad["templates"] = json!({});
        assert!(!admits(bad));
        let mut bad = row("0B05:1D6A");
        bad["config"]["flows"] = row("1038:230A")["config"]["flows"].take();
        assert!(!admits(bad));
        let mut bad = row("3434:D024");
        bad["config"]["endpoints"][0]["collection"] = json!([1, 6]);
        assert!(!admits(bad));
        let mut bad = row("373B:1325");
        let base = incoming(bad.clone()).unwrap();
        bad["shared"] = json!("unrelated");
        assert!(!incoming(bad).unwrap().check_against(&base));
        let mut bad = row("flydigi-station");
        bad["id"] = json!("F9AD:0101");
        assert!(!admits(bad));
    }
    fn audio_profile(id: &str, rank: u8, name: &str) -> Value {
        json!({
            "id":id,"adapter":"Windows","name":"Studio headset",
            "config":{"icon":"headset","flows":[{
                "key":id, "name":"Studio headset", "kind":"headset","fixedSteps":true,
                "steps":[{"op":"send","request":[85,0,6,0,0,170],"timeout":1750}],
                "fields":[{"from":[0,0]}],
                "system":{"transport":"rfcomm",
                    "services":["319819ea7f0749038c6a97f95451ff70"],
                    "audio":{"rank":rank,"codec":"miyProperty","exact":true},
                    "names":[name],
                    "polling":{"interval":120,"retry":[60,120],"expiry":360,"clearOnFailure":false}}
            }]}
        })
    }

    #[test]
    fn signed_bluetooth_additions_match_exact_models_with_fixed_reads_only() {
        for id in [
            "beyerdynamic",
            "beyerdynamic-miy",
            "beyerdynamic-bhp",
            "beyerdynamic-gaia",
            "beyerdynamic-verio",
        ] {
            assert!(admits(row(id)), "{id}");
        }
        let profile = audio_profile("studio-wireless", 25, "studio audio 2");
        assert!(admits(profile.clone()));
        for (field, value) in [
            ("/id", json!("F9AB:7432")),
            ("/id", json!("../studio-wireless")),
            ("/config/flows/0/fixedSteps", json!(false)),
            ("/config/flows/0/key", json!("another-route")),
            ("/config/flows/0/steps/0/request/2", json!(9)),
            ("/config/flows/0/system/names", json!(["*"])),
            ("/config/flows/0/system/names", json!(["sample", "sample"])),
            ("/config/flows/0/system/services/0", json!("0")),
            ("/config/flows/0/system/transport", json!("gatt")),
            ("/config/flows/0/system/audio/exact", json!(false)),
            ("/config/flows/0/system/polling/interval", json!(6)),
        ] {
            let mut bad = profile.clone();
            *bad.pointer_mut(field).unwrap() = value;
            assert!(!admits(bad), "{field}");
        }
        let mut bad = profile.clone();
        bad["config"]["flows"][0]["system"]["audio"]["allowAudio"] = json!(true);
        assert!(!admits(bad));
        let mut bad = profile.clone();
        bad["config"]["flows"][0]["steps"][0]["sequence"] = json!([0, 0, 255]);
        assert!(!admits(bad));
        let mut bad = profile;
        bad["config"]["flows"][0]["system"]["serial"] = json!([0, 1, 2, 3, 4]);
        assert!(!admits(bad));
        assert!(!admits(row("flydigi-station")));
    }

    #[test]
    fn new_audio_profiles_do_not_preempt_other_routes_or_share_priority() {
        let installed = audio_profile("first", 20, "studio audio");
        let base = incoming(installed.clone()).unwrap();
        let accepts = |rank, name| {
            let mut proposed = incoming(installed.clone()).unwrap();
            let mut next: Adapter =
                serde_json::from_value(audio_profile("second", rank, name)).unwrap();
            if proposed
                .insert(&next.id, &mut next.config, None, |_| Ok(()))
                .is_err()
            {
                return false;
            }
            proposed.adapters.insert(next.id.clone(), next);
            proposed.check_against(&base)
        };
        assert!(accepts(21, "studio audio 2"));
        assert!(!accepts(20, "studio audio 2"));
        assert!(!accepts(19, "studio audio 2"));
        assert!(!accepts(22, "studio audio"));
    }

    #[test]
    fn extension_needs_a_targeted_report_and_a_private_sibling() {
        for id in ["F9AD:*", "f9ad:1234", "0000:1000", "F9AD:FFFF", "1915:AC0B"] {
            let mut bad = row("1038:230A");
            bad["id"] = json!(id);
            assert!(!admits(bad), "{id}");
        }
        let mut bad = row("258A:0193");
        bad["config"]["flows"][0]["sizes"] = json!([]);
        assert!(!admits(bad));
        let mut bad = row("047D:80D6");
        bad["config"]["flows"][0]["steps"][0]["sendOn"][0] = json!(1);
        assert!(!admits(bad));
        let mut bad = row("0171:0419");
        bad["config"]["flows"][0]["usages"] = json!([5, 6]);
        assert!(!admits(bad));
        let mut bad = row("1038:230A");
        bad["config"]["flows"][0]["steps"][0]["outputOn"] = json!([1, 8]);
        assert!(!admits(bad));
    }
}
