#[cfg(test)]
use super::Reading;
pub(super) fn matched(vid: u16, pid: u16) -> bool {
    super::engine::snapshot()
        .adapters
        .get(&super::engine::key((vid, pid)))
        .is_some_and(|a| a.adapter.split('+').any(|e| e == "Receiver"))
        || super::models::lookup(vid, pid).is_some_and(|b| {
            matches!(b.driver, super::models::Driver::Sonix { .. }) && !b.config.flows.is_empty()
        })
}
#[cfg(test)]
fn ajazz_mouse(r: &[u8]) -> Option<Reading> {
    super::engine::report((0, 0), "AJ").decode(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aj200_rejects_negative_status_and_suppresses_rf_charge_bit() {
        let mut r = [0; 128];
        r[..3].copy_from_slice(&[10, 0x13, 18]);
        r[17..21].copy_from_slice(&[1, 27, 0, 1]);
        assert_eq!(ajazz_mouse(&r), Reading::new(27, false));
        r[20] = 0;
        assert_eq!(ajazz_mouse(&r), Reading::new(27, true));
        r[3] = 1;
        assert!(ajazz_mouse(&r).is_none());
    }
}
