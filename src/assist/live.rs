//! Device-scoped client tools. Live bindings and reports never enter a draft.
use super::*;
mod cycle_lab;
mod observed;
pub(super) use cycle_lab::CycleLab;
mod traffic;
pub(super) use traffic::usb_capture;

const SELECT: &str = "请选择同一接口的 1 到 8 份报告。";
const DENIED: &str = "当前任务未连接设备。";
const SCOPE: &str = "请用 selectReports 切换到所需的设备报告。";
const LABEL: &str = "采样说明最多 80 个字符，不能换行。";
const LABEL_PATH: &str = "请从状态标注中移除设备路径、反斜杠和 HID#。";
const REVOKE: &str = "请先撤销当前完整报告授权。";
// The reply travels over a bounded IPC frame. Evict old rows, never deny a new read.
const SNAPSHOT_HISTORY: usize = 24;

pub(super) struct Live {
    binding: custom::CaptureBinding,
    selected: Vec<usize>,
    captures: Vec<Value>,
    usb: Option<traffic::Usb>,
    device_tools: bool,
}

fn selection(data: &Value) -> Result<Vec<usize>> {
    let indexes: Vec<usize> = serde_json::from_value(data.clone()).map_err(|_| SELECT)?;
    if !(1..=8).contains(&indexes.len())
        || indexes
            .iter()
            .enumerate()
            .any(|(i, n)| *n > 255 || indexes[..i].contains(n))
    {
        return Err(SELECT.into());
    }
    Ok(indexes)
}

fn validate_selection(target: &Value, indexes: &[usize]) -> Result<()> {
    let mut collection = None;
    for &index in indexes {
        let r = reports(target).get(index).ok_or(SELECT)?;
        let pair = (
            r["usagePage"].as_u64().ok_or(SELECT)?,
            r["usage"].as_u64().ok_or(SELECT)?,
        );
        // Inventory already filters consumer reports by field usage. CaptureBinding
        // rechecks the descriptor, report ID and length before accessing hardware.
        if (pair != (0x0c, 1) && !(0xff00..=0xffff).contains(&pair.0))
            || !(1..=0xffff).contains(&pair.1)
            || !matches!(r["type"].as_str(), Some("input" | "feature"))
            || !matches!(r["length"].as_u64(), Some(2..=256))
            || !matches!(r["reportId"].as_u64(), Some(0..=255))
            || r["vid"] != target["vid"]
            || r["pid"] != target["pid"]
            || collection.replace(pair).is_some_and(|v| v != pair)
        {
            return Err(SELECT.into());
        }
    }
    Ok(())
}

// Validate before using a capture slot as well as when assembling a model
// request. A single rejected label must not invalidate an entire session.
pub(crate) fn check_capture_label(value: &str) -> std::result::Result<(), &'static str> {
    if value.chars().count() > 80 || value.chars().any(char::is_control) {
        return Err(LABEL);
    }
    if value.contains('\\') || value.to_ascii_lowercase().contains("hid#") {
        return Err(LABEL_PATH);
    }
    Ok(())
}

fn label(data: &Value) -> Result<&str> {
    let value = match data.get("label") {
        None => "",
        Some(value) => value.as_str().ok_or(LABEL)?,
    };
    check_capture_label(value)?;
    Ok(value.trim())
}

impl Live {
    #[cfg(test)]
    pub(super) fn offline_usb() -> Self {
        Self {
            binding: custom::CaptureBinding::offline_fixture(),
            selected: vec![0],
            captures: vec![],
            usb: Some(traffic::Usb::default()),
            device_tools: true,
        }
    }

    fn view(&self) -> Value {
        let mut value = json!({"canTestQueries":self.device_tools && self.usb.is_some(),"canSelectReports":self.device_tools,"canCapture":!self.selected.is_empty(), "recipient":"client",
            "reports":self.selected,"historyCapacity":SNAPSHOT_HISTORY,"captures":self.captures,"analysis":super::usb_analysis::snapshots(&self.captures)});
        if let Some(usb) = &self.usb {
            value["usb"] = usb.view();
        }
        value
    }

    fn requested(&self, data: &Value) -> Result<(Vec<usize>, usize)> {
        let indexes = match data.get("reports") {
            Some(v) => selection(v)?,
            None => self.selected.clone(),
        };
        if indexes.iter().any(|index| !self.selected.contains(index)) {
            return Err(SCOPE.into());
        }
        let count = match data.get("count") {
            Some(v) => v.as_u64().filter(|n| (1..=3).contains(n)).ok_or(SCOPE)? as usize,
            None => 1,
        };
        Ok((indexes, count))
    }

