"""Counts, straight from data/raw/, the days and activities that hold each kind of data, and
compares them with what `kosu pack` reports it packed. Run: python3 scripts/coverage.py"""

import json
import re
import subprocess
import sys
from collections.abc import Callable, Iterable
from pathlib import Path

RAW = Path(__file__).parent.parent / "data" / "raw"


def load(path: Path) -> object:
    return json.loads(path.read_text()) if path.exists() else None


def dig(d: object, *keys: str) -> object:
    for k in keys:
        d = d.get(k) if isinstance(d, dict) else None
    return d


def rows_of(d: object) -> list[list[float | None]]:
    """A Garmin array of readings, `[time, value, ...]` each; empty when missing."""
    return [r for r in d if isinstance(r, list)] if isinstance(d, list) else []


def first_device(d: object) -> object:
    return next(iter(d.values()), None) if isinstance(d, dict) else None


DAYS = {
    "sleep": ("sleep", lambda s: dig(s, "dailySleepDTO", "sleepStartTimestampLocal")),
    "sleep stages": ("sleep", lambda s: dig(s, "sleepLevels")),
    "sleep SpO2": ("sleep", lambda s: dig(s, "wellnessEpochSPO2DataDTOList")),
    "sleep movement": ("sleep", lambda s: dig(s, "sleepMovement")),
    "HRV": ("hrv", lambda h: dig(h, "hrvSummary", "lastNightAvg")),
    "resting HR": ("summary", lambda s: dig(s, "restingHeartRate")),
    "steps": ("summary", lambda s: dig(s, "totalSteps") is not None),
    "stress minutes": ("summary", lambda s: dig(s, "restStressDuration") is not None),
    "training status": ("training", lambda t: dig(first_device(dig(t, "mostRecentTrainingStatus", "latestTrainingStatusData")), "trainingStatusFeedbackPhrase")),
    "VO2 max": ("training", lambda t: dig(t, "mostRecentVO2Max", "generic", "vo2MaxPreciseValue")),
    "load focus": ("training", lambda t: first_device(dig(t, "mostRecentTrainingLoadBalance", "metricsTrainingLoadBalanceDTOMap"))),
    "heart rate": ("hr", lambda h: any(r[1] is not None for r in rows_of(dig(h, "heartRateValues")))),
    "stress": ("stress", lambda s: any(r[1] is not None and r[1] >= 0 for r in rows_of(dig(s, "stressValuesArray")))),
    "Body Battery": ("stress", lambda s: any(r[2] is not None and r[2] >= 0 for r in rows_of(dig(s, "bodyBatteryValuesArray")))),
    "breathing": ("respiration", lambda r: any(x[1] is not None and x[1] >= 0 for x in rows_of(dig(r, "respirationValuesArray")))),
    "step rate": ("steps", lambda s: bool(s)),
}
ACTIVITIES = {
    "track": ("details", lambda d: dig(d, "activityDetailMetrics")),
    "zones": ("zones", lambda z: z),
    "laps": ("laps", lambda laps: dig(laps, "lapDTOs")),
    "training effect": ("activities", lambda a: dig(a, "aerobicTrainingEffect") is not None),
}


def count(kind: str, has: Callable[[object], object], names: Iterable[str]) -> int:
    return sum(1 for n in names if (v := load(RAW / kind / n)) and has(v))


def main() -> int:
    packed = subprocess.run(["cargo", "run", "-q", "--release", "--", "pack"], capture_output=True, text=True, check=True).stdout
    got = {m[1].strip(): int(m[2]) for m in re.finditer(r"^  (.+?)\s+(\d+)$", packed, re.M)}
    activities = sorted(p.name for p in (RAW / "activities").glob("*.json"))
    rows = [(name, count(kind, has, sorted(p.name for p in (RAW / kind).glob("*.json")))) for name, (kind, has) in DAYS.items()]
    rows += [(name, count(kind, has, activities)) for name, (kind, has) in ACTIVITIES.items()]
    lost = 0
    for name, raw in rows:
        mark = "" if got.get(name) == raw else "  <- lost" if got.get(name, 0) < raw else "  <- more than raw"
        lost += bool(mark)
        print(f"{name:<16} raw {raw:>4}  packed {got.get(name, 0):>4}{mark}")
    print(f"{lost} kinds differ")
    return 1 if lost else 0


if __name__ == "__main__":
    sys.exit(main())
