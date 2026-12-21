//! A synthetic receiver, with no HID handles and no knowledge of profile syntax.
//! Only its USB descriptors and the output of requested experiments are public.
use super::{Result, Value, json};

pub(super) const ACTIONS: [&str; 7] = [
    "observe",
    "keyboardDrain",
    "mouseDrain",
    "keyboardOffline",
    "mouseOffline",
    "keyboardCharge",
    "mouseCharge",
];

const LENGTH: usize = 12;
type Frames = [[u8; LENGTH]; 2];

#[derive(Clone, Copy)]
struct State {
    level: [u8; 2],
    online: [bool; 2],
    charging: [bool; 2],
}

impl State {
    fn expected(self) -> Value {
        let batteries = [(0, "Keyboard"), (1, "Mouse")].map(|(i, name)| {
            let online = self.online[i];
            let percent = if online { i32::from(self.level[i]) } else { -1 };
            json!({"name":name,"online":online,"percent":percent,
                "charging":online && self.charging[i],"muted":false,"full":false})
        });
        let lowest = (0..2)
            .filter(|&i| self.online[i])
            .min_by_key(|&i| self.level[i]);
        json!({"percent":lowest.map_or(-1, |i| i32::from(self.level[i])),
            "charging":lowest.is_some_and(|i|self.charging[i]), "batteries":batteries})
    }
}

pub(super) struct Receiver {
    // This state never implements Serialize and is never copied into a Draft.
    product: u16,
    base: Frames,
    offsets: [usize; 10],
    bits: [u8; 8],
    polarity: u8,
    levels_in: [usize; 2],
    baseline: State,
    drops: [u8; 2],
    sequence: u8,
}

fn shuffle<const N: usize, T>(mut items: [T; N], entropy: &[u8]) -> [T; N] {
    for (i, &byte) in entropy.iter().take(N).enumerate().skip(1) {
        items.swap(i, usize::from(byte) % (i + 1));
    }
    items
}

impl Receiver {
    pub(super) fn new() -> Result<Self> {
        let mut seed = [0_u8; 52];
        getrandom::fill(&mut seed).map_err(|e| e.to_string())?;
        let mut base = [[0; LENGTH]; 2];
        base.as_flattened_mut().copy_from_slice(&seed[..2 * LENGTH]);
        base[0][0] = 1 + seed[0] % 120;
        base[1][0] = 121 + seed[LENGTH] % 120;
        Ok(Self {
            product: 0xd000 | (u16::from_le_bytes([seed[50], seed[51]]) & 0xfff),
            base,
            offsets: shuffle([2, 3, 4, 5, 6, 7, 8, 9, 10, 11], &seed[24..]),
            bits: shuffle([1, 2, 4, 8, 16, 32, 64, 128], &seed[34..]),
            polarity: seed[42],
            levels_in: [usize::from(seed[43] & 1), usize::from(seed[44] & 1)],
            baseline: State {
                level: [45 + seed[45] % 51, 45 + seed[46] % 51],
                online: [true, true],
                charging: [false, false],
            },
            drops: [6 + seed[47] % 29, 6 + seed[48] % 29],
            sequence: seed[49],
        })
    }

    pub(super) fn descriptor(&self) -> Value {
        let report = |ty, id| {
            json!({"type":ty,"reportId":id,"length":LENGTH,"vid":4660,"pid":self.product,
                "usagePage":65281,"usage":1,"release":1,"outputIds":[],"outputLength":0,
                "featureIds":[self.base[1][0]],"featureLength":LENGTH})
        };
        json!({"name":"Wireless receiver","vid":4660,"pid":self.product,
            "reports":[report("input",self.base[0][0]),report("feature",self.base[1][0])]})
    }

    fn encode(&mut self, state: State) -> [String; 2] {
        let mut packets = self.base;
        self.sequence = self.sequence.wrapping_add(1);
        for (i, packet) in packets.iter_mut().enumerate() {
            // Counters and telemetry keep changing even when neither peripheral changes.
            packet[self.offsets[4 + i]] = self.sequence.wrapping_mul(19 + 4 * i as u8);
            packet[self.offsets[6 + i]] ^= self.sequence.rotate_left(3);
        }
        for i in 0..2 {
            let report = self.levels_in[i];
            packets[report][self.offsets[i]] = state.level[i];
            for (j, active) in [state.online[i], state.charging[i]].into_iter().enumerate() {
                let bit = self.bits[i * 2 + j];
                let byte = &mut packets[1 - report][self.offsets[2 + j]];
                if active ^ (self.polarity & bit != 0) {
                    *byte |= bit;
                } else {
                    *byte &= !bit;
                }
            }
        }
        packets.map(|packet| packet.map(|b| format!("{b:02X}")).join(" "))
    }

    pub(super) fn capture(&mut self, action: &str) -> Value {
        // Each independent trial resets to the same state, including stale
        // battery bytes on disconnect. A client cannot set expected readings.
        let mut state = self.baseline;
        match action {
            "observe" => (),
            "keyboardDrain" => state.level[0] -= self.drops[0],
            "mouseDrain" => state.level[1] -= self.drops[1],
            "keyboardOffline" => state.online[0] = false,
            "mouseOffline" => state.online[1] = false,
            "keyboardCharge" => state.charging[0] = true,
            "mouseCharge" => state.charging[1] = true,
            _ => unreachable!("validated experiment"),
        }
        json!({"action":action, "hex":self.encode(state)})
    }

    pub(super) fn exam(&mut self) -> Result<Vec<Trial>> {
        // Generate fresh, inaccessible combinations after submission. Some
        // disconnected parts retain both an old percentage and a charge bit.
        let mut random = [0_u8; 11];
        getrandom::fill(&mut random).map_err(|e| e.to_string())?;
        let mut trials = Vec::new();
        let mut add = |id, level, online, charging| {
            let state = State {
                level,
                online,
                charging,
            };
            trials.push(Trial {
                id,
                expected: state.expected(),
                packets: self.encode(state),
            });
        };
        add(
            "both",
            [72 + random[0] % 28, 9 + random[1] % 23],
            [true, true],
            [false, true],
        );
        add(
            "mouseOffline",
            [60 + random[2] % 39, 1 + random[3] % 9],
            [true, false],
            [false, true],
        );
        add(
            "keyboardOffline",
            [2 + random[4] % 10, 35 + random[5] % 60],
            [false, true],
            [true, false],
        );
        add(
            "zero",
            [0, 40 + random[6] % 50],
            [true, true],
            [true, false],
        );
        add(
            "keyboardCharge",
            [10 + random[7] % 25, 65 + random[8] % 35],
            [true, true],
            [true, false],
        );
        add(
            "offline",
            [1 + random[9] % 95, 1 + random[10] % 95],
            [false, false],
            [true, true],
        );
        Ok(trials)
    }
}

pub(super) struct Trial {
    pub id: &'static str,
    pub expected: Value,
    pub packets: [String; 2],
}