    fn append(
        &mut self,
        target: &Value,
        indexes: &[usize],
        frames: &[Vec<u8>],
        note: &str,
        source: &str,
    ) -> Result<()> {
        if indexes.len() != frames.len() || !(1..=8).contains(&indexes.len()) {
            return Err(SCOPE.into());
        }
        let mut hex = vec![];
        for (&index, bytes) in indexes.iter().zip(frames) {
            let r = reports(target).get(index).ok_or(SCOPE)?;
            if !self.selected.contains(&index)
                || r["length"] != bytes.len()
                || bytes.first().is_none_or(|id| r["reportId"] != *id)
            {
                return Err(SCOPE.into());
            }
            hex.push(
                bytes
                    .iter()
                    .map(|b| format!("{b:02X}"))
                    .collect::<Vec<_>>()
                    .join(" "),
            );
        }
        let seq = self
            .captures
            .last()
            .and_then(|row| row["seq"].as_u64())
            .unwrap_or_default()
            + 1;
        if self.captures.len() >= SNAPSHOT_HISTORY {
            self.captures.remove(0);
        }
        self.captures.push(json!({"seq":seq,"reports":indexes,
            "hex":hex,"label":note,"source":source}));
        Ok(())
    }

    // Match replies by collection, report type, ID and size, not by position in
    // the submitted profile. Unselected replies stay private to the decoder.
    fn query_slots(&self, target: &Value, profile: &Value) -> Vec<(usize, usize)> {
        let src = &profile["source"];
        profile_reports(src)
            .enumerate()
            .filter_map(|(slot, part)| {
                self.selected
                    .iter()
                    .copied()
                    .find(|&i| {
                        let r = &target["reports"][i];
                        ["usagePage", "usage", "vid", "pid"]
                            .iter()
                            .all(|k| r[k] == src[k])
                            && ["reportId", "length", "type"]
                                .iter()
                                .all(|k| r[k] == part[k])
                    })
                    .map(|index| (slot, index))
            })
            .collect()
    }
}

impl Task {
    // Copying the prompt binds the device, never starts a capture. An existing
    // client keeps its exact binding, token and evidence across prompt copies.
    pub(super) fn open_device_tools(&mut self) -> Result<()> {
        if self.live.is_some() || self.practice.is_some() || self.lab_only() || self.metadata_only()
        {
            return Ok(());
        }
        let target = &self.draft.target;
        let options = reports(target);
        let source = &self.draft.profile["source"];
        let best = options
            .iter()
            .max_by_key(|r| {
                let duplex = ["outputIds", "featureIds"]
                    .iter()
                    .any(|k| r[*k].as_array().is_some_and(|a| !a.is_empty()));
                (
                    source.is_object()
                        && r["usagePage"] == source["usagePage"]
                        && r["usage"] == source["usage"],
                    duplex,
                    r["type"] == "input",
                )
            })
            .ok_or(SELECT)?;
        let selected = options
            .iter()
            .enumerate()
            .filter(|(_, r)| r["usagePage"] == best["usagePage"] && r["usage"] == best["usage"])
            .map(|(i, _)| i)
            .take(8)
            .collect();
        self.bind_reports(selected)
    }

    fn bind_reports(&mut self, selected: Vec<usize>) -> Result<()> {
        let target = &self.draft.target;
        validate_selection(target, &selected)?;
        let enabled = custom::usb_status() == "ready";
        if let Some(live) = &mut self.live {
            if live.selected == selected {
                if enabled && live.usb.is_none() {
                    live.usb = Some(traffic::Usb::default());
                }
                return Ok(());
            }
            if live.usb.as_ref().is_some_and(|u| u.running.is_some()) {
                return Err(traffic::BUSY.into());
            }
        }
        let binding = custom::CaptureBinding::bind(target.clone(), selected.clone())?;
        self.live = Some(Live {
            binding,
            selected,
            captures: vec![],
            usb: enabled.then(traffic::Usb::default),
            device_tools: true,
        });
        Ok(())
    }

    pub(super) fn select_reports(&mut self, data: &Value) -> Result<Value> {
        if !self.live.as_ref().is_some_and(|l| l.device_tools) {
            return Err(DENIED.into());
        }
        let selected = selection(&data["reports"])?;
        self.bind_reports(selected)?;
        Ok(self.inspect())
    }

