//! Immutable per-product routes, including optional radio link confirmation.
use super::{Device, HidDevice, query, traffic};
#[cfg(test)]
use super::{Reading, engine};
use std::{thread, time::Duration};
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize, PartialOrd, Ord,
)]
pub(super) enum Family {
    Da,
    King,
    Kc2,
    LdMs,
    Yongjiaxin,
    Tjx,
    Weisheng,
    Beiying,
    BeiyingFeature(u8),
    ByKeyboard,
    Rongyuan,
}

#[cfg(test)]
use Family::*;

#[cfg(test)]
pub(super) struct Model {
    id: String,
    name: String,
    #[cfg(test)]
    pub family: Family,
    #[cfg(test)]
    receiver: bool,
}
#[cfg(test)]
pub(super) fn model(vid: u16, pid: u16) -> Option<Model> {
    let binding = super::models::lookup(vid, pid)?;
    let super::models::Driver::Vgn {
        family: _family,
        receiver: _receiver,
    } = binding.driver
    else {
        return None;
    };
    Some(Model {
        id: binding.product.clone(),
        name: binding.name.clone(),
        #[cfg(test)]
        family: _family,
        #[cfg(test)]
        receiver: _receiver,
    })
}
#[cfg(test)]
impl Model {
    #[cfg(test)]
    pub(super) fn supports(&self, iface: i32, usage: (u16, u16), sz: (u16, u16, u16)) -> bool {
        engine::config(&self.id)
            .wireless
            .is_some_and(|w| w.routes.iter().any(|r| r.accepts(iface, usage, sz)))
    }
}
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Link {
    pub request: Vec<u8>,
    frame: super::models::Frame,
    online: u8,
    timeout: u16,
    delays: Vec<u16>,
    retry_timeout: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    offline_detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    emit_status: Option<bool>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LinkState {
    Online,
    Offline,
    NoReply,
    Unconfirmed,
}

impl LinkState {
    // Some receivers never implement the optional link command. Once a
    // negative reply arrives, don't trust a potentially cached battery.
    pub(super) fn allows_battery(self) -> bool {
        matches!(self, Self::Online | Self::NoReply)
    }
}

impl Link {
    pub fn valid(&self) -> bool {
        (1..=1024).contains(&self.request.len())
            && self.frame.valid()
            && self.frame.valid_link_charge(self.online)
            && self.delays.len() <= 4
            && self.delays.iter().all(|&n| n <= 2000)
            && (1..=3000).contains(&self.timeout)
            && (1..=1000).contains(&self.retry_timeout)
    }
    pub fn online(&self, r: &[u8]) -> Option<bool> {
        self.frame.accepts(r).then_some(())?;
        Some(self.frame.raw(r)? == self.online)
    }
    pub(super) fn charge_status(&self, r: &[u8]) -> Option<bool> {
        (self.frame.has_charging() && self.online(r) == Some(true)).then(|| self.frame.charging(r))
    }
    pub fn probe(&self, d: &HidDevice, resting: impl Fn() -> bool) -> LinkState {
        let _stage = traffic::stage(traffic::Stage::Other);
        let mut attempts = 0u8;
        let state = self.exchange(
            resting,
            |timeout| {
                attempts += 1;
                super::traffic::attempt(attempts > 1, || {
                    query(d, &self.request, timeout.into(), |r| self.online(r))
                })
                .inspect(|_| traffic::stage_reply())
            },
            |delay, unanswered| {
                let gap = Duration::from_millis(delay);
                let start = std::time::Instant::now();
                let answer = super::listen_until(
                    d,
                    delay,
                    |r| self.online(r).filter(|up| *up || unanswered),
                    false,
                );
                if unanswered && answer.is_some() {
                    traffic::late_reply();
                }
                if answer.is_none()
                    && let Some(remaining) = gap.checked_sub(start.elapsed())
                {
                    // An interrupted read must not turn a configured wait into a burst.
                    thread::sleep(remaining);
                }
                answer
            },
        );
        crate::trace(&format!("receiver link={state:?} attempts={attempts}"));
        state
    }

    fn exchange(
        &self,
        resting: impl Fn() -> bool,
        mut ask: impl FnMut(u16) -> Option<bool>,
        mut listen: impl FnMut(u64, bool) -> Option<bool>,
    ) -> LinkState {
        let mut unanswered = false;
        let mut saved = false;
        let mut step = 0;
        let result = self.confirm(|delay| {
            super::traffic::check_deadline()?;
            let index = step;
            step += 1;
            if delay > 0
                && let Some(late) = listen(delay, unanswered)
                && (late || unanswered)
            {
                // An unsolicited wake is usable immediately. Only an unanswered
                // command can receive a new negative vote during a delay.
                unanswered = false;
                return Some(late);
            }
            // Keep the first and last opportunities to detect a wake at their
            // original times. Only coalesce a short three-attempt plan.
            // A long custom interval or a missing reply needs every attempt.
            if index == 1
                && delay > 0
                && matches!(self.delays.as_slice(), [_, 1..=400])
                && !unanswered
                && resting()
            {
                saved = true;
                return None;
            }
            super::traffic::check_deadline()?;
            let reply = ask(if delay == 0 {
                self.timeout
            } else {
                self.retry_timeout
            });
            unanswered = reply.is_none();
            reply
        });
        // A dropped last reply still has the unused attempt. One negative
        // alone, even following a long sleep, cannot establish a disconnection.
        if saved
            && unanswered
            && result == LinkState::Unconfirmed
            && super::traffic::inventory_live()
        {
            match ask(self.retry_timeout) {
                Some(true) => LinkState::Online,
                Some(false) => LinkState::Offline,
                None => LinkState::Unconfirmed,
            }
        } else {
            result
        }
    }
    pub fn status(&self, link: LinkState) -> Option<Device> {
        (self.emit_status != Some(false) && link != LinkState::NoReply).then(|| Device {
            connected: link != LinkState::Offline,
            radio_silent: link == LinkState::Offline,
            asleep: link == LinkState::Unconfirmed,
            detail: if link == LinkState::Offline {
                self.offline_detail.clone().unwrap_or_default()
            } else {
                String::new()
            },
            ..Device::default()
        })
    }
    fn confirm(&self, mut probe: impl FnMut(u64) -> Option<bool>) -> LinkState {
        // A timeout is not a vote for either state. Use only the retries
        // explicitly configured for this route, including on a cold handle.
        let mut negative = 0;
        for delay in std::iter::once(0).chain(self.delays.iter().copied()) {
            match probe(delay.into()) {
                Some(true) => return LinkState::Online,
                Some(false) => negative += 1,
                None => {}
            }
        }
        match negative {
            0 => LinkState::NoReply,
            1 => LinkState::Unconfirmed,
            _ => LinkState::Offline,
        }
    }
}
#[cfg(test)]
fn link() -> Link {
    engine::config("3554:FB56").wireless.unwrap().routes[0]
        .link
        .clone()
        .unwrap()
}
#[cfg(test)]
fn confirm_link(p: impl FnMut(u64) -> Option<bool>) -> LinkState {
    link().confirm(p)
}
#[cfg(test)]
fn online(r: &[u8]) -> Option<bool> {
    link().online(r)
}
#[cfg(test)]
pub(super) fn da_request(command: u8) -> [u8; 17] {
    let bytes = if command == 3 {
        link().request
    } else {
        engine::report((0x3554, 0xfb56), "Da").request
    };
    bytes.try_into().unwrap()
}
#[cfg(test)]
fn sum(frame: &[u8]) -> u8 {
    frame.iter().copied().fold(0, u8::wrapping_add)
}
#[cfg(test)]
fn da_receiver(
    key: String,
    name: &str,
    s: LinkState,
    battery: impl FnOnce() -> Option<Reading>,
) -> Option<Device> {
    if s.allows_battery()
        && let Some(r) = battery()
    {
        return Some(r.device(key, name, "mouse", false));
    }
    Some(Device {
        key,
        name: name.into(),
        kind: "mouse".into(),
        via: super::WIRELESS.into(),
        ..link().status(s)?
    })
}
#[cfg(test)]
impl Family {
    pub fn template(self) -> String {
        match self {
            BeiyingFeature(i) => format!("Feature{i}"),
            _ => format!("{self:?}"),
        }
    }
    pub fn usage(self) -> (u16, u16) {
        super::models::wire(self).collection
    }
    fn request(self) -> Vec<u8> {
        super::models::wire(self).request
    }
    #[cfg(test)]
    pub(super) fn decode(self, r: &[u8]) -> Option<Reading> {
        super::models::wire(self).decode(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_probes_keep_the_wake_deadline_and_observe_input_before_coalescing() {
        use std::cell::Cell;
        let mut p = link();
        p.delays = vec![120, 320];
        for wake in 0..=441u64 {
            for (quiet, input, pushed) in [
                (false, false, false),
                (true, true, false),
                (true, false, false),
                (true, false, true),
            ] {
                let clock = Cell::new(0u64);
                let mut writes = Vec::new();
                let result = p.exchange(
                    || quiet && (!input || clock.get() < wake),
                    |_| {
                        writes.push(clock.get());
                        Some(clock.get() >= wake)
                    },
                    |ms, _| {
                        assert!(ms > 0);
                        clock.set(clock.get() + ms);
                        if pushed && wake <= clock.get() {
                            clock.set(wake);
                            return Some(true);
                        }
                        None
                    },
                );
                if wake <= 440 {
                    assert_eq!(result, LinkState::Online);
                    if pushed {
                        assert_eq!(clock.get(), wake);
                    } else if wake == 0 {
                        assert_eq!(writes, [0]);
                    } else if wake <= 120 && (input || !quiet) {
                        assert_eq!(writes, [0, 120]);
                    } else {
                        assert_eq!(clock.get(), 440);
                    }
                } else {
                    assert_eq!(result, LinkState::Offline);
                    assert_eq!(
                        writes,
                        if quiet {
                            vec![0, 440]
                        } else {
                            vec![0, 120, 440]
                        }
                    );
                }
            }
        }
    }

    #[test]
    fn quiet_probes_require_independent_answers_and_do_not_spend_extra_attempts() {
        let mut p = link();
        p.delays = vec![110, 290];
        for first in [None, Some(false), Some(true)] {
            for next in [None, Some(false), Some(true)] {
                for last in [None, Some(false), Some(true)] {
                    let replies = [first, next, last];
                    let mut sent = 0;
                    let result = p.exchange(
                        || true,
                        |_| {
                            sent += 1;
                            replies[sent - 1]
                        },
                        // Simulate duplicates even when the transport should discard them.
                        |_, unanswered| (!unanswered).then_some(false),
                    );
                    let actual = &replies[..sent];
                    let expected = if actual.contains(&Some(true)) {
                        LinkState::Online
                    } else {
                        match actual.iter().flatten().count() {
                            0 => LinkState::NoReply,
                            1 => LinkState::Unconfirmed,
                            _ => LinkState::Offline,
                        }
                    };
                    assert_eq!(result, expected);
                    if first == Some(false) && next.is_none() {
                        assert_eq!(sent, 3);
                    }
                    if first.is_none() && next != Some(true) {
                        assert_eq!(sent, 3);
                    }
                }
            }
        }
        let mut sent = 0;
        let result = p.exchange(
            || true,
            |_| {
                sent += 1;
                None
            },
            |_, pending| pending.then_some(false),
        );
        assert_eq!((sent, result), (2, LinkState::Unconfirmed));
        for delays in [
            vec![],
            vec![150],
            vec![0, 25],
            vec![35, 0],
            vec![30, 500],
            vec![15, 70, 140],
            vec![10, 20, 40, 80],
        ] {
            p.delays = delays;
            let mut sent = 0;
            p.exchange(
                || true,
                |_| {
                    sent += 1;
                    Some(false)
                },
                |_, _| None,
            );
            assert_eq!(sent, p.delays.len() + 1);
        }
    }

    #[test]
    fn configured_confirmation_delays_and_link_values_are_used() {
        let mut plan = link();
        let frame = [8, 3, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 73];
        assert_eq!(plan.online(&frame), Some(false));
        plan.online = 0;
        assert_eq!(plan.online(&frame), Some(true));
        plan.delays = vec![41, 64];
        let mut delays = Vec::new();
        assert_eq!(
            plan.confirm(|ms| {
                delays.push(ms);
                Some(ms == 64)
            }),
            LinkState::Online
        );
        assert_eq!(delays, [0, 41, 64]);
    }

    #[test]
    fn expiry_during_radio_confirmation_is_not_a_second_negative_vote() {
        let protocol = link();
        for during_wait in [false, true] {
            crate::hid::traffic::test_expiry(|expire| {
                let mut sent = 0;
                let result = protocol.exchange(
                    || false,
                    |_| {
                        sent += 1;
                        if !during_wait {
                            expire();
                        }
                        Some(false)
                    },
                    |_, _| {
                        expire();
                        None
                    },
                );
                assert_eq!(sent, 1);
                assert_eq!(result, LinkState::Unconfirmed);
            });
        }
    }

    #[test]
    fn link_retries_missing_or_negative_reports_and_never_counts_timeouts() {
        let up = Some(true);
        let down = Some(false);
        for (replies, expected) in [
            (vec![up], LinkState::Online),
            (vec![None, None, None], LinkState::NoReply),
            (vec![None, up], LinkState::Online),
            (vec![None, down, up], LinkState::Online),
            (vec![None, None, down], LinkState::Unconfirmed),
            (vec![None, down, down], LinkState::Offline),
            (vec![down, up], LinkState::Online),
            (vec![down, down, up], LinkState::Online),
            (vec![down, None, up], LinkState::Online),
            (vec![down, None, None], LinkState::Unconfirmed),
            (vec![down, None, down], LinkState::Offline),
            (vec![down, down, down], LinkState::Offline),
        ] {
            let mut script = replies.into_iter();
            let mut elapsed = 0;
            let actual = confirm_link(|delay| {
                elapsed += delay;
                script.next().expect("unexpected extra status request")
            });
            assert_eq!(actual, expected);
            assert_eq!(script.len(), 0);
            assert!(elapsed < 500);
        }
    }

    #[test]
    fn da_false_offline_recovers_in_one_poll_and_cached_levels_are_not_live() {
        let key = "vgn:test:da";
        let read = |link, pct: Option<u8>| {
            da_receiver(key.into(), "Mouse", link, || {
                assert!(link.allows_battery());
                pct.and_then(|p| Reading::new(p, false))
            })
        };
        let mut monitor = crate::monitor::Monitor::default();
        let mut replies = [false, true].into_iter();
        let recovered = confirm_link(|_| replies.next());
        let now = 1_760_000_000;
        monitor.accept(vec![read(recovered, Some(55)).unwrap()], now);
        assert!(monitor.devices[0].live());
        assert_eq!(monitor.tray_reading().0, Some(55));
        for (i, link) in [
            LinkState::Online,
            LinkState::Unconfirmed,
            LinkState::Offline,
        ]
        .into_iter()
        .enumerate()
        {
            let t = now + (i as i64 + 1) * 60;
            assert!(
                monitor
                    .accept(vec![read(link, None).unwrap()], t)
                    .is_empty()
            );
            let row = &monitor.devices[0];
            assert_eq!(row.connected, link != LinkState::Offline);
            assert!(!row.asleep);
            assert_eq!(
                monitor.needs_confirmation(crate::monitor::Feed::Standard),
                link == LinkState::Unconfirmed
            );
            assert_eq!(row.percent, 55);
            assert_eq!(row.cached_at, Some(now));
            assert!(!row.live());
            assert_eq!(monitor.tray_reading().0, None);
            assert_eq!(monitor.history.summary(row, t, 1).count, 1);
        }
        assert!(read(LinkState::NoReply, None).is_none());
        assert!(read(LinkState::NoReply, Some(0)).unwrap().live());
        monitor.accept(vec![read(LinkState::Online, Some(54)).unwrap()], now + 240);
        assert_eq!(monitor.tray_reading().0, Some(54));
    }

    #[test]
    #[ignore = "Requires an active, supported DA mouse and its USB receiver"]
    fn attached_da_receiver() {
        let api = super::super::HidApi::new().unwrap();
        for info in api.device_list() {
            let Some(m) = model(info.vendor_id(), info.product_id()) else {
                continue;
            };
            if !m.receiver
                || m.family != Da
                || m.family.usage() != (info.usage_page(), info.usage())
                || super::super::blocked(info)
            {
                continue;
            }
            let row = super::super::single(&api, info).expect("no receiver response");
            println!(
                "{} connected={} live={} percent={} mV={}",
                row.name,
                row.connected,
                row.live(),
                row.percent,
                row.millivolts
            );
            assert!(row.live());
            return;
        }
        panic!("no supported DA receiver found");
    }

    #[test]
    fn f2_master_plus_sleeping_receiver() {
        let mut r = [8, 3, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x49];
        assert_eq!(online(&r), Some(false));
        r[6] = 1;
        assert_eq!(online(&r), None);
        r[16] -= 1;
        assert_eq!(online(&r), Some(true));
        assert_eq!(online(&r[..16]), None);
    }
    #[test]
    fn f2_master_plus_battery_reply() {
        let mut frame = [
            8, 4, 0, 0, 0, 2, 0x40, 0, 0x0F, 0x3C, 0, 0, 0, 0, 0, 0, 0xBC,
        ];
        assert_eq!(
            Da.decode(&frame),
            Some(Reading {
                percent: 64,
                charging: false,
                full: None,
                low: false,
                mv: 3900
            })
        );
        frame[6] = 10;
        assert!(Da.decode(&frame).is_none());
        assert!(Da.decode(&da_request(4)).is_none());
    }

    #[test]
    fn f2_master_and_da_protocol() {
        let m = model(0x3554, 0xFB56).unwrap();
        assert_eq!(m.name, "VGN F2 Master");
        assert_eq!(m.family.usage(), (0xFF02, 2));
        assert!(m.supports(1, m.family.usage(), (17, 17, 0)));
        assert!(!m.supports(1, m.family.usage(), (17, 8, 0)));
        assert_eq!(
            m.family.request(),
            [8, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x49]
        );
        let mut r = [8, 4, 0, 0, 0, 4, 87, 1, 0x0F, 0xA0, 0, 0, 0, 0, 0, 0, 0];
        r[16] = 0x55u8.wrapping_sub(sum(&r[..16]));
        assert_eq!(
            Da.decode(&r),
            Some(Reading {
                percent: 87,
                charging: true,
                full: None,
                low: false,
                mv: 4000
            })
        );
        assert!(Da.decode(&r[..9]).is_none());
        r[1] = 3;
        assert!(Da.decode(&r).is_none());
        r[1] = 4;
        r[6] = 0xFF;
        assert!(Da.decode(&r).is_none());
        assert!(!model(0x3554, 0xFB57).unwrap().receiver);
    }
    #[test]
    fn wire_feature_and_queue_revisions() {
        let m = model(0x258a, 0x010c).unwrap();
        assert_eq!(m.family.usage(), (0xff00, 1));
        assert!(!m.receiver);
        assert_eq!(&m.family.request()[..7], &[6, 0x87, 0, 0, 1, 0, 2]);
        for id in [6, 9] {
            assert_eq!(
                m.family.decode(&[id, 0x87, 0, 0, 1, 0, 2, 0, 0, 83]),
                Reading::new(83, false)
            );
        }
        assert_eq!(Rongyuan.decode(&[0, 73, 0]), Reading::new(73, false));
        assert_eq!(Rongyuan.decode(&[0, 0x82, 66]), Reading::new(66, false));
    }

    #[test]
    fn keyboard_refusals_and_checksum() {
        assert!(
            Weisheng
                .decode(&[4, 0, 0, 26, 255, 0, 0, 0, 0, 0])
                .is_none()
        );
        let mut r = ByKeyboard.request();
        r[6] = 2;
        r[7] = 63;
        r[8] = 0x10;
        assert!(ByKeyboard.decode(&r).is_none());
        r[63] = !sum(&r[..63]);
        assert_eq!(ByKeyboard.decode(&r), Reading::new(63, true));
    }

    #[test]
    fn disjoint_families_and_offsets() {
        assert_eq!(
            Yongjiaxin.decode(&[0x55, 0x30, 0, 0, 0, 0, 0, 0, 41, 1]),
            Reading::new(41, true)
        );
        assert_eq!(LdMs.decode(&[0xA0, 2, 37, 82]), Reading::new(82, false));
        assert_eq!(
            Beiying.decode(&[19, 0x4A, 1, 2, 3, 77]),
            Reading::new(77, false)
        );
        assert!(Da.decode(&[19, 0x4A, 1, 2, 3, 77]).is_none());
        assert!(Rongyuan.decode(&[0; 65]).is_none());
    }

    // Golden generated by b6b027e. Includes the HID collection, exact output
    // bytes, all truncations, and all single-byte mutations of each variant.
    #[test]
    fn migrated_protocols_keep_the_original_wire_behavior() {
        use sha2::{Digest, Sha256};

        let cases: &[(Family, &[u8])] = &[
            (
                King,
                &[32, 0, 0, 0, 0, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 2, 74],
            ),
            (
                Kc2,
                &[
                    179, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 211,
                ],
            ),
            (
                Kc2,
                &[
                    181, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                ],
            ),
            (LdMs, &[160, 2, 37, 67]),
            (LdMs, &[160, 80, 0, 0, 0, 0, 0, 0, 75]),
            (Yongjiaxin, &[85, 48, 0, 0, 0, 0, 0, 0, 73, 1]),
            (Tjx, &[240, 48, 2, 0, 2, 0, 0, 0, 88, 1]),
            (Weisheng, &[4, 0, 0, 26, 6, 0, 0, 0, 99, 0]),
            (Beiying, &[19, 74, 1, 0, 0, 30]),
        ];
        // The first Yongjiaxin rule is now a Dragonfly 3 SE. Pin both
        // products explicitly so file ordering cannot select a different variant.
        let legacy = engine::BASE.wire("391D:1A03", "Yongjiaxin").unwrap();
        let se = engine::BASE.wire("391D:1A01", "Yongjiaxin").unwrap();
        assert_eq!(legacy.collection, se.collection);
        assert_eq!(legacy.request, se.request);
        let mut results = Vec::new();
        let mut extended = Vec::new();
        for &(family, seed) in cases {
            let wire = if family == Yongjiaxin {
                legacy.clone()
            } else {
                super::super::models::wire(family)
            };
            let (page, usage) = wire.collection;
            for output in [&mut results, &mut extended] {
                output.extend(page.to_be_bytes());
                output.extend(usage.to_be_bytes());
                output.extend_from_slice(&wire.request);
            }
            let mut check = |packet: &[u8]| {
                let before = wire.decode(packet);
                let after = if family == Yongjiaxin {
                    se.decode(packet)
                } else {
                    before
                };
                if before != after {
                    assert_eq!(packet, [170, 48, 0, 0, 0, 0, 0, 0, 73, 1]);
                    assert_eq!(after, Reading::new(73, true));
                }
                for (out, value) in [(&mut results, before), (&mut extended, after)] {
                    out.extend(value.map_or([255, 0], |r| [r.percent, r.charging as u8]));
                }
            };
            for n in 0..=seed.len() {
                check(&seed[..n]);
            }
            for i in 0..seed.len() {
                let mut packet = seed.to_vec();
                for value in 0..=255 {
                    packet[i] = value;
                    check(&packet);
                }
            }
        }
        assert_eq!(
            format!("{:x}", Sha256::digest(results)),
            "0f5ec28c779535d7afa1da98fd817f27615bcc2cdd0223ac2ffcc7170ae30073"
        );
        assert_eq!(
            format!("{:x}", Sha256::digest(extended)),
            "a608c0a853a144f518557affd9b662af56ee04c93f3f074ff49556acecb4136f"
        );
    }
}
