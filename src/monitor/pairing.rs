//! Keep Bluetooth preferences attached to a peripheral when Windows replaces
//! its container. A name is never sufficient authority for an automatic move.
use super::*;
use crate::windows_devices::pairings::{self, Inventory};

const PENDING: &str = "pairing.pending.json";

#[derive(Default)]
pub(super) struct Links {
    peers: BTreeMap<String, String>,
    pending: Option<Transfer>,
    retired: std::collections::VecDeque<String>,
}

// This association belongs only in known.json. It is deliberately absent
// from Device, the status export, diagnostics, shared rules and UI snapshots.
#[derive(Serialize, Deserialize)]
struct LocalDevice {
    #[serde(flatten)]
    row: Device,
    #[serde(default, rename = "localPeer", skip_serializing_if = "Option::is_none")]
    peer: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Transfer {
    old: String,
    new: String,
}

impl Links {
    pub(super) fn read(dir: &Path) -> (Vec<Device>, Self) {
        let path = dir.join("known.json");
        let mut links = Self::default();
        let Ok(saved) = load::<Vec<LocalDevice>>(&path) else {
            return (load(&path).unwrap_or_default(), links);
        };
        let rows = saved
            .into_iter()
            .map(|d| {
                if let Some(token) = d.peer
                    && crate::idle::container(&d.row.key).is_some()
                    && token.len() == 64
                    && token.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    links.peers.insert(d.row.key.clone(), token);
                }
                d.row
            })
            .collect();
        (rows, links)
    }
    pub(super) fn save(&self, dir: &Path, devices: Vec<Device>) -> io::Result<()> {
        let saved: Vec<_> = devices
            .into_iter()
            .map(|row| LocalDevice {
                peer: self.peers.get(&row.key).cloned(),
                row,
            })
            .collect();
        save(&dir.join("known.json"), &saved)
    }
    pub(super) fn forget(&mut self, key: &str) {
        self.peers.remove(key);
    }
    pub(super) fn finish(&mut self, dir: &Path) {
        if self.pending.is_some() {
            match fs::remove_file(dir.join(PENDING)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => (),
                _ => self.pending = None,
            }
        }
    }
}

impl Settings {
    fn reconnect(&mut self, old: &str, new: &str) {
        if let Some(p) = self.devices.remove(old) {
            self.devices.insert(new.into(), p);
        }
        for key in [&mut self.tray_focus, &mut self.island.focus]
            .into_iter()
            .flatten()
        {
            if key == old {
                *key = new.into();
            }
        }
        let hud = &mut self.game_overlay;
        for ids in [
            &mut self.island.devices,
            &mut hud.devices,
            &mut hud.edge_devices,
        ]
        .into_iter()
        .flatten()
        {
            if ids.iter().any(|k| k == new) {
                ids.retain(|k| k != old);
            } else if let Some(k) = ids.iter_mut().find(|k| *k == old) {
                *k = new.into();
            }
        }
        if self.card_layouts.contains(old)
            && let Ok(mut cards) = serde_json::from_str::<serde_json::Value>(&self.card_layouts)
            && let Some(by_device) = cards.get_mut("byDevice").and_then(|v| v.as_object_mut())
            && let Some(pair) = by_device.remove(old)
        {
            by_device.insert(new.into(), pair);
            self.card_layouts = cards.to_string();
        }
    }
}

impl Monitor {
    fn candidate(&self, inventory: &Inventory, old: &Device, new: &Device) -> bool {
        old.key != new.key
            && !old.connected
            && new.connected
            && old.kind == new.kind
            && !new.name.trim().is_empty()
            && old.name.trim().eq_ignore_ascii_case(new.name.trim())
            && crate::idle::container(&old.key).is_some()
            && !inventory.present(&old.key)
            && inventory.present(&new.key)
            && self.history.distinct_lifetimes(&old.key, &new.key)
    }

    // Matching names make a possible replacement discoverable. If the
    // address rotated or prior releases recorded no proof, only the user
    // can confirm that the two non-overlapping lifetimes are one device.
    pub fn previous_pairings(&self, current: &Device) -> Vec<&str> {
        if self.demo || !current.connected || !current.key.starts_with("bt:") {
            return vec![];
        }
        let Some(inventory) = pairings::latest() else {
            return vec![];
        };
        self.devices
            .iter()
            .filter(|old| self.candidate(&inventory, old, current))
            .map(|old| old.key.as_str())
            .collect()
    }