    pub(super) fn automatic_trials(&self) -> bool {
        self.live
            .as_ref()
            .is_some_and(|l| l.device_tools && l.usb.is_some())
    }

    // Check current USB evidence again, including for resumed or replaced drafts.
    pub(super) fn client_trial(&self) -> Result<Option<Value>> {
        let Some(live) = self
            .live
            .as_ref()
            .filter(|l| l.device_tools && l.usb.is_some())
        else {
            return Ok(None);
        };
        let p = &self.draft.profile;
        if !has_query(p)
            || live.query_slots(&self.draft.target, p).len()
                != profile_reports(&p["source"]).count()
        {
            return Err(SCOPE.into());
        }
        self.check_usb_proposal(p)?;
        Ok(Some(json!({"profile":p,"confirmQuery":true})))
    }

    pub(super) fn can_capture(&self) -> bool {
        self.live
            .as_ref()
            .is_some_and(|live| !live.selected.is_empty())
    }

    pub(super) fn with_live(&self, mut value: Value) -> Value {
        if let Some(live) = &self.live {
            value["live"] = live.view();
        }
        value
    }

    fn rotate_access(&mut self) -> Result<()> {
        let fresh = id()?;
        self.external = false;
        self.id = fresh;
        self.live = None;
        Ok(())
    }

    pub(super) fn desktop_view(&self) -> Value {
        let mut out = self.view();
        if let Some(local) = &self.local_usb {
            out["localUsb"] =
                json!({"reports":local.selected,"usb":local.usb.as_ref().map(traffic::Usb::view)});
        }
        out
    }

    pub(super) fn grant_local(&mut self, data: &Value) -> Result<()> {
        if self.live.is_some()
            || self.local_usb.is_some()
            || self.practice.is_some()
            || self.lab_only()
            || data["confirm"] != true
        {
            return Err(DENIED.into());
        }
        label(data)?;
        let selected = selection(&data["reports"])?;
        validate_selection(&self.draft.target, &selected)?;
        let binding = custom::CaptureBinding::bind(self.draft.target.clone(), selected.clone())?;
        self.rotate_access()?;
        self.local_usb = Some(Live {
            binding,
            selected,
            captures: vec![],
            usb: Some(traffic::Usb::default()),
            device_tools: false,
        });
        Ok(())
    }

    fn share_local(&mut self, data: &Value) -> Result<()> {
        let local = self.local_usb.as_ref().ok_or(DENIED)?;
        let usb = local.usb.as_ref().ok_or(DENIED)?;
        if data["confirm"] != true
            || data["usb"] != true
            || data["shareLocal"] != true
            || data["reports"] != json!(local.selected)
            || usb.running.is_some()
            || data["sequences"] != json!(usb.traces.iter().map(|t| &t["seq"]).collect::<Vec<_>>())
        {
            return Err(DENIED.into());
        }
        // Keep the exact binding, original observations and sequence numbers.
        self.rotate_access()?;
        let live = self.local_usb.take().ok_or(DENIED)?;
        self.live = Some(live);
        Ok(())
    }

    pub(super) fn grant_capture(&mut self, data: &Value) -> Result<()> {
        if self.live.is_some() {
            return Err(REVOKE.into());
        }
        if data["confirm"] != true || self.practice.is_some() {
            return Err(DENIED.into());
        }
        if data["recipient"] != "client" || data.get("baseUrl").is_some() {
            return Err(DENIED.into());
        }
        if self.local_usb.is_some() || data.get("shareLocal").is_some() {
            return self.share_local(data);
        }
        let usb = match data.get("usb") {
            None | Some(Value::Bool(false)) => None,
            Some(Value::Bool(true)) => match custom::usb_status() {
                "ready" => Some(traffic::Usb::default()),
                "access" => return Err("USBPcap 需要管理员权限。".into()),
                _ => return Err("未检测到 USBPcap 驱动。".into()),
            },
            _ => return Err(DENIED.into()),
        };
        let selected = selection(&data["reports"])?;
        validate_selection(&self.draft.target, &selected)?;
        let binding = custom::CaptureBinding::bind(self.draft.target.clone(), selected.clone())?;
        self.rotate_access()?;
        self.live = Some(Live {
            device_tools: false,
            binding,
            selected,
            captures: vec![],
            usb,
        });
        Ok(())
    }

    pub(super) fn revoke_capture(&mut self) -> Result<()> {
        if self.external || self.live.is_some() || self.local_usb.is_some() {
            self.rotate_access()?;
            self.local_usb = None;
        }
        Ok(())
    }

