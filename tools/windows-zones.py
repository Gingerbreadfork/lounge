#!/usr/bin/env python3
"""
Writes the Calendar plugin's names of Windows time zones: on each line a name Windows and
Outlook give a time zone, then the name the time zone database gives it.

    python3 tools/windows-zones.py release-49-1

Writes plugins/calendar/src/windows_zones.txt from one release of the Unicode CLDR, which it
downloads: the rows for territory 001 of common/supplemental/windowsZones.xml. Run it again
for a newer release, and put that release's LICENSE in plugins/calendar/ZONES-LICENSE.
"""
import os
import re
import sys
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "plugins/calendar/src/windows_zones.txt")
ROW = re.compile(r'<mapZone other="([^"]+)" territory="001" type="([^"]+)"/>')
# What the TV answers for: letters, digits and _ - + in parts with / between, a letter first.
NAME = re.compile(r"[A-Za-z][A-Za-z0-9_+-]*(/[A-Za-z0-9_+-]+)*")


def main():
    if len(sys.argv) != 2 or not re.fullmatch(r"release-[0-9-]+", sys.argv[1]):
        sys.exit(__doc__)
    release = sys.argv[1]
    with urllib.request.urlopen(f"https://raw.githubusercontent.com/unicode-org/cldr/{release}/common/supplemental/windowsZones.xml") as answer:
        rows = ROW.findall(answer.read().decode("utf-8"))
    lines = {}
    for windows, zone in rows:
        if ";" in windows or windows != windows.strip() or not NAME.fullmatch(zone) or len(zone) > 64:
            sys.exit(f"{windows!r} or {zone!r} is not a name this file can hold")
        if lines.setdefault(windows.lower(), f"{windows};{zone}") != f"{windows};{zone}":
            sys.exit(f"{windows} is there twice")
    if len(lines) < 100:
        sys.exit(f"only {len(lines)} rows were found, which cannot be right")
    heading = f"# Written by tools/windows-zones.py from Unicode CLDR {release}: a Windows time zone's name, then the time zone database's"
    with open(OUT, "w", encoding="utf-8", newline="\n") as out:
        out.write("\n".join([heading, *sorted(lines.values()), ""]))
    print(f"{len(lines)} names written to {os.path.relpath(OUT, ROOT)}")


if __name__ == "__main__":
    main()
