//! A support trial is a one-shot read of a reviewed profile, not an enrollment.
//! The fingerprint identifies the exact rule; it is not a publisher signature.
use super::*;
use sha2::{Digest, Sha256};

pub(super) fn fingerprint(profile: &Profile) -> Result<String> {
    let bytes = serde_json::to_vec(&json!(profile)).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_IMPORT {
        return Err("导入文件不能超过 64 KiB".into());
    }
    Ok(format!("{:x}", Sha256::digest(&bytes)))
}

fn trial_fingerprint(profile: &Profile) -> Result<String> {
    // A later catalog can supply an implicit target. It must not change the
    // public receipt printed on an earlier trial, or change any request bytes.
    if profile.layout().library_rule.is_some() {
        let mut standalone = profile.clone();
        let (Source::Input(layout) | Source::Feature(layout)) = &mut standalone.source;
        layout.library_rule = None;
        let mut rebound = standalone.clone();
        rebound.match_new_binding(&super::super::engine::snapshot());
        if &rebound == profile {
            return fingerprint(&standalone);
        }
    }
    fingerprint(profile)
}

pub(super) fn command(action: &str, data: &Value) -> Result<Value> {
    let profile = parse_personal(data, true)?;
    let fingerprint = trial_fingerprint(&profile)?;
    if action == "trialProfile" {
        return Ok(json!({"profile":profile,"fingerprint":fingerprint}));
    }
    if data["confirm"] != true || data["fingerprint"] != fingerprint {
        return Err("请先确认设备及读取协议".into());
    }
    profile.require_query_consent(data)?;
    let release = data
        .get("release")
        .map(|v| {
            v.as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .ok_or("设备或规则已变化，请重新测试")
        })
        .transpose()?;
    assistant::support_read(profile, release)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_profiles_need_per_read_consent() {
        let src = include_str!("../../../docs/custom-device.lark-a2.json");
        let mut req = command("trialProfile", &json!({"json":src})).unwrap();
        req["confirm"] = json!(true);
        assert_eq!(
            command("trialRead", &req).unwrap_err(),
            "请先在桌面核对并授权当前配置的厂商查询"
        );
    }

    #[test]
    fn trial_is_bound_to_the_validated_profile_before_any_io() {
        let src = include_str!("../../../docs/custom-device.example.json");
        let checked = command("trialProfile", &json!({"json":src})).unwrap();
        let mut req = checked.clone();
        assert_eq!(checked["fingerprint"].as_str().unwrap().len(), 64);
        assert_eq!(command("trialProfile", &req).unwrap(), checked);
        assert!(command("trialRead", &req).is_err());
        req["confirm"] = json!(true);
        req["profile"]["name"] = json!("Changed");
        assert_eq!(
            command("trialRead", &req).unwrap_err(),
            "请先确认设备及读取协议"
        );
        req = checked;
        req["confirm"] = json!(true);
        req["release"] = json!(65536);
        assert_eq!(
            command("trialRead", &req).unwrap_err(),
            "设备或规则已变化，请重新测试"
        );
        assert!(
            command(
                "trialProfile",
                &json!({"json":src.replace("60,", "60,\"intervalSec\":15,")})
            )
            .is_err()
        );
    }
}
