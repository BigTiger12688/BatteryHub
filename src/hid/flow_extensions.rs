//! Admission of exact, read-only Bluetooth audio routes in signed updates.
//! These checks run at activation, never during discovery or polling.
use super::{
    Flow, Step,
    system::{Audio, Source},
};
use crate::hid::custom::valid_label;

impl Flow {
    pub(in crate::hid) fn audio_extension(&self, id: &str) -> bool {
        // The codec validates the raw requests, while the Windows reader
        // actually sends Step::build(). Require a literal read so sequence
        // numbers, time, checksums, etc. cannot rewrite that request.
        self.key == id
            && valid_label(&self.name, 128)
            && matches!(self.kind.as_str(), "headset" | "earbuds" | "speaker")
            && self.valid()
            && self.source().is_some_and(Source::exact_audio_extension)
            && self.steps.iter().all(|step| {
                (100..=3000).contains(&step.timeout) && step.delay <= 250
                    && serde_json::from_value::<Step>(serde_json::json!({
                        "op":"send", "request":step.request, "timeout":step.timeout, "delay":step.delay
                    })).is_ok_and(|literal| literal == *step)
            })
            && *self == Self {
                key: self.key.clone(),
                name: self.name.clone(),
                kind: self.kind.clone(),
                system: self.system.clone(),
                steps: self.steps.clone(),
                fields: self.fields.clone(),
                fixed_steps: true,
                ..Self::default()
            }
    }
}

impl Source {
    fn exact_audio_extension(&self) -> bool {
        let (Some(audio), Some(poll), [service]) =
            (&self.audio, &self.polling, self.services.as_slice())
        else {
            return false;
        };
        if self.transport != "rfcomm"
            || audio.rank == 0
            || service.len() != 32
            || !service.bytes().all(|c| c.is_ascii_hexdigit())
            || !u128::from_str_radix(service, 16).is_ok_and(|v| v != 0)
            || poll.interval < 60
            || poll.retry.iter().any(|&r| r < 30)
            || poll.expiry < poll.interval
            || poll.listen
            || poll.trend.is_some()
            || audio.single.len() > 64
            || !audio.single.iter().all(|s| valid_label(s, 128))
        {
            return false;
        }
        // Source::valid pins the protocol-specific handshake, command bytes
        // and response layout. Only exact model selectors can add a route.
        match audio.codec.as_str() {
            "miyProperty" if audio.model_ids.is_empty() => (),
            "gaiaBattery" | "bhpBattery" if self.names.is_empty() => (),
            _ => return false,
        }
        if !(1..=64).contains(&(self.names.len() + audio.model_ids.len()))
            || !self.audio_names().all(|s| {
                valid_label(s, 128)
                    && s.trim() == s
                    && !s.contains(['*', '?'])
                    && !s.bytes().any(|b| b.is_ascii_uppercase())
            })
        {
            return false;
        }

        *self
            == Self {
                transport: self.transport.clone(),
                names: self.names.clone(),
                services: self.services.clone(),
                polling: self.polling.clone(),
                audio: Some(Audio {
                    rank: audio.rank,
                    codec: audio.codec.clone(),
                    model_ids: audio.model_ids.clone(),
                    exact: true,
                    single: audio.single.clone(),
                    requires_service: audio.requires_service,
                    ..Audio::default()
                }),
                ..Self::default()
            }
    }

    pub(in crate::hid) fn audio_names(&self) -> impl Iterator<Item = &str> {
        self.names
            .iter()
            .chain(self.audio.iter().flat_map(|a| a.model_ids.keys()))
            .map(String::as_str)
    }
}
