"""Cross-check the pinned December audit with BatteryHub's executable rule files."""
import argparse
import csv
import io
import json
from collections import Counter
from pathlib import Path

from verify import devices


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]


def render():
    # Keep original README line numbers at c46ba83. Only parse the Devices
    # column: the protocol notes mention other products for comparison.
    table = devices((HERE / "device-requests.md").read_text(encoding="utf-8"), first_line=312)
    if len(table) != 457:
        raise ValueError(f"Expected 457 unique device IDs in the source table, found {len(table)}")
    bindings = {}
    for path in sorted((ROOT / "device-library/rules").glob("*.json")):
        row = json.loads(path.read_text(encoding="utf-8"))
        key = row.get("product") or row["id"]
        config = row.get("config", {})
        if ":" in key and "*" not in key:
            assert key not in bindings, key
            bindings[key] = (path, row["name"], row.get("adapter") or "HID", config)
        for flow in config.get("flows", []):
            source = flow.get("system", {})
            if source.get("transport") == "serial":
                vid, pid = source["product"]
                key = f"{vid:04X}:{pid:04X}"
                assert key not in bindings, key
                bindings[key] = (path, flow["name"], "Windows COM", {"flows": [flow]})

    out = io.StringIO(newline="")
    writer = csv.writer(out, lineterminator="\n")
    writer.writerow(["范围", "VID:PID", "变更", "本地规则名", "读取方式", "接入范围",
                     "规则文件", "协议依据", "上游PR或提交", "申请表标注确认", "BatteryHub实机验证"])
    seen = set()
    counts = Counter()
    with (HERE / "devices.csv").open(encoding="utf-8-sig", newline="") as f:
        for audit in csv.DictReader(f):
            key = audit["VID:PID"]
            assert key not in seen, key
            seen.add(key)
            source = table.pop(key, None)
            line = audit["上游README行"]
            if source != ((int(line), audit["设备组"]) if line else None):
                raise ValueError(f"{key}: source row or device group differs from devices.csv")
            path, name, adapter, config = bindings[key]
            assert any(config.get(k) for k in ("flows", "endpoints", "wireless", "notification", "radio")), key
            flows = config.get("flows", [])
            for flow in flows:
                assert flow["steps"] and flow["fields"], key
            offline = key == "1B1C:3A42"
            if offline:
                assert len(flows) == 1 and flows[0]["steps"][0]["op"] == "present"
                assert flows[0]["fields"][0]["offline"]
            change = "已有" if audit["精确规则"] == "有" else "新增"
            counts[change] += 1
            writer.writerow([audit["范围"], key, change, name, adapter,
                             "仅识别未配对" if offline else "电量读取路径",
                             path.relative_to(ROOT).as_posix(), audit["上游驱动"], audit["上游PR或提交"],
                             audit["申请表标注确认"], "未验证"])
    if table:
        raise ValueError(f"IDs missing from devices.csv: {', '.join(table)}")
    assert len(seen) == 487 and counts == {"已有": 22, "新增": 465}, counts
    return out.getvalue()


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit('Please run without -O to enable the audit checks.')
    parser = argparse.ArgumentParser()
    parser.add_argument("--write", action="store_true", help="regenerate the reviewed CSV")
    target = HERE / "coverage-v9.csv"
    data = render()
    if parser.parse_args().write:
        target.write_bytes(data.encode("utf-8-sig"))
    if target.read_text(encoding="utf-8-sig") != data:
        raise SystemExit("Reviewed bindings changed. Inspect the diff after running with --write.")
    print("487 exact bindings, 486 battery routes, 1 unpaired state")
