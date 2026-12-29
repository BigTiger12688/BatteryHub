//! Typed, bounded wire layouts shared by RFCOMM, accessory bridges and BLE.
//! Offsets in Packet refer to unmodified frames. Layout offsets refer to the
//! extracted payload. Flow fields operate on the final interleaved level/charge pairs.
use serde::{Deserialize, Serialize};

macro_rules! spec {
    ($(#[$meta:meta])* $name:ident { $( $(#[$attr:meta])* $field:ident : $ty:ty ),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
        #[serde(deny_unknown_fields,rename_all="camelCase")]
        pub(crate) struct $name { $( $(#[$attr])* pub $field:$ty, )+ }
    };
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Integer {
    U8,
    Le16,
    Be16,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Check {
    Crc16Le,
    Crc16Be,
    ModbusLe,
    Crc32Le,
    Sum8,
}

spec!(RequestCheck {
    check: Check,
    from: u16,
    at: u16
});
impl RequestCheck {
    pub fn valid(&self, len: usize) -> bool {
        let width = match self.check {
            Check::Sum8 => 1,
            Check::Crc32Le => 4,
            _ => 2,
        };
        self.from < self.at && self.at as usize + width <= len
    }
}
spec!(Length {
    at: u16,
    format: Integer,
    mask: u16,
    add: i16,
    min: u16,
    max: u16
});
impl Length {
    fn valid(&self) -> bool {
        self.at < 8192 && self.min <= self.max && self.max <= 8192 && self.mask != 0
    }
}
// A predicate consists of [offset, mask, accepted minimum, accepted maximum].
pub(crate) type Predicate = [u8; 4];
fn predicates(items: &[Predicate]) -> bool {
    items.len() <= 32 && items.iter().all(|p| p[2] <= p[3])
}
spec!(Packet {
    prefix:Vec<u8>, suffix:Vec<u8>, newest:bool, service:Option<usize>,
    end:Length, check:Check, check_from:u16, payload:u16,
    #[serde(default)] when: Vec<Predicate>,
    #[serde(default)] signatures: Vec<(u8,Vec<u8>)>,
    command_at:Option<u8>, inner_length:Option<Length>,
    decoder: Option<Decoder>
});
impl Packet {
    pub fn valid(&self, services: usize) -> bool {
        (1..=64).contains(&self.prefix.len())
            && self.suffix.len() <= 64
            && self.service.is_none_or(|i| i < services)
            && self.end.valid()
            && self.check_from <= self.end.min
            && self.payload <= self.end.min
            && predicates(&self.when)
            && self.signatures.len() <= 32
            && self
                .signatures
                .iter()
                .all(|(_, v)| (1..=64).contains(&v.len()))
            && self.inner_length.as_ref().is_none_or(Length::valid)
            && self.decoder.as_ref().is_none_or(Decoder::valid)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    deny_unknown_fields,
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Decoder {
    Fixed {
        layouts: Vec<Layout>,
    },
    Tlv {
        level_tag: u8,
        charge_tag: u8,
        charge_value: u8,
        parts: u8,
        positive: bool,
    },
    Records {
        records: Records,
    },
}
impl Decoder {
    fn valid(&self) -> bool {
        match self {
            Self::Fixed { layouts } => valid_layouts(layouts),
            Self::Tlv {
                parts,
                level_tag,
                charge_tag,
                ..
            } => (1..=3).contains(parts) && level_tag != charge_tag,
            Self::Records { records } => records.valid(),
        }
    }
}
spec!(Layout {
    #[serde(default)] when:Vec<Predicate>,
    min:u8, single:bool, positive:bool,
    // [slot, level offset, level mask, optional status offset, status mask, charging value]
    fields: Vec<(u8,u8,u8,Option<u8>,u8,u8)>
});
pub fn valid_layouts(layouts: &[Layout]) -> bool {
    (1..=32).contains(&layouts.len())
        && layouts.iter().all(|l| {
            predicates(&l.when)
                && (1..=3).contains(&l.fields.len())
                && l.fields.iter().all(|f| f.0 < 3 && f.2 != 0)
        })
}
spec!(Records {
    stride:u8, max_count:u8, id_at:u8, level_at:u8, level_mask:u8, status_at:u8, status_mask:u8,
    slots:Vec<[u8;2]>, charging:Vec<u8>, #[serde(default)] invalid:Vec<u8>,
    #[serde(default)] skip_zero:Vec<u8>, #[serde(default)] when:Vec<Predicate>,
    #[serde(default)] keep_valid:bool
});
impl Records {
    fn valid(&self) -> bool {
        self.max_count != 0
            && self.level_mask != 0
            && [self.id_at, self.level_at, self.status_at]
                .iter()
                .all(|&i| i < self.stride)
            && predicates(&self.when)
            && self.when.iter().all(|p| p[0] < self.stride)
            && (1..=32).contains(&self.slots.len())
            && self.slots.iter().all(|v| v[1] <= 3)
    }
}
spec!(Accessory {
    prefix: Vec<u8>, records: Records, receive_ms:u16, merge_ms:u16
});
impl Accessory {
    pub fn valid(&self) -> bool {
        (1..=64).contains(&self.prefix.len())
            && self.records.valid()
            && (1..=10000).contains(&self.receive_ms)
            && self.merge_ms <= self.receive_ms
    }
}
spec!(TaggedStream {
    prefix: Vec<u8>, group:u8, #[serde(default)] extended: Vec<u8>,
    tag_width:u8, length_width:u8, tag_in_body:bool, max_body:u16,
    model_tag:u16, model_bytes:u8, address_tag:u16, battery_tag:u16,
    expected_model:Option<u16>, #[serde(default)] reverse_address:bool,
    level_mask:u8, charge_mask:u8, speaker:bool
});
impl TaggedStream {
    pub fn valid(&self) -> bool {
        self.prefix.len() <= 32
            && (1..=2).contains(&self.length_width)
            && (1..=2).contains(&self.tag_width)
            && (1..=8).contains(&self.model_bytes)
            && self.max_body > 0
            && self.max_body <= 8192
            && self.level_mask != 0
    }
}
spec!(#[derive(Default)] Escaped {
    start:u8, end:u8, escape:u8, escape_bit:u8, data:u8, ack:u8, sequence_mask:u8,
    response_add:u8, ignore_variant:Vec<u8>, length_bytes:u8
});
impl Escaped {
    pub fn valid(&self) -> bool {
        self.data != self.ack
            && self.start != self.end
            && self.start != self.escape
            && self.end != self.escape
            && self.escape_bit != 0
            && [self.start, self.end, self.escape]
                .iter()
                .all(|v| v & self.escape_bit == self.escape_bit)
            && self.sequence_mask != 0
            && (1..=4).contains(&self.length_bytes)
    }
}
spec!(#[derive(Default)] Capabilities {
    prefix:Vec<u8>, stride:u8, code_at:u8, single: Vec<(u8,Vec<u8>)>, pair:Vec<[u8;2]>, case:Vec<[u8;2]>
});
impl Capabilities {
    pub fn valid(&self) -> bool {
        self.prefix.len() <= 32
            && self.stride > self.code_at
            && self.single.len() <= 32
            && self.single.iter().all(|(_, v)| (1..=16).contains(&v.len()))
            && self.pair.len() <= 32
            && self.case.len() <= 32
    }
}
spec!(#[derive(Default)] ModelCode {width:u8, digits:u8, prefix:String, dual_prefix:Vec<String>, version_digits:u8, separator:u8});
impl ModelCode {
    pub fn valid(&self) -> bool {
        self.width >= self.digits
            && self.digits > 0
            && self.prefix.len() <= self.digits as usize
            && (1..=16).contains(&self.version_digits)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    deny_unknown_fields,
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Broadcast {
    Service {
        section: u8,
        prefix: Vec<u8>,
        tags: Vec<u8>,
        length_shift: u8,
        level_mask: u8,
        charge_mask: u8,
    },
    Manufacturer {
        company: u16,
        instance: String,
        tag: u8,
        size: u8,
        when: Vec<Predicate>,
        model_at: u8,
        model_high: u8,
        single: Vec<u16>,
        speakers: Vec<u16>,
        order: [u8; 2],
        max: u8,
        factor: u8,
        fields: [[u8; 5]; 3],
    },
}
impl Broadcast {
    pub fn valid(&self) -> bool {
        match self {
            Self::Service {
                prefix,
                tags,
                length_shift,
                level_mask,
                ..
            } => {
                !prefix.is_empty()
                    && !tags.is_empty()
                    && (1..=7).contains(length_shift)
                    && *level_mask != 0
            }
            Self::Manufacturer {
                instance,
                size,
                when,
                model_at,
                order,
                max,
                factor,
                fields,
                ..
            } => {
                !instance.is_empty()
                    && predicates(when)
                    && model_at.saturating_add(1) < *size
                    && order[0] < *size
                    && *factor > 0
                    && u16::from(*max) * u16::from(*factor) <= 100
                    && fields
                        .iter()
                        .all(|f| f[0] < *size && f[1] < 8 && f[3] < *size)
            }
        }
    }
}
spec!(Dedup{
    manufacturer:u16, bluetooth_name:String, aliases:Vec<(String,String,String,[u16;2])>
});
impl Dedup {
    pub fn valid(&self) -> bool {
        !self.bluetooth_name.is_empty()
            && self.aliases.len() <= 32
            && self
                .aliases
                .iter()
                .all(|(k, n, _, _)| !k.is_empty() || !n.is_empty())
    }
}
// Local, read-only status table. The application chooses the transport.
// Installed rules supply the length-framed protobuf schema and field mapping.
spec!(ControllerFeed {
    pipe: String, marker: String, request: Vec<u8>, timeout_ms: u16,
    response: [u32; 2], success: [u32; 2], table: [u32; 2],
    require: Vec<[u32; 2]>, name: u32, identity: u32, level: u32,
});
impl ControllerFeed {
    pub fn valid(&self) -> bool {
        let valid_field = |n: u32| (1..=536_870_911).contains(&n);
        let keys = [self.name, self.identity, self.level];
        (1..=64).contains(&self.pipe.len())
            && self.pipe.as_bytes()[0].is_ascii_alphanumeric()
            && self
                .pipe
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            && (1..=32).contains(&self.marker.len())
            && self.marker.is_ascii()
            && (1..=64).contains(&self.request.len())
            && (20..=500).contains(&self.timeout_ms)
            && self.table.into_iter().all(valid_field)
            && [self.response[0], self.success[0], self.table[0]]
                .into_iter()
                .all(valid_field)
            && self.response[0] != self.success[0]
            && self.table[0] != self.response[0]
            && self.table[0] != self.success[0]
            && (1..=16).contains(&self.require.len())
            && keys.into_iter().all(valid_field)
            && keys[0] != keys[1]
            && keys[1] != keys[2]
            && keys[0] != keys[2]
            && self.require.iter().enumerate().all(|(i, &[n, _])| {
                valid_field(n) && !keys.contains(&n) && self.require[..i].iter().all(|v| v[0] != n)
            })
    }
}
spec!(Polling {
    interval:u16, retry:Vec<u16>, expiry:u16, clear_on_failure:bool, trend:Option<[u8;4]>,
    #[serde(default,skip_serializing_if="std::ops::Not::not")] listen:bool,
    #[serde(default,skip_serializing_if="Option::is_none")] freshness_sec:Option<u16>
});
impl Polling {
    pub fn valid(&self) -> bool {
        self.interval >= 5
            && (1..=16).contains(&self.retry.len())
            && self.retry.iter().all(|&v| v >= 5)
            && self.expiry > 0
            && self.freshness_sec.is_none_or(|s| s <= self.expiry)
            && self
                .trend
                .is_none_or(|[a, b, c, d]| a > 0 && b > 0 && c > 0 && d <= 100)
    }
}
