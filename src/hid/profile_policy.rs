//! Built-in drivers own their wire protocols. An opt-in driver can share one
//! existing read-only input poll with a custom decoder. Unknown products never
//! inherit a command, response format, cadence or component count from here.
use std::sync::{Mutex, MutexGuard};

pub(super) struct SharedInput {
    pub product: (u16, u16),
    pub collection: (u16, u16),
    pub report: (u8, u16),
    pub output: &'static [u8],
    pub prefix: &'static [u8],
    pub interval_sec: u16,
    pub via: &'static str,
    pub valid_frame: fn(&[u8]) -> bool,
    pub transaction: Mutex<()>,
}

const SHARED: &[&SharedInput] = &[&super::lark::INPUT];

pub(super) fn shared(pair: (u16, u16)) -> Option<&'static SharedInput> {
    SHARED.iter().copied().find(|d| d.product == pair)
}

pub(super) fn pause(pair: (u16, u16)) -> Result<Option<MutexGuard<'static, ()>>, String> {
    shared(pair)
        .map(|d| {
            d.transaction
                .try_lock()
                .map_err(|_| "正在读取设备，请稍后重试".to_owned())
        })
        .transpose()
}

pub(super) fn reserved(pair: (u16, u16)) -> bool {
    super::safety::blocked_product(pair) || super::lark::unsupported_variant(pair)
}
