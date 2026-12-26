use super::bank::{MAX_PCM, RATE};
use batteryhub::monitor::sounds::Playback;
use std::f32::consts::TAU;
use windows::{
    Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT},
    core::PCWSTR,
};

// Six original one-shot UI sounds. No audio device, oscillator, or timer is
// kept running in the background. Each waveform ends in a short fade.
pub(super) fn builtin(id: &str) -> Option<Vec<u8>> {
    let length = match id {
        "drop" => 320,
        "glass" => 480,
        "wood" => 225,
        "pulse" => 290,
        "air" => 360,
        "click" => 140,
        _ => return None,
    };
    let n = RATE * length / 1000;
    let mut out = Vec::with_capacity(n * 2);
    let mut seed = 0x0858_9c2bu32;
    let mut filtered = 0.0;
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        let x = i as f32 / n as f32;
        let wave = |f: f32| (f * TAU * t).sin();
        // Repeatable turbulence and short transients for the mechanical cues.
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = (seed >> 8) as f32 / 8388608.0 - 1.0;
        filtered += (noise - filtered) * 0.28;
        let signal = match id {
            "drop" => wave(760. + 910. * t) * (-15. * t).exp(),
            "glass" => (wave(1230.) * 0.76 + wave(2847.) * 0.22) * (-9. * t).exp(),
            "wood" => (0.64 * wave(527.) + 0.31 * wave(827.) + 0.23 * filtered) * (-28. * t).exp(),
            "pulse" => wave(405. - 180. * t) * (1. - x).powi(3),
            "air" => {
                (filtered * 1.4 + wave(1110. + 160. * t) * 0.14)
                    * (x * std::f32::consts::PI).sin()
                    * (1. - x)
            }
            _ => (filtered + 0.53 * wave(1650.) + 0.34 * wave(820.)) * (-52. * t).exp(),
        };
        let ramp = (t * 450.).min(1.) * ((1. - x) * 10.).min(1.);
        let pcm = (signal * ramp * 20500.).clamp(-32767., 32767.) as i16;
        out.extend_from_slice(&pcm.to_le_bytes());
    }
    Some(out)
}

type Waves = std::collections::BTreeMap<&'static str, (Vec<u8>, usize)>;
pub(super) fn waveforms() -> &'static Waves {
    use std::sync::OnceLock;
    static PEAKS: OnceLock<Waves> = OnceLock::new();
    PEAKS.get_or_init(|| {
        batteryhub::monitor::sounds::BUILTIN_SOUNDS
            .into_iter()
            .filter_map(|id| {
                let data = builtin(id)?;
                let count = data.len() / 2;
                let mut peaks = Vec::with_capacity(24);
                for i in 0..24 {
                    let start = count * i / 24;
                    let end = count * (i + 1) / 24;
                    let energies: f32 = data[start * 2..end * 2]
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| {
                            let v = f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.;
                            v * v
                        })
                        .sum();
                    let rms = (energies / (end - start) as f32).sqrt();
                    peaks.push((rms.sqrt() * 150.).round().clamp(2., 100.) as u8);
                }
                Some((id, (peaks, count * 1000 / RATE)))
            })
            .collect()
    })
}

// Build a single bounded PCM buffer, including silence. No scheduled work
// can outlive a stop, mode change, or higher priority alert.
pub(super) fn sequence(data: Vec<u8>, playback: Playback) -> Vec<u8> {
    if !playback.loop_enabled || data.is_empty() || data.len() >= MAX_PCM {
        return data;
    }
    let gap = (RATE * usize::from(playback.interval_ms) / 1000) * 2;
    let mut out =
        Vec::with_capacity(((data.len() + gap) * usize::from(playback.play_count)).min(MAX_PCM));
    for i in 0..playback.play_count {
        let start = out.len() + if i == 0 { 0 } else { gap };
        if start >= MAX_PCM {
            break;
        }
        out.resize(start, 0);
        let take = data.len().min(MAX_PCM - start);
        out.extend_from_slice(&data[..take]);
        if take < data.len() {
            let fade = (RATE / 100).min(take / 2);
            for (j, pair) in out[start..].rchunks_exact_mut(2).take(fade).enumerate() {
                let v = i16::from_le_bytes([pair[0], pair[1]]);
                pair.copy_from_slice(
                    &((i32::from(v) * j as i32 / fade as i32) as i16).to_le_bytes(),
                );
            }
            break;
        }
    }
    out
}