    pub(super) fn authorize_sink(&self) -> Result<()> {
        if self.local_usb.is_some() {
            return Err(REVOKE.into());
        }
        Ok(())
    }

    pub(super) fn capture(&mut self, data: &Value) -> Result<Value> {
        let note = label(data)?;
        let live = self.live.as_mut().ok_or(DENIED)?;
        let (indexes, count) = live.requested(data)?;
        let packets = live.binding.snapshots(indexes.clone(), count)?;
        let received = packets.len();
        for frames in packets {
            live.append(&self.draft.target, &indexes, &frames, note, "read")?;
        }
        Ok(json!({"hardwareRead":true,
            "captures":&live.captures[live.captures.len()-received..]}))
    }

    pub(super) fn test_query(&mut self, data: Value, desktop: &Value) -> Result<Value> {
        let Some(live) = self.live.as_mut() else {
            return custom::command("test", data);
        };
        let mapping = live.query_slots(&self.draft.target, &self.draft.profile);
        // An assembled message is not a raw HID report. Keep the decoded
        // trial available and use the USB grant for physical fragment evidence.
        if mapping.is_empty() {
            return custom::command("test", data);
        }
        if profile_reports(&self.draft.profile["source"]).any(|r| r["query"]["stream"].is_object())
        {
            return custom::captured_test(&live.binding, &data, &mut vec![]);
        }
        let note = label(desktop)?;
        let mut replies = vec![];
        let trial = custom::captured_test(&live.binding, &data, &mut replies);
        if !replies.is_empty() {
            let (indexes, frames): (Vec<_>, Vec<_>) = mapping
                .into_iter()
                .map(|(slot, index)| (index, std::mem::take(&mut replies[slot])))
                .unzip();
            live.append(&self.draft.target, &indexes, &frames, note, "query")?;
        }
        trial
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grants_only_cover_one_vendor_collection() {
        let report = json!({"vid":1, "pid":2, "type":"input", "reportId":5, "length":64,
            "usagePage":0xff90, "usage":1});
        let mut target = json!({"vid":1,"pid":2,"reports":[report,report]});
        target["reports"][1]["type"] = json!("feature");
        assert!(validate_selection(&target, &[0, 1]).is_ok());
        assert!(validate_selection(&target, &[0, 2]).is_err());
        for (key, value) in [
            ("usagePage", json!(1)),
            ("usagePage", json!(0xff91)),
            ("usage", json!(2)),
            ("type", json!("output")),
            ("reportId", json!(256)),
            ("pid", json!(4)),
            ("length", json!(257)),
        ] {
            let mut other = target.clone();
            other["reports"][1][key] = value;
            assert!(validate_selection(&other, &[0, 1]).is_err(), "{key}");
        }
    }

    #[test]
    fn consumer_selection_requires_specific_collection_and_no_cross_collection() {
        let r = json!({"vid":1,"pid":2,"type":"input","reportId":4,"length":64,"usagePage":12,"usage":1});
        let mut target = json!({"vid":1,"pid":2,"reports":[r,r]});
        assert!(validate_selection(&target, &[0]).is_ok());
        target["reports"][1]["usage"] = json!(2);
        assert!(validate_selection(&target, &[1]).is_err());
        target["reports"][1]["usagePage"] = json!(0xff01);
        assert!(validate_selection(&target, &[0, 1]).is_err());
    }

    #[test]
    fn reject_duplicate_or_unbounded_capture_parameters() {
        for invalid in [
            json!([]),
            json!([1, 1]),
            json!([1, 2, 3, 4, 5, 6, 7, 8, 9]),
            json!([256]),
            json!([-1]),
        ] {
            assert!(selection(&invalid).is_err());
        }
        assert!(label(&json!({"label":"bad\nlabel"})).is_err());
        assert!(label(&json!({"label":"字".repeat(81)})).is_err());
        assert_eq!(label(&json!({"label":"  已接电  "})).unwrap(), "已接电");
    }

    #[test]
    fn device_paths_fail_before_starting_a_usb_observation() {
        for text in [r"\\?\HID#example", "HiD#example", r"C:\device"] {
            let args = json!({"label":text});
            assert_eq!(label(&args).unwrap_err(), LABEL_PATH);
            assert_eq!(usb_capture(None, args).unwrap_err(), LABEL_PATH);
        }
        let text = "TX1 3/4 · TX2 离线";
        assert_eq!(label(&json!({"label":text})).unwrap(), text);
    }
}
