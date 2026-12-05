"""Select the routine diagnostic backend after confirming its dispatch budget."""

import datetime as dt
import os
import re

RUN_NUMBER = r"[1-9][0-9]{0,9}"


def select_backend(policy: str, run_number: str, today: dt.date) -> str:
    window = re.fullmatch(rf"([0-9]{{4}}-[0-9]{{2}}):({RUN_NUMBER}):({RUN_NUMBER})", policy)
    if window is None or not re.fullmatch(RUN_NUMBER, run_number):
        return "github"
    month, first, last = window.groups()
    lower, upper = int(first), int(last)
    if month == today.isoformat()[:7] and 1 <= upper - lower + 1 <= 8 and lower <= int(run_number) <= upper:
        return "blacksmith"
    return "github"


if __name__ == "__main__":
    # GitHub assigns each workflow run a monotonic number that retries reuse.
    # Deleting old run records therefore cannot recover already-used slots.
    print(select_backend(
        os.getenv("ROUTINE_WINDOW", ""),
        os.getenv("GITHUB_RUN_NUMBER", ""),
        dt.datetime.now(dt.timezone.utc).date(),
    ))
