# /// script
# requires-python = ">=3.12"
# dependencies = ["garminconnect>=0.3.21,<0.4", "curl_cffi"]
# ///
"""Fetch raw Garmin Connect responses into data/raw/. `kosu pack` turns them into data/kosu.bin."""

import argparse
import json
from functools import partial
from collections.abc import Callable
from datetime import date, datetime, timedelta
from getpass import getpass
from pathlib import Path
from typing import cast

from garminconnect import (
    Garmin,
    GarminConnectAuthenticationError,
    GarminConnectConnectionError,
    GarminConnectNotFoundError,
    GarminConnectTooManyRequestsError,
)

RAW = Path(__file__).parent / "data" / "raw"
FRESH = 3  # Garmin revises the most recent days, so these are fetched every run.
LATE = 30  # an empty answer this recent may only mean the watch had not uploaded yet


def login(tokens: str) -> Garmin:
    try:
        api = Garmin()
        api.login(tokens)
    except (GarminConnectAuthenticationError, GarminConnectConnectionError):
        api = Garmin(
            email=input("Garmin email: ").strip(),
            password=getpass("Password: "),
            prompt_mfa=lambda: input("MFA code: ").strip(),
        )
        api.login(tokens)
    return api


def save(path: Path, body: object) -> None:
    """Write the response unchanged; an empty answer becomes null so it is not asked again."""
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")  # so an interrupted run leaves no half file
    tmp.write_text(json.dumps(body or None, indent=2, ensure_ascii=False) + "\n")
    tmp.replace(path)


def missing(path: Path, day: date, today: date) -> bool:
    if not path.exists():
        return True
    return today - day < timedelta(days=LATE) and path.read_text().strip() == "null"


def fetch(path: Path, call: Callable[[], object]) -> None:
    """Save one answer. Garmin's 404 means it has none, which is saved like an empty answer; any
    other failure is printed and left for the next run."""
    try:
        save(path, call())
    except GarminConnectNotFoundError:
        save(path, None)
    except GarminConnectConnectionError as e:
        print(f"  {path.relative_to(RAW)}: {e}")


def sync(api: Garmin, days: int) -> None:
    today = datetime.now().astimezone().date()  # the watch keeps local days
    fresh = today - timedelta(days=FRESH - 1)
    kinds: dict[str, Callable[[str], object]] = {
        "summary": api.get_user_summary,
        "hr": api.get_heart_rates,
        "stress": api.get_stress_data,
        "sleep": api.get_sleep_data,
        "hrv": api.get_hrv_data,
        "training": api.get_training_status,
        "respiration": api.get_respiration_data,
        "steps": api.get_steps_data,
    }
    per_activity: dict[str, Callable[[str], object]] = {
        "details": lambda a: api.get_activity_details(a, maxchart=2000, maxpoly=0),
        "zones": api.get_activity_hr_in_timezones,
        "laps": api.get_activity_splits,
    }
    todo: dict[date, list[str]] = {}
    for d in (today - timedelta(days=i) for i in range(days)):
        stale = [
            k for k in kinds if d >= fresh or missing(RAW / k / f"{d}.json", d, today)
        ]
        if stale:
            todo[d] = stale
    if not todo:
        return
    start = str(min(todo))
    found: object = api.get_activities_by_date(start, str(today))
    activities = cast("list[dict[str, object]]", found)  # Garmin's JSON; pack checks it
    print(f"activities {start}..{today}: {len(activities)}")
    for item in activities:
        aid = str(item["activityId"])
        save(RAW / "activities" / f"{aid}.json", item)
        recent = str(item["startTimeLocal"])[:10] >= str(fresh)
        for k, call in per_activity.items():
            path = RAW / k / f"{aid}.json"
            if recent or not path.exists():
                fetch(path, partial(call, aid))
    for d, stale in sorted(
        todo.items(), reverse=True
    ):  # newest first: a stopped run keeps the recent days
        for k in stale:
            fetch(RAW / k / f"{d}.json", partial(kinds[k], str(d)))
        print(f"{d}: {' '.join(stale)}")


class Args(argparse.Namespace):
    days: int = 365
    tokens: Path = Path("~/.garminconnect")  # garminconnect's own default


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--days", type=int, default=365, help="days back (365)")
    parser.add_argument(
        "--tokens", type=Path, help="login token folder (~/.garminconnect)"
    )
    args = parser.parse_args(namespace=Args())
    try:
        sync(login(str(args.tokens.expanduser())), args.days)
    except GarminConnectTooManyRequestsError as e:
        raise SystemExit(
            f"Garmin is rate limiting this account ({e}). Wait, then run again: finished days are kept."
        ) from e


if __name__ == "__main__":
    main()