    pub fn reconnect_pairing(&mut self, old: &str, new: &str) -> bool {
        let Some(target) = self.devices.iter().find(|d| d.key == new) else {
            return false;
        };
        if !self.previous_pairings(target).contains(&old) || !self.start_transfer(old, new) {
            return false;
        }
        self.persist(false);
        self.error.is_none()
    }

    pub(super) fn observe_pairings(&mut self, input: &mut Vec<Device>) {
        if !input.iter().any(|d| d.key.starts_with("bt:")) {
            return;
        }
        if let Some(inventory) = pairings::latest() {
            self.discard_late_reports(&inventory, input);
            self.reconcile_pairings(&inventory, input);
        }
    }

    // A callback already queued by a retired subscription must not recreate
    // its row. A new enumeration of that container always takes precedence.
    fn discard_late_reports(&mut self, inventory: &Inventory, input: &mut Vec<Device>) {
        let retired = &mut self.pairings.retired;
        if !retired.is_empty() {
            retired.retain(|k| !inventory.present(k));
            input.retain(|d| !retired.contains(&d.key));
        }
    }

    fn reconcile_pairings(&mut self, inventory: &Inventory, input: &[Device]) {
        for next in input
            .iter()
            .filter(|d| d.key.starts_with("bt:") && !d.replayed && !d.poll_deferred)
        {
            let Some(peer) = inventory.unique(&next.key) else {
                continue;
            };
            if self
                .pairings
                .peers
                .get(&next.key)
                .is_some_and(|known| known != peer)
            {
                // A container was recycled. Do not link by either address.
                continue;
            }
            if !self.pairings.peers.contains_key(&next.key) {
                self.pairings.peers.insert(next.key.clone(), peer.into());
                self.catalog_dirty = true;
            }
            if !next.connected
                || self.devices.iter().any(|d| d.key == next.key)
                || self.history.last_sample(&next.key).is_some()
                || self.settings.devices.contains_key(&next.key)
                || self.settings.card_layouts.contains(&next.key)
            {
                continue;
            }
            let mut matches = self
                .pairings
                .peers
                .iter()
                .filter(|(key, token)| **key != next.key && token.as_str() == peer);
            let Some((key, _)) = matches.next() else {
                continue;
            };
            if matches.next().is_some()
                || input.iter().any(|d| &d.key == key)
                || !self
                    .devices
                    .iter()
                    .any(|old| &old.key == key && self.candidate(inventory, old, next))
            {
                continue;
            }
            let old = key.clone();
            self.start_transfer(&old, &next.key);
        }
    }

    fn start_transfer(&mut self, old: &str, new: &str) -> bool {
        if self.demo || self.pairings.pending.is_some() || self.error.is_some() {
            return false;
        }
        let work = Transfer {
            old: old.into(),
            new: new.into(),
        };
        if let Some(dir) = &self.dir {
            if save(&dir.join(PENDING), &work).is_err() {
                return false;
            }
            self.pairings.pending = Some(work);
        }
        self.transfer(old, new);
        true
    }

    // The files have independent atomic saves. A crash between two renames
    // must leave enough information to finish the operation on the next run.
    pub(super) fn resume_pairing(&mut self) {
        let Some(dir) = &self.dir else {
            return;
        };
        let Ok(Some(work)) = load::<Option<Transfer>>(&dir.join(PENDING)) else {
            return;
        };
        if work.old == work.new
            || crate::idle::container(&work.old).is_none()
            || crate::idle::container(&work.new).is_none()
            || !self
                .devices
                .iter()
                .any(|d| d.key == work.old || d.key == work.new)
        {
            return;
        }
        self.transfer(&work.old, &work.new);
        self.pairings.pending = Some(work);
    }

