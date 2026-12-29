"""Check the device request ledger against the local rule files (Python 3.9+)."""

import csv
import json
import re
from pathlib import Path

HERE = Path(__file__).resolve().parent
RULES = HERE.parents[2] / "device-library" / "rules"


def rows(name):
    with (HERE / name).open(encoding="utf-8", newline="") as file:
        return list(csv.DictReader(file))


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def main():
    devices = rows("devices.csv")
    captures = rows("captures.csv")
    keys = [d["vid_pid"] for d in devices]
    require(keys == sorted(set(keys)) and len(keys) == 123, "device IDs")
    issues = set()
    models = {}
    catalog = (HERE / "README.md").read_text(encoding="utf-8")
    for row in devices:
        key = row["vid_pid"]
        require(re.fullmatch(r"[A-F0-9]{4}:[A-F0-9]{4}", key), key)
        filename = key.replace(":", "-") + ".json"
        rule = json.loads((RULES / filename).read_bytes())
        require((rule.get("product") or rule.get("id")) == key, filename)
        require(rule["name"] == row["profile"] and row["reference"], key)
        flows = rule["config"].get("flows")
        if flows:
            step = flows[0]["steps"][0]["op"]
        else:
            step = rule.get("adapter") or rule["driver"]["type"]
        require(step == row["first_step"], key)
        same_id = [int(i) for i in row["same_id_issues"].split()]
        require(same_id == sorted(set(same_id)) and issues.isdisjoint(same_id), key)
        issues.update(same_id)
        if row["model_issue"]:
            n = int(row["model_issue"])
            require(n in same_id and n not in models, key)
            require(f"/issues/{n}" in catalog and f"/rules/{filename}" in catalog, key)
            models[n] = key
    require(len(models) == 10 and len(set(models.values())) == 10, "model rows")
    require(sum(bool(d["same_id_issues"]) for d in devices) == 99, "same-ID rows")
    require(len(issues) == 235, "issue count")
    archives = set()
    for capture in captures:
        number = int(capture["issue"])
        require(models[number] == capture["vid_pid"], number)
        require(re.fullmatch("[0-9a-f]{64}", capture["archive_sha256"]), number)
        require(int(capture["requests"]) > 0 and int(capture["replies"]) > 0, number)
        levels = [int(v) for v in capture["levels_percent"].split()]
        require(levels and all(0 <= v <= 100 for v in levels), number)
        archives.add(number)
    require(len(archives) == len(captures) == 7, "capture count")
    require(sum(int(c["requests"]) for c in captures) == 196, "requests")
    require(sum(int(c["replies"]) for c in captures) == 200, "replies")
    for suffix in ("", "-gaia", "-bhp", "-miy", "-verio"):
        path = RULES / f"beyerdynamic{suffix}.json"
        system = json.loads(path.read_bytes())["config"]["flows"][0]["system"]
        require(system["transport"] == "rfcomm", path.name)
    print(f"{len(models)} model rows, {len(issues)} related issues, "
          f"{len(keys)} hardware IDs, 5 Bluetooth profiles, {len(captures)} capture summaries")


if __name__ == "__main__":
    main()
