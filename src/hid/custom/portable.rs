//! Files and public posts use the same fixed-width hex as the device picker.
//! Keep typed numbers on the internal command bus and in the decoder.
use super::*;
use serde::{Deserializer, de::Error};

#[derive(Deserialize)]
#[serde(untagged)]
enum Number {
    Raw(u16),
    Hex(String),
}

impl Number {
    fn parse<E: Error, T: TryFrom<u16>>(self) -> std::result::Result<T, E> {
        let n = match self {
            Self::Raw(n) => n,
            Self::Hex(s) => {
                if s.len() != std::mem::size_of::<T>() * 2
                    || !s.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    return Err(E::custom("expected a fixed-width hexadecimal value"));
                }
                u16::from_str_radix(&s, 16).map_err(E::custom)?
            }
        };
        T::try_from(n).map_err(|_| E::custom("out of range"))
    }
}

pub(super) fn number<'de, D: Deserializer<'de>, T: TryFrom<u16>>(
    d: D,
) -> std::result::Result<T, D::Error> {
    Number::deserialize(d)?.parse()
}

pub(super) fn mask<'de, D: Deserializer<'de>, T: TryFrom<u16>>(
    d: D,
) -> std::result::Result<T, D::Error> {
    let n = Number::deserialize(d)?;
    match &n {
        Number::Hex(text) if text.len() == 2 => {
            let b: u8 = n.parse::<D::Error, _>()?;
            T::try_from(u16::from(b)).map_err(|_| D::Error::custom("invalid mask"))
        }
        _ => n.parse(),
    }
}

pub(super) fn optional_mask<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<u8>, D::Error> {
    Option::<Number>::deserialize(d)?
        .map(Number::parse)
        .transpose()
}

pub(super) fn bytes<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<u8>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Bytes {
        Raw(Vec<u8>),
        Text(String),
    }
    match Bytes::deserialize(d)? {
        Bytes::Raw(v) => Ok(v),
        Bytes::Text(s) => s
            .split_ascii_whitespace()
            .map(|b| Number::Hex(b.into()).parse())
            .collect(),
    }
}

pub(super) fn format(profile: &Profile) -> Value {
    let mut value = json!(profile);
    let src = &mut value["source"];
    for key in ["vid", "pid", "usagePage", "usage"] {
        src[key] = json!(format!("{:04X}", src[key].as_u64().unwrap()));
    }
    fn report(r: &mut Value) {
        r["reportId"] = json!(format!("{:02X}", r["reportId"].as_u64().unwrap()));
        fn packet(v: Option<&mut Value>) {
            if let Some(array) = v {
                *array = json!(
                    array
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|b| format!("{:02X}", b.as_u64().unwrap()))
                        .collect::<Vec<_>>()
                        .join(" ")
                );
            }
        }
        packet(r.get_mut("prefix"));
        packet(r.get_mut("prefixMask"));
        packet(r.pointer_mut("/query/bytes"));
        packet(r.pointer_mut("/query/branch/otherwise"));
    }
    fn masks(v: &mut Value) {
        match v {
            Value::Object(obj) => {
                for (key, item) in obj {
                    if matches!(key.as_str(), "mask" | "lastMask" | "equals")
                        && let Some(n) = item.as_u64()
                    {
                        *item = if n <= 255 {
                            json!(format!("{n:02X}"))
                        } else {
                            json!(format!("{n:04X}"))
                        };
                    } else {
                        masks(item);
                    }
                }
            }
            Value::Array(a) => a.iter_mut().for_each(masks),
            _ => {}
        }
    }
    masks(src);
    report(src);
    if let Some(reports) = src.get_mut("reports").and_then(Value::as_array_mut) {
        for item in reports {
            report(item);
        }
    }
    value
}