    fn transfer(&mut self, old: &str, new: &str) {
        self.settings.reconnect(old, new);
        self.settings_dirty = true;
        self.dirty |= self.history.reconnect(old, new);
        self.charge.forget(old);
        self.charge.study.reconnect(old, new);
        self.study_saved = 0;
        if self.dir.as_ref().is_some_and(|p| p == &data_dir()) {
            crate::hid::traffic::forget(Some(old));
            crate::hid::traffic::configure(&self.settings);
            crate::energy::start(self.settings.record);
            crate::energy::reconnect(old, new);
        }
        // Only an actual enumeration of the current container may mark it.
        // A manually restored device may have a different Bluetooth address.
        self.pairings.peers.remove(old);
        if self.pairings.retired.len() >= 512 {
            self.pairings.retired.pop_front();
        }
        self.pairings.retired.push_back(old.into());
        if let Some(last) = self.last.remove(old) {
            self.last.entry(new.into()).or_insert(last);
        }
        if self.devices.iter().any(|d| d.key == new) {
            self.devices.retain(|d| d.key != old);
        } else if let Some(d) = self.devices.iter_mut().find(|d| d.key == old) {
            d.key = new.into();
        }
        self.cache[Feed::Standard as usize].0.remove(old);
        self.checking[Feed::Standard as usize].remove(old);
        self.initial_zeros.remove(old);
        self.interrupted.remove(old);
        self.observed_inputs.remove(old);
        self.level_wakes.remove(old);
        self.link_retries.remove(old);
        self.link_wakes.remove(old);
        self.alerts.forget(old);
        if let Some(t) = self.warned.remove(old) {
            let last = self.warned.entry(new.into()).or_default();
            *last = (*last).max(t);
        }
        self.catalog_dirty = true;
        self.reading_revision = self.reading_revision.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "bt:{60000001-2222-3333-4444-555555555555}";
    const B: &str = "bt:{60000002-2222-3333-4444-555555555555}";
    const C: &str = "bt:{60000003-2222-3333-4444-555555555555}";

    fn row(k: &str, on: bool) -> Device {
        Device {
            key: k.to_owned(),
            connected: on,
            percent: 72,
            name: "Twin".into(),
            kind: "keyboard".into(),
            via: "Bluetooth".into(),
            ..Default::default()
        }
    }
    fn scan(entries: &[(&str, u64)]) -> Inventory {
        Inventory::from_peers(
            entries
                .iter()
                .map(|(k, n)| (&k[3..], std::slice::from_ref(n))),
        )
    }
    fn monitor() -> Monitor {
        let mut m = Monitor::default();
        m.settings.record = true;
        m.settings.edit(A).alias = "Desk".into();
        m.settings.island.devices = Some(vec![A.into(), C.into()]);
        m.settings.island.focus = Some(A.into());
        m.settings.game_overlay.devices = Some(vec![C.into(), A.into()]);
        m.settings.game_overlay.edge_devices = Some(vec![A.into()]);
        m.settings.tray_focus = Some(A.into());
        m.settings.card_layouts =
            serde_json::json!({"version":1,"byDevice":{(A):{"tray":[1]},(C):{"tray":[2]}}})
                .to_string();
        m.devices = vec![row(A, false), row(C, false)];
        m.reconcile_pairings(&scan(&[(A, 1), (C, 2)]), &m.devices.clone());
        m
    }
    #[test]
    fn identical_names_never_authorize_a_transfer() {
        let mut m = monitor();
        let mut b = row(B, true);
        let p = scan(&[(B, 3), (C, 2)]);
        m.reconcile_pairings(&p, std::slice::from_ref(&b));
        assert!(m.candidate(&p, &row(A, false), &b));
        assert!(m.settings.island.includes(A));
        assert!(!m.settings.island.includes(B));
        assert!(m.settings.devices.contains_key(A));
        assert!(!m.candidate(&p, &row(A, true), &b));
        b.kind = "mouse".into();
        assert!(!m.candidate(&p, &row(A, false), &b));
        assert!(!m.candidate(&p, &row("hid:other", false), &b));
        assert!(!m.candidate(&p, &row(A, false), &row(B, false)));
    }
    #[test]
    fn two_paired_keyboards_never_trade_profiles_when_one_sleeps() {
        let mut m = monitor();
        m.settings.edit(B).alias = "Travel".into();
        for (a, b) in [
            (true, true),
            (true, false),
            (false, true),
            (false, false),
            (false, true),
        ] {
            let rows = [row(A, a), row(B, b)];
            let p = scan(&[(B, 3), (A, 1)]);
            m.reconcile_pairings(&p, &rows);
            assert!(!m.candidate(&p, &rows[0], &rows[1]));
            assert!(!m.candidate(&p, &rows[1], &rows[0]));
            assert_eq!(m.settings.name(&rows[0]), "Desk");
            assert_eq!(m.settings.name(&rows[1]), "Travel");
            assert!(m.settings.island.includes(A) && !m.settings.island.includes(B));
        }
    }
    #[test]
    fn absent_or_ambiguous_identity_never_auto_links() {
        for peers in [
            vec![(B, 0)],
            vec![(B, 1), (A, 1)],
            vec![(B, 1), (C, 1)],
            vec![(A, 1)],
            vec![(B, 0xffff_ffff_ffff)],
        ] {
            let mut m = monitor();
            m.reconcile_pairings(&scan(&peers), &[row(B, true)]);
            assert!(!m.settings.island.includes(B));
        }
        let mut m = monitor();
        m.reconcile_pairings(&scan(&[(B, 1)]), &[row(B, true), row(A, false)]);
        assert!(!m.settings.island.includes(B));
        m.settings.edit(B).alias = "Second".into();
        m.reconcile_pairings(&scan(&[(B, 1)]), &[row(B, true)]);
        assert_eq!(m.settings.name(&row(B, true)), "Second");
        assert_eq!(m.settings.name(&row(A, false)), "Desk");
    }
    #[test]
    fn established_devices_never_auto_merge_when_a_shared_address_becomes_unique() {
        let mut m = monitor();
        m.devices.push(row(B, false));
        let together = scan(&[(A, 1), (B, 1)]);
        m.reconcile_pairings(&together, &[row(A, false), row(B, true)]);
        assert!(!m.candidate(&together, &row(A, false), &row(B, true)));
        // Even without chart recording or an alias on B, its known row
        // prevents migration when A subsequently disappears.
        m.reconcile_pairings(&scan(&[(B, 1)]), &[row(B, true)]);
        assert!(m.settings.island.includes(A) && !m.settings.island.includes(B));
        assert!(m.devices.iter().any(|d| d.key == A));
        assert!(m.devices.iter().any(|d| d.key == B));
    }
    #[test]
    fn shared_or_multi_radio_address_cannot_be_identity_evidence() {
        let devices = [(&B[3..], &[1_u64, 1][..]), (&C[3..], &[1_u64, 2][..])];
        for p in [
            Inventory::from_peers(devices.into_iter()),
            Inventory::from_peers(devices.into_iter().rev()),
        ] {
            assert!(p.present(B) && p.present(C));
            assert!(p.unique(B).is_none() && p.unique(C).is_none());
            let mut m = monitor();
            m.reconcile_pairings(&p, &[row(B, true)]);
            assert!(m.settings.island.includes(A) && !m.settings.island.includes(B));
        }
    }
    #[test]
    fn late_notification_does_not_resurrect_a_retired_pairing() {
        let mut m = monitor();
        let single = scan(&[(B, 1)]);
        m.reconcile_pairings(&single, &[row(B, true)]);
        let mut rows = vec![row(A, true), row(B, true)];
        m.discard_late_reports(&single, &mut rows);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key, B);
        let mut both = vec![row(A, true), row(B, true)];
        m.discard_late_reports(&scan(&[(A, 3), (B, 1)]), &mut both);
        assert_eq!(both.len(), 2);
    }
    #[test]
    fn exact_return_moves_only_its_own_view_choices_and_keeps_gap() {
        let mut m = monitor();
        let now = Utc::now().timestamp();
        let mut past = row(A, true);
        past.percent = 65;
        assert!(m.history.record(&past, now - 3600));
        m.history.record(&row(C, true), now - 3600);
        let current = row(B, true);
        m.reconcile_pairings(&scan(&[(B, 1), (C, 2)]), std::slice::from_ref(&current));
        assert!(m.devices.iter().all(|d| d.key != A));
        assert!(m.devices.iter().any(|d| d.key == C));
        assert_eq!(m.settings.name(&current), "Desk");
        assert_eq!(m.settings.tray_focus.as_deref(), Some(B));
        assert_eq!(m.settings.island.focus.as_deref(), Some(B));
        assert!(m.settings.island.includes(B) && !m.settings.island.includes(A));
        assert!(m.settings.island.includes(C));
        assert!(m.settings.game_overlay.includes(B) && m.settings.game_overlay.edge_includes(B));
        assert!(!m.settings.game_overlay.edge_includes(C));
        assert!(m.settings.island.valid() && m.settings.game_overlay.valid());
        let cards: serde_json::Value = serde_json::from_str(&m.settings.card_layouts).unwrap();
        assert_eq!(cards["byDevice"][B]["tray"][0], 1);
        assert!(cards["byDevice"].get(A).is_none());
        assert_eq!(cards["byDevice"][C]["tray"][0], 2);
        assert!(m.history.last_sample(A).is_none());
        assert_eq!(m.history.last_sample(B).unwrap().percent, 65);
        assert!(m.history.record(&current, now));
        assert!(m.history.last_sample(B).unwrap().gap);
        assert_eq!(m.history.last_sample(C).unwrap().time, now - 3600);
    }
    #[test]
    fn confirmed_rotation_preserves_both_histories_and_deduplicates_filters() {
        let mut m = monitor();
        let now = Utc::now().timestamp();
        let mut d = row(A, true);
        d.percent = 91;
        m.history.record(&d, now - 700);
        m.history.record(&row(B, true), now - 100);
        m.devices.push(row(B, true));
        m.settings.game_overlay.devices = Some(vec![A.into(), B.into()]);
        m.settings.game_overlay.edge_devices = Some(vec![]);
        m.settings.island.devices = None;
        let p = scan(&[(B, 3)]);
        assert!(m.candidate(&p, &row(A, false), &row(B, true)));
        assert!(m.start_transfer(A, B));
        assert_eq!(m.devices.iter().filter(|d| d.key == B).count(), 1);
        assert_eq!(m.devices.iter().find(|d| d.key == B).unwrap().percent, 72);
        assert_eq!(m.settings.game_overlay.devices.unwrap(), [B]);
        assert_eq!(m.settings.game_overlay.edge_devices, Some(vec![]));
        assert_eq!(m.settings.island.devices, None);
        let chart = serde_json::to_value(&m.history).unwrap();
        let points = chart["series"][B]["samples"].as_array().unwrap();
        assert_eq!(points.len(), 2);
        assert_eq!(points[0]["percent"], 91);
        assert_eq!(points[1]["percent"], 72);
        assert_eq!(points[1]["gap"], true);
    }
    #[test]
    fn overlapping_samples_disallow_even_a_stale_confirmation() {
        let mut m = monitor();
        let now = Utc::now().timestamp();
        m.history.record(&row(B, true), now - 900);
        m.history.record(&row(A, true), now - 750);
        let p = scan(&[(B, 1)]);
        assert!(!m.candidate(&p, &row(A, false), &row(B, true)));
        m.reconcile_pairings(&p, &[row(B, true)]);
        assert!(!m.settings.island.includes(B));
    }
    #[test]
    fn recovery_after_each_independent_save_is_idempotent() {
        let dir = std::env::temp_dir().join(format!(
            "BatteryHub-reconnect-{}-{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let mut m = monitor();
        m.dir = Some(dir.clone());
        m.devices.push(row(B, true));
        m.history
            .record(&row(A, true), Utc::now().timestamp() - 400);
        m.dirty = true;
        m.persist(true);
        assert!(m.error.is_none(), "{:?}", m.error);
        let before = Monitor::from_dir(dir.clone()).unwrap();
        assert_eq!(before.pairings.peers.len(), 2);
        assert!(!before.status().to_string().contains("localPeer"));
        assert!(m.start_transfer(A, B));
        save(&dir.join("settings.json"), &m.settings).unwrap();
        let mut recovered = Monitor::from_dir(dir.clone()).unwrap();
        assert!(recovered.settings.island.includes(B) && !recovered.settings.island.includes(A));
        assert_eq!(recovered.history.last_sample(B).unwrap().percent, 72);
        assert!(recovered.devices.iter().all(|d| d.key != A));
        recovered.persist(false);
        assert!(recovered.error.is_none());
        assert!(!dir.join(PENDING).exists());
        let final_state = Monitor::from_dir(dir.clone()).unwrap();
        assert_eq!(final_state.settings.name(&row(B, true)), "Desk");
        assert_eq!(final_state.history.last_sample(B).unwrap().percent, 72);
        assert_eq!(final_state.devices.len(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