// Construct our own fixed-size PCM header. Never hand user-provided file
// headers, lengths or codecs directly to the system sound API.
pub(super) fn wave(samples: &[u8], volume: u8) -> Vec<u16> {
    let mut bytes = Vec::with_capacity(44 + samples.len());
    let n = samples.len() as u32;
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(n + 36).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&[1, 0, 1, 0]);
    bytes.extend_from_slice(&(RATE as u32).to_le_bytes());
    bytes.extend_from_slice(&(RATE as u32 * 2).to_le_bytes());
    bytes.extend_from_slice(&[2, 0, 16, 0]);
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&n.to_le_bytes());
    let mut out: Vec<_> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
        .collect();
    out.reserve(samples.len() / 2);
    let gain = i32::from(volume.min(100));
    for p in samples.as_chunks::<2>().0 {
        let v = i16::from_le_bytes([p[0], p[1]]);
        out.push((i32::from(v) * gain / 100) as i16 as u16);
    }
    out
}

#[derive(Default)]
pub(super) struct Player {
    current: Option<Vec<u16>>,
}

impl Player {
    pub fn play(&mut self, clip: Vec<u16>) -> bool {
        self.stop();
        // SAFETY: wave() constructed a complete PCM RIFF buffer. Keep its
        // allocation until explicitly stopping playback or dropping Player.
        let ok = unsafe {
            PlaySoundW(
                PCWSTR(clip.as_ptr()),
                None,
                SND_ASYNC | SND_MEMORY | SND_NODEFAULT,
            )
        }
        .as_bool();
        if ok {
            self.current = Some(clip);
        }
        ok
    }

    pub fn stop(&mut self) {
        if self.current.is_some() {
            // SAFETY: NULL stops this application's asynchronous PlaySound.
            let _ = unsafe { PlaySoundW(PCWSTR::null(), None, SND_ASYNC) };
            self.current = None;
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loop_timing_counts_gaps_in_eight_seconds_without_trailing_silence() {
        let one = vec![3; RATE * 2];
        let mut timing = Playback::default();
        assert_eq!(sequence(one.clone(), timing), one);
        timing.loop_enabled = true;
        let clip = sequence(one.clone(), timing);
        assert_eq!(clip.len(), RATE * 8);
        assert_eq!(&clip[..RATE * 2], &one);
        assert!(clip[RATE * 2..RATE * 3].iter().all(|&v| v == 0));
        assert_eq!(&clip[RATE * 6..], &one);
        timing.interval_ms = 7900;
        assert_eq!(sequence(one.clone(), timing), one);
        timing.interval_ms = 0;
        timing.play_count = 99;
        assert_eq!(sequence(one, timing), vec![3; MAX_PCM]);
        let clip = sequence(vec![3; RATE * 3], timing);
        assert_eq!(clip.len(), MAX_PCM);
        assert_eq!(&clip[MAX_PCM - 2..], &[0, 0]);
        assert_eq!(sequence(builtin("click").unwrap(), timing).len(), MAX_PCM);
        assert_eq!(sequence(vec![1; MAX_PCM], timing), vec![1; MAX_PCM]);
    }
    #[test]
    fn sounds_are_distinct_short_pcm_and_volume_is_local_to_each_play() {
        let mut all = std::collections::HashSet::new();
        for id in batteryhub::monitor::sounds::BUILTIN_SOUNDS {
            let data = builtin(id).unwrap();
            assert!(all.insert(data.clone()));
            assert!((RATE / 5..=RATE).contains(&data.len()));
            let full = wave(&data, 100);
            let soft = wave(&data, 18);
            let mute = wave(&data, 0);
            assert_eq!(full.len(), 22 + data.len() / 2);
            assert_eq!(&full[..22], &soft[..22]);
            assert_eq!(
                u32::from(full[20]) + u32::from(full[21]) * 65536,
                data.len() as u32
            );
            assert!(mute[22..].iter().all(|&v| v == 0));
            assert!(full[22..].iter().any(|&v| (v as i16).unsigned_abs() > 1500));
            assert!(soft[22..].iter().all(|&v| (v as i16).unsigned_abs() < 5900));
            assert_eq!(full[22], 0);
        }
    }
}
