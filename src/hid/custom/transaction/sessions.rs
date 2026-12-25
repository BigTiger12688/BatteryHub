//! Only the background poller can own a session. Keep ACK and handle together.
//! An error drops both, including on unplug, timeout or revoked consent.
use super::*;

pub(in crate::hid::custom) struct Session {
    stamp: crate::hid::discovery::ReadStamp,
    profile: Profile,
    path: Vec<u8>,
    release: u16,
    when: Instant,
    polls: u16,
    ack: Vec<u8>,
    device: hidapi::HidDevice,
}
impl Session {
    pub(in crate::hid::custom) fn product(&self) -> Product {
        self.profile.ids()
    }
}

impl Record {
    pub(in crate::hid::custom) fn poll_session(
        &self,
        api: &HidApi,
        info: &DeviceInfo,
        desc: &Descriptor,
        deadline: Instant,
        old: Option<Session>,
    ) -> Result<Device> {
        let (d, next) = self.profile.session_round(
            (&self.id, || self.current()),
            api,
            info,
            desc,
            deadline,
            old,
        )?;
        if let Some(next) = next {
            with_state(|s| {
                let (vid, pid) = self.profile.ids();
                if s.records.contains(self) && !crate::hid::ignored(vid, pid) {
                    s.sessions.insert(self.id.clone(), next);
                }
                Ok(())
            })?;
        }
        Ok(d)
    }
}
impl Profile {
    pub(in crate::hid::custom) fn session_round(
        &self,
        (id, current): (&str, impl Fn() -> bool),
        api: &HidApi,
        info: &DeviceInfo,
        desc: &Descriptor,
        deadline: Instant,
        old: Option<Session>,
    ) -> Result<(Device, Option<Session>)> {
        let p = self;
        let limit = p.layout().session_polls().ok_or(MISMATCH)?;
        let _guard = profile_policy::pause(p.ids())?;
        let path = info.path().to_bytes();
        let stamp = crate::hid::discovery::ReadStamp::capture();
        let previous = old.filter(|s| {
            s.stamp == stamp
                && s.profile == *p
                && s.path == path
                && s.release == desc.release
                && s.polls < limit
                && s.when.elapsed() <= Duration::from_secs(u64::from(p.interval_sec) * 2 + 5)
        });
        let mut transport = Usb {
            prepared: None,
            api,
            info,
            desc,
            deadline,
            device: None,
        };
        let (ack, polls) = match previous {
            Some(s) => {
                // Discard queued input from between polls before sending a new
                // request. A continuously busy queue cannot prove freshness.
                let mut buf = [0u8; 256];
                for n in 0..=64 {
                    if Instant::now() >= deadline {
                        return Err(TIMEOUT.into());
                    }
                    if s.device.read_timeout(&mut buf, 0).map_err(|_| MISMATCH)? == 0 {
                        break;
                    }
                    if n == 64 {
                        return Err(MISMATCH.into());
                    }
                }
                transport.device = Some(s.device);
                (Some(s.ack), s.polls)
            }
            None => (None, 0),
        };
        let frames = p.read_round(
            &Capabilities::from_descriptor(desc, true),
            &mut transport,
            deadline,
            || {
                stamp.current()
                    && !blocked(info)
                    && info.release_number() == desc.release
                    && current()
            },
            ack.as_deref().map(|a| (a, polls)),
        )?;
        if !stamp.current() {
            return Err(MISMATCH.into());
        }
        let d = p.decode_set(id, &frames)?;
        if polls + 1 < limit && d.connected && Instant::now() < deadline {
            let next = Session {
                stamp,
                profile: p.clone(),
                path: path.to_vec(),
                release: desc.release,
                when: Instant::now(),
                polls: polls + 1,
                ack: frames[0].clone(),
                device: transport.device.ok_or(MISMATCH)?,
            };
            return Ok((d, Some(next)));
        }
        Ok((d, None))
    }
}
