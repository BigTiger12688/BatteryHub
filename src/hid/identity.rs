//! Local evidence for calibration only. Keep canonical device keys stable across
//! cable/radio transitions and never expose serials in the UI, exports or logs.
use super::{Device, DeviceInfo};
use sha2::{Digest, Sha256};

fn fingerprint(pair: (u16, u16), serial: Option<&str>, release: u16) -> Option<String> {
    // Some receivers report placeholders or no serial at all. A version can
    // separate hardware revisions, but must not be compared with a serial.
    let serial = serial.map(str::trim).filter(|s| {
        s.len() >= 4
            && !s.chars().any(char::is_control)
            && !s.bytes().all(|c| c == s.as_bytes()[0])
            && !matches!(
                s.to_ascii_lowercase().as_str(),
                "none" | "unknown" | "default" | "serial" | "12345678" | "1234567890"
            )
    });
    let mut digest = Sha256::new();
    digest.update(b"BatteryHub/HID/learning/v1");
    digest.update(pair.0.to_be_bytes());
    digest.update(pair.1.to_be_bytes());
    let kind = if let Some(serial) = serial {
        digest.update(serial.as_bytes());
        's'
    } else if !matches!(release, 0 | 0xffff) {
        digest.update(release.to_be_bytes());
        'r'
    } else {
        // A USB path can change on every reconnect. Its absence is not
        // evidence that a different battery was attached.
        return None;
    };
    let hash = digest.finalize();
    let value = u128::from_be_bytes(hash[..16].try_into().ok()?);
    Some(format!("{}:{kind}={value:032x}", super::engine::key(pair)))
}

pub(super) fn signature(info: &DeviceInfo) -> Option<String> {
    fingerprint(
        (info.vendor_id(), info.product_id()),
        info.serial_number(),
        info.release_number(),
    )
}

// Short-lived transport caches are endpoint-specific. A recycled Windows
// path must not revive an old report after a unit or revision change.
pub(super) fn cache_key(info: &DeviceInfo) -> String {
    transport_key(
        info.path().to_bytes(),
        signature(info),
        info.release_number(),
    )
}

fn transport_key(endpoint: &[u8], id: Option<String>, release: u16) -> String {
    let mut path = format!("{}:{release:04X}", super::opaque(endpoint));
    if let Some(id) = id {
        path.push_str(&id);
    }
    path
}

pub(crate) fn distinct(a: &Device, b: &Device) -> bool {
    // A shared model key does not make a mouse and headset one battery.
    let specific = |k: &str| !matches!(k, "" | "other" | "battery");
    if a.kind != b.kind && specific(&a.kind) && specific(&b.kind) {
        return true;
    }
    fn scope(d: &Device) -> Option<(&str, &str)> {
        d.battery_identity.as_deref()?.split_once('=')
    }
    matches!((scope(a),scope(b)),(Some((ak,av)),Some((bk,bv))) if ak==bk && av!=bv)
}

impl Device {
    pub(in crate::hid) fn with_hid(self, info: &DeviceInfo) -> Self {
        self.with_hid_identity(info)
            .with_product((info.vendor_id(), info.product_id()))
    }
    // A receiver can be paired with a different child without changing the
    // receiver's own USB metadata. Include only an actual model/slot report.
    pub(in crate::hid) fn with_child(mut self, info: &DeviceInfo, slot: u8, child: u32) -> Self {
        if matches!(child, 0 | 0xffff | 0xffffffff) {
            return self;
        }
        let base = self.battery_identity.as_deref().unwrap_or_default();
        let kind = base.split_once('=').map_or("c", |v| v.0);
        let mut digest = Sha256::new();
        digest.update(base);
        digest.update([slot]);
        digest.update(child.to_be_bytes());
        let hash = digest.finalize();
        let value = u128::from_be_bytes(hash[..16].try_into().unwrap());
        let scope = if kind == "c" {
            format!(
                "{}:c",
                super::engine::key((info.vendor_id(), info.product_id()))
            )
        } else {
            format!("{kind}c")
        };
        self.battery_identity = Some(format!("{scope}={value:032x}"));
        self
    }
    pub(in crate::hid) fn with_hid_identity(mut self, info: &DeviceInfo) -> Self {
        self.hid_route = Some(super::path_token(info.path().to_bytes()));
        self.battery_identity = signature(info);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transport_keys_distinguish_firmware_even_when_calibration_identity_is_stable() {
        let signature = |release| fingerprint((12, 34), Some("a-private-serial"), release);
        let key = |path: &[u8], release| transport_key(path, signature(release), release);
        assert_eq!(signature(1), signature(2));
        assert_ne!(key(b"path", 1), key(b"path", 2));
        assert_ne!(key(b"path", 1), key(b"other", 1));
        assert!(!key(b"path", 1).contains("a-private-serial"));
    }
    #[test]
    fn evidence_is_private_and_does_not_depend_on_a_port_or_firmware_when_serial_available() {
        let id = (0x1234, 0x5678);
        let x = fingerprint(id, Some("  test-001 "), 1).unwrap();
        assert!(x.starts_with("1234:5678:s="));
        assert_eq!(Some(x.clone()), fingerprint(id, Some("test-001"), 2));
        assert_ne!(Some(x.clone()), fingerprint(id, Some("test-002"), 1));
        assert!(!x.contains("test-001"));
        let d = Device {
            battery_identity: Some(x.clone()),
            ..Device::default()
        };
        assert!(!serde_json::to_string(&d).unwrap().contains(&x));
        assert!(!d.external_reading().to_string().contains(&x));
    }
    #[test]
    fn missing_metadata_and_transport_changes_do_not_establish_replacement() {
        let id = (0x1111, 0x2222);
        let d = |battery_identity| Device {
            battery_identity,
            ..Default::default()
        };
        let old = d(fingerprint(id, None, 1));
        assert!(distinct(&old, &d(fingerprint(id, None, 2))));
        assert!(!distinct(&old, &d(fingerprint(id, Some("123-456"), 1))));
        assert!(!distinct(&old, &d(fingerprint((0x1111, 0x4444), None, 2))));
        assert!(!distinct(&old, &d(None)));
        for unavailable in [None, Some("0000"), Some("unknown"), Some("FFFF"), Some("")] {
            assert_eq!(fingerprint(id, unavailable, 0), None);
            assert_eq!(fingerprint(id, unavailable, 0xffff), None);
            assert_eq!(fingerprint(id, unavailable, 1), old.battery_identity);
        }
    }
}
