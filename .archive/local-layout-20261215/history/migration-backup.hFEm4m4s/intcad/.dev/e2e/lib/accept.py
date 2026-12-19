#!/usr/bin/env python3
"""Unified acceptance for the local IntCAD Linux/Windows desktop E2E.

The platform shell entry points build/deploy/start the app; this driver runs the
same eight required checks on both platforms, writes a machine-readable
report.json and a short REPORT.md, and exits 0 only when every required step
passed.
"""
import argparse
import base64
import datetime as dt
import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

E2E = str(Path(__file__).resolve().parents[1] / "bin" / "intcad-e2e")
STATE = Path(os.environ.get("INTCAD_E2E_STATE", Path.home() / ".local/state/intcad-e2e"))
STATUSES = {"PASS", "FAIL", "BLOCKED", "NOT_RUN"}


def now():
    return dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


class CliError(RuntimeError):
    pass


class Driver:
    def __init__(self, platform, source, task):
        self.platform = platform
        self.source = str(Path(source).resolve())
        self.task = task
        self.env = dict(os.environ)
        self.env.update({
            "INTCAD_E2E_SHELL": "1",
            "INTCAD_E2E_SOURCE": self.source,
            "INTCAD_E2E_TASK": task,
        })
        self.steps = []
        self.meta = {}
        self.run_dir = None
        self.window = None
        self.web = None
        self.screen = (0, 0)
        self.report_path = None
        self.status_path = None

    # -- CLI plumbing -----------------------------------------------------
    def cli(self, args, timeout=1200, check=False):
        cmd = [E2E, "--platform", self.platform] + [str(a) for a in args]
        p = subprocess.run(cmd, cwd=self.source, env=self.env, text=True,
                           encoding="utf-8", errors="replace",
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                           timeout=timeout)
        if check and p.returncode != 0:
            raise CliError(f"{' '.join(cmd)} exited {p.returncode}: {p.stderr[-2000:]}")
        return p

    def ctl(self, method, params=None, timeout=90):
        p = self.cli(["control", method, json.dumps(params or {})], timeout=timeout)
        if p.returncode != 0:
            raise CliError(f"control {method} failed ({p.returncode}): {p.stderr.strip()[-800:]}")
        line = next((l for l in p.stdout.splitlines() if l.startswith("{")), None)
        if not line:
            raise CliError(f"control {method} returned no JSON: {p.stdout[-800:]}")
        obj = json.loads(line)
        if not obj.get("ok", False):
            raise CliError(f"control {method} refused: {obj.get('error')}")
        return obj.get("result")

    def ssh(self, command, timeout=90):
        p = self.cli(["ssh", command], timeout=timeout)
        if p.returncode != 0:
            raise CliError(f"ssh failed: {p.stderr.strip()[-800:]}")
        return p.stdout.strip()

    def shot(self, name):
        path = self.run_dir / "screenshots" / f"{name}.png"
        p = self.cli(["shot", name], timeout=90)
        if p.returncode != 0 or not path.is_file() or path.stat().st_size == 0:
            raise CliError(f"screenshot {name} missing: {p.stderr.strip()[-500:]}")
        return path

    def status_info(self):
        p = self.cli(["status"], timeout=60)
        out = p.stdout
        info = {"raw": out}
        for key, pattern in {
            "source": r"^source:\s+(.+)$",
            "commit": r"^commit:\s+([0-9a-f]+).*dirty files:\s+(\d+)",
            "vm": r"^vm:\s+(.+)$",
            "artifact": r"^artifact:\s+(.+)$",
            "app_sha": r"^app sha:\s+([0-9a-f]+)",
            "state": r"^state:\s+(.+)$",
            "ssh": r"^ssh:\s+(.+)$",
        }.items():
            m = re.search(pattern, out, re.M)
            if m:
                info[key] = m.group(1) if key != "commit" else m.group(1)
                if key == "commit":
                    info["dirty_files"] = int(m.group(2))
        return info

    # -- report -----------------------------------------------------------
    def header(self):
        s = self.meta
        app = s.get("artifact", "")
        art = Path(app) / "artifact.json" if app and app != "not built" else None
        artj = {}
        if art and art.is_file():
            artj = json.loads(art.read_text())
        self.artifact_json = artj
        apt = artj.get("solidcraft_sha256") or s.get("app_sha", "")
        if self.platform == "linux":
            package = "direct Linux binary (debug sections stripped)"
            app_path = "/home/intcad/intcad-e2e/run/solidcraft"
        else:
            package = "GUI-only MSI (CLI components excluded)"
            app_path = r"C:\Program Files\SolidCraft\solidcraft.exe"
        return [
            f"# IntCAD E2E acceptance — {self.platform}",
            "",
            f"- Run: `{self.run_dir}`",
            f"- Source root: `{self.source}`",
            f"- Commit: `{s.get('commit', '?')}`; dirty files: {s.get('dirty_files', '?')}",
            f"- Platform: {self.platform}; task: `{self.task}`; VM: `{s.get('vm', '?')}`",
            f"- Package: {package}",
            f"- Artifact: `{app}`",
            f"- Artifact SHA-256: `{apt}`",
            f"- Guest executable: `{app_path}`",
            f"- Started: {now()}",
            "",
            "## Steps",
            "",
        ]

    def write_report(self, overall=None):
        head = self.header()
        lines = list(head)
        for st in self.steps:
            lines.append(f"- **{st['id']}. {st['name']} — {st['status']}**")
            if st.get("reason"):
                lines.append(f"  - {st['reason']}")
            for ev in st.get("evidence", []):
                lines.append(f"  - evidence: `{ev}`")
        if overall:
            lines += ["", f"## Overall: **{overall}**", ""]
            lines.append("PASS only when all required steps are PASS.")
        self.status_path.write_text("\n".join(lines) + "\n")
        report = {
            "run": str(self.run_dir),
            "platform": self.platform,
            "task": self.task,
            "source_root": self.source,
            "commit": self.meta.get("commit"),
            "dirty_files": self.meta.get("dirty_files"),
            "vm": self.meta.get("vm"),
            "package": "linux-direct" if self.platform == "linux" else "windows-gui-only-msi",
            "artifact": self.meta.get("artifact"),
            "artifact_sha256": self.artifact_json.get("solidcraft_sha256") if getattr(self, "artifact_json", None) else None,
            "guest_executable": "/home/intcad/intcad-e2e/run/solidcraft" if self.platform == "linux" else r"C:\Program Files\SolidCraft\solidcraft.exe",
            "started": self.started,
            "updated": now(),
            "overall": overall,
            "steps": self.steps,
        }
        (self.run_dir / "report.json").write_text(json.dumps(report, indent=2) + "\n")
        (self.run_dir / "REPORT.md").write_text("\n".join(lines) + "\n")

    def step(self, num, name, status, reason="", evidence=None):
        assert status in STATUSES
        st = {"id": num, "name": name, "status": status, "reason": reason,
              "evidence": [str(e) for e in (evidence or [])]}
        self.steps.append(st)
        self.write_report()
        print(f"STEP {num} {status}: {name}" + (f" — {reason}" if reason else ""))
        return st

    # -- platform geometry ------------------------------------------------
    def geometry(self):
        if self.platform == "linux":
            script = r'''export DISPLAY=:0 XAUTHORITY=/home/intcad/.Xauthority
best=""; bw=0; bestid=""
for w in $(xdotool search --name "Intcad|SolidCraft" 2>/dev/null); do
  g=$(xdotool getwindowgeometry --shell "$w" 2>/dev/null) || continue
  cw=$(sed -n 's/WIDTH=\([0-9]*\)/\1/p' <<<"$g")
  [ -n "$cw" ] || continue
  case "$cw" in
    ''|*[!0-9]*) continue;;
  esac
  if [ "$cw" -ge 500 ] && [ "$cw" -gt "$bw" ]; then bw=$cw; best=$g; bestid=$w; fi
done
mx=$(sed -n 's/.*X=\([0-9-]*\).*/\1/p' <<<"$best")
my=$(sed -n 's/.*Y=\([0-9-]*\).*/\1/p' <<<"$best")
mw=$(sed -n 's/.*WIDTH=\([0-9]*\).*/\1/p' <<<"$best")
mh=$(sed -n 's/.*HEIGHT=\([0-9]*\).*/\1/p' <<<"$best")
echo "MAIN $mx $my $mw $mh"
# The Assistant's page is a web view child of the app window; title it keeps
# varies with the page, so take the first child 150..500 px wide and add the
# app window's origin to its window-relative place.
if [ -n "$bestid" ]; then
  line=$(xwininfo -id "$bestid" -tree 2>/dev/null | grep -E '^ +0x[0-9a-f]+ ' | grep -E '[0-9]+x[0-9]+\+' | head -1)
  geo=$(grep -oE '[0-9]+x[0-9]+\+[-0-9]+\+[-0-9]+' <<<"$line" | head -1)
  if [ -n "$geo" ]; then
    ww=$(sed -E 's/x.*//' <<<"$geo")
    wh=$(sed -E 's/^[0-9]+x([0-9]+).*/\1/' <<<"$geo")
    wx=$(sed -E 's/.*\+([-0-9]+)\+[-0-9]+$/\1/' <<<"$geo")
    wy=$(sed -E 's/.*\+[-0-9]+\+([-0-9]+)$/\1/' <<<"$geo")
    echo "WEB $((mx+wx)) $((my+wy)) $ww $wh"
  fi
fi'''
            out = self.ssh(script)
            main = web = None
            for line in out.splitlines():
                vals = line.split()
                if vals and vals[0] in ("MAIN", "WEB") and len(vals) == 5:
                    try:
                        r = [int(v) for v in vals[1:]]
                    except ValueError:
                        continue
                    if vals[0] == "MAIN":
                        main = r
                    else:
                        web = r
            return main, web
        # Windows: Cua Driver in the interactive session has the window bounds.
        return self.app_window(), None

    def cua(self, tool, params, timeout=90):
        """Run one Cua Driver tool in the guest and return its structured JSON result."""
        raw = json.dumps(params, separators=(",", ":"))
        b64 = base64.b64encode(raw.encode("utf-8")).decode("ascii")
        ps = (r"$c='C:\Users\intcad\AppData\Local\Programs\Cua\cua-driver\bin\cua-driver.exe'; "
              f"[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{b64}')) | & $c call {tool}")
        out = self.ssh(ps, timeout=timeout)
        start = out.find("{")
        if start < 0:
            raise CliError(f"cua {tool} returned no JSON: {out[-500:]}")
        return json.loads(out[start:])

    def app_window(self):
        """The app's top-level window, and the pid/window id UIA needs for it."""
        out = self.ssh(r"$c='C:\Users\intcad\AppData\Local\Programs\Cua\cua-driver\bin\cua-driver.exe'; "
                       r"'{}' | & $c call list_windows")
        start = out.find("{")
        data = json.loads(out[start:]) if start >= 0 else {}
        wins = data.get("windows") or data.get("_legacy_windows") or []
        for w in wins:
            title = w.get("title") or ""
            if "SolidCraft" in title or "Intcad" in title:
                b = w.get("bounds") or {}
                self.win_pid = int(w.get("pid") or 0)
                self.win_id = int(w.get("window_id") or 0)
                return [int(b.get("x", 0)), int(b.get("y", 0)),
                        int(b.get("width", 0)), int(b.get("height", 0))]
        return None

    def uia_helper(self):
        """The tracked UIA parsing helpers in the source under test, when it has them."""
        if getattr(self, "_uia_helper_loaded", False):
            return getattr(self, "_uia_helper_module", None)
        self._uia_helper_loaded = True
        self._uia_helper_module = None
        path = Path(self.source) / "scripts" / "e2e" / "windows_assistant_uia.py"
        if not path.is_file():
            return None
        spec = importlib.util.spec_from_file_location("windows_assistant_uia", path)
        if spec is None or spec.loader is None:
            return None
        module = importlib.util.module_from_spec(spec)
        try:
            spec.loader.exec_module(module)
        except Exception:
            return None
        self._uia_helper_module = module
        return module

    def assistant_ui(self, retries=12, delay=0.5):
        """The Assistant page as WebView2 exposes it to UIA.

        On Windows the page is a child of the app window, so neither a top-level window
        list nor `width - chat.width` gives its place: the page stands beside the right
        rail. WebView2 publishes the page's Document/Window and its buttons through UIA
        (Cua Driver reads the same tree), which is the page's own report of where it is
        and which control is where. The first read can arrive before Chromium has built
        its accessibility tree, so keep asking for a short while.
        """
        if self.platform != "windows":
            return None
        for attempt in range(max(1, retries)):
            try:
                if not getattr(self, "win_pid", 0) or not getattr(self, "win_id", 0):
                    if not self.app_window():
                        time.sleep(delay)
                        continue
                state = self.cua("get_window_state", {
                    "pid": self.win_pid, "window_id": self.win_id,
                    "tree_format": "elements", "max_elements": 400,
                    "include_screenshot": False,
                })
            except Exception:
                time.sleep(delay)
                continue
            elements = state.get("elements") or []
            helper = self.uia_helper()
            if helper is not None:
                found = helper.assistant_page(elements)
                if found:
                    found["elements"] = len(elements)
                    return found
                time.sleep(delay)
                continue
            doc = next((e for e in elements
                        if e.get("role") == "Document" and e.get("label") == "Assistant"), None)
            win = next((e for e in elements
                        if e.get("role") == "Window" and e.get("label") == "Assistant"), None)
            close = next((e for e in elements
                          if e.get("role") == "Button" and e.get("label") == "Close"), None)
            if (doc or win) and close:
                frame = (win or doc)["frame"]
                return {
                    "page": [int(frame["x"]), int(frame["y"]), int(frame["w"]), int(frame["h"])],
                    "document": ([int(doc["frame"][k]) for k in ("x", "y", "w", "h")] if doc else None),
                    "close": [int(close["frame"][k]) for k in ("x", "y", "w", "h")],
                    "close_token": close.get("element_token"),
                    "elements": len(elements),
                }
            time.sleep(delay)
        return None

    @staticmethod
    def rect_inside(outer, inner, tolerance=2):
        if not (outer and inner):
            return False
        return (inner[0] >= outer[0] - tolerance and inner[1] >= outer[1] - tolerance
                and inner[0] + inner[2] <= outer[0] + outer[2] + tolerance
                and inner[1] + inner[3] <= outer[1] + outer[3] + tolerance)

    def wait_chat(self, open_, want_page=True, timeout=10):
        deadline = time.time() + timeout
        chat = {}
        while time.time() < deadline:
            try:
                chat = self.ctl("ui.agent_chat")
            except Exception:
                chat = {}
            if bool(chat.get("open")) == open_ and (not want_page or chat.get("webView", {}).get("page")):
                return chat
            time.sleep(0.25)
        return chat

    def click_assistant_close(self, report_name, after_name):
        """Click the page's own Close button and require the app state to change.

        The control is identified by UIA (`Button 'Close'`), and success is the app's
        explicit `ui.agent_chat.open == false`, not a pixel count. The pointer click is
        still a real click on the page's reported screen rectangle.
        """
        ui = self.assistant_ui()
        if not ui:
            return None, "Assistant page not found in the Windows UI tree (UIA)", None, {}
        chat = self.ctl("ui.agent_chat")
        page = ui["page"]
        close = ui["close"]
        helper = self.uia_helper()
        cx, cy = helper.center(close) if helper is not None else (close[0] + close[2] // 2, close[1] + close[3] // 2)
        inside_page = (page[0] <= cx < page[0] + page[2]
                       and page[1] <= cy < page[1] + page[3])
        info = {
            "kind": "uia", "page": page, "window": self.window,
            "document": ui["document"], "control": "Close",
            "control_frame": close, "control_token": ui["close_token"],
            "click": [cx, cy], "inside_page": inside_page,
            "open_before": bool(chat.get("open")),
            "ui_elements": ui["elements"],
        }
        if not inside_page:
            (self.run_dir / "logs" / f"{report_name}-regions.json").write_text(
                json.dumps(info, indent=2) + "\n")
            return None, f"Close at ({cx},{cy}) is outside the page {page}", page, info
        if not info["open_before"]:
            return None, "Assistant was not open before the control click", page, info
        before = self.shot(report_name)
        p = self.cli(["click", str(cx), str(cy)])
        if p.returncode != 0:
            return None, f"click failed: {p.stderr.strip()[-400:]}", page, info
        deadline = time.time() + 8
        after_chat = {}
        while time.time() < deadline:
            after_chat = self.ctl("ui.agent_chat")
            if not after_chat.get("open"):
                break
            time.sleep(0.25)
        info["open_after"] = bool(after_chat.get("open"))
        info["responded"] = not after_chat.get("open")
        after = self.shot(after_name)
        n = self.diff(before, after, page)
        info["changed_pixels"] = n
        (self.run_dir / "logs" / f"{report_name}-regions.json").write_text(
            json.dumps(info, indent=2) + "\n")
        marked = self.annotate_panel(after, page, None, cx, cy, report_name)
        if marked:
            info["annotated"] = str(marked)
        why = (f"clicked Close at ({cx},{cy}) from UIA; page={page}; "
               f"open {info['open_before']} -> {info['open_after']}; "
               f"responded={info['responded']}; changed pixels={n}")
        return n, why, page, info

    def image_size(self, path):
        p = subprocess.run(["magick", "identify", "-format", "%w %h", str(path)],
                           text=True, capture_output=True)
        w, h = p.stdout.split()
        return int(w), int(h)

    def diff(self, before, after, rect):
        x, y, w, h = rect
        x = max(0, x); y = max(0, y)
        if w <= 0 or h <= 0:
            return 10**9
        a = self.run_dir / "logs" / "crop-before.png"
        b = self.run_dir / "logs" / "crop-after.png"
        for src, dst in ((before, a), (after, b)):
            p = subprocess.run(["magick", str(src), "-crop", f"{w}x{h}+{x}+{y}",
                                "+repage", str(dst)], capture_output=True)
            if p.returncode != 0:
                return 10**9
        p = subprocess.run(["compare", "-metric", "AE", str(a), str(b), "null:"],
                           text=True, capture_output=True)
        m = re.search(r"(\d+)", p.stderr + p.stdout)
        return int(m.group(1)) if m else 10**9

    def reset_ui(self):
        """Close windows restored from the previous session before evidence."""
        try:
            self.ctl("ui.agent_chat", {"open": False})
        except Exception:
            pass
        for _ in range(3):
            try:
                self.ctl("ui.key", {"key": "Escape"})
            except Exception:
                break
            time.sleep(0.2)
        if self.platform == "linux":
            self.ssh('export DISPLAY=:0 XAUTHORITY=/home/intcad/.Xauthority; '
                     'for n in "About Intcad" "Mirror" "Preferences"; do '
                     'for w in $(xdotool search --name "$n" 2>/dev/null); do xdotool windowclose "$w"; done; done; exit 0')
            time.sleep(0.5)
        main, _ = self.geometry()
        if not main:
            return
        if self.platform == "linux":
            # These dialogs can be restored by the session; their Close controls
            # are stable relative to the app window at the acceptance size.
            try:
                insp = self.ctl("ui.inspect")
            except Exception:
                insp = {}
            if "about" in (insp.get("windows") or []):
                self.cli(["click", str(main[0] + 948), str(main[1] + 664)], timeout=30)
                time.sleep(0.5)
            if "mirror" in (insp.get("windows") or []):
                self.cli(["click", str(main[0] + 1410), str(main[1] + 299)], timeout=30)
                time.sleep(0.5)
        self.cli(["key", "esc"], timeout=30)
        time.sleep(0.4)

    def page_rect(self):
        main, web = self.geometry()
        if not main:
            return None, None, None
        self.window, self.web = main, web
        chat = self.ctl("ui.agent_chat")
        side = chat.get("side", "right")
        width = int(chat.get("width", 380))
        if self.platform == "linux" and web:
            return web, "webview", chat
        # Windows WebView2 is a child of the app window, not a top-level window.
        x = main[0] + (main[2] - width if side == "right" else 0)
        y = main[1] + 207
        return [x, y, width, max(1, main[3] - 207)], "embedded", chat

    def panel_expected(self, main, chat):
        """Where the Assistant page should be, from the live window and chat state.

        Linux: the page is a native child window, and its place is the app's own place for it
        (`ui.rects` → `agent_chat:web`), in window points and converted to window pixels. The
        Assistant stands beside the right rail and below the ribbon, so a plain
        `window.width - chat.width` is not its place.
        """
        if not main:
            return None
        if self.platform == "windows":
            width = int(chat.get("width", 380))
            side = chat.get("side", "right")
            x = main[0] + (main[2] - width if side == "right" else 0)
            return [x, main[1] + 207, width, max(1, main[3] - 207)]
        rects, scale = self.app_rects()
        page = rects.get("agent_chat:web") or rects.get("agent_chat:panel")
        if page:
            return [round(main[0] + page["x"] * scale), round(main[1] + page["y"] * scale),
                    max(1, round(page["width"] * scale)), max(1, round(page["height"] * scale))]
        # No view (or an older build that publishes no rect): where the panel meets the window.
        width = int(chat.get("width", 380))
        x = main[0] + (main[2] - width if chat.get("side", "right") == "right" else 0)
        return [x, main[1], width, max(1, main[3])]

    def app_rects(self, prefix="agent_chat:"):
        """The rects the app drew last frame (window points) and its points-to-pixels scale."""
        out = self.ctl("ui.rects", {"prefix": prefix}) or {}
        return {r["name"]: r for r in out.get("rects", [])}, float(out.get("pixelsPerPoint", 1.0))

    def page_attached(self, main, page, expected, tolerance=2):
        """The native page sits exactly where the app gave the view its room."""
        if not (main and page and expected):
            return False
        return (all(abs(page[i] - expected[i]) <= tolerance for i in range(4))
                and page[0] >= main[0] and page[2] > 0
                and page[0] + page[2] <= main[0] + main[2] + 2
                and page[1] >= main[1] and page[3] > 0
                and page[1] + page[3] <= main[1] + main[3] + 2)

    def control_rect(self, page):
        x, y, w, h = page
        return [x + 80, y + (16 if self.platform == "linux" else 29), min(260, w), 240]

    def annotate_panel(self, shot, page, expected, cx, cy, name):
        """Draw the observed page, the expected panel and the click on a copy."""
        out = self.run_dir / "logs" / f"{name}-regions.png"
        draw = ["-fill", "none"]
        if page:
            px, py, pw, ph = page
            draw += ["-stroke", "lime", "-strokewidth", "3",
                     "-draw", f"rectangle {px},{py} {px + pw},{py + ph}"]
        if expected:
            ex, ey, ew, eh = expected
            draw += ["-stroke", "red", "-strokewidth", "3",
                     "-draw", f"rectangle {ex},{ey} {ex + ew},{ey + eh}"]
        draw += ["-stroke", "yellow", "-strokewidth", "2",
                 "-draw", f"line {cx - 12},{cy} {cx + 12},{cy}",
                 "-draw", f"line {cx},{cy - 12} {cx},{cy + 12}"]
        p = subprocess.run(["magick", str(shot), *draw, str(out)],
                           capture_output=True)
        return out if p.returncode == 0 else None

    def click_page_control(self, report_name, after_name):
        page, kind, chat = self.page_rect()
        if not page:
            return None, "no app window", None, {}
        main = self.window
        expected = self.panel_expected(main, chat)
        sw, sh = self.screen
        if page[0] < 0 or page[1] < 0 or page[0] >= sw or page[1] >= sh:
            return None, f"page {kind} at {page[:2]} is outside screen {sw}x{sh}", page, {
                "page": page, "expected_panel": expected, "inside_page": False,
                "inside_expected_panel": False, "page_at_expected_panel": False}
        before = self.shot(report_name)
        cx, cy = self.control_rect(page)[:2]
        inside_page = page[0] <= cx < page[0] + page[2] and page[1] <= cy < page[1] + page[3]
        inside_panel = bool(expected and expected[0] <= cx < expected[0] + expected[2]
                            and expected[1] <= cy < expected[1] + expected[3])
        page_at_panel = self.page_attached(main, page, expected)
        info = {
            "kind": kind, "page": page, "expected_panel": expected,
            "window": main, "click": [cx, cy], "inside_page": inside_page,
            "inside_expected_panel": inside_panel,
            "page_at_expected_panel": page_at_panel,
        }
        if not inside_page:
            (self.run_dir / "logs" / f"{report_name}-regions.json").write_text(
                json.dumps(info, indent=2) + "\n")
            return None, (f"click point ({cx},{cy}) is outside page {page};"
                          f" expected panel={expected}"), page, info
        p = self.cli(["click", str(cx), str(cy)])
        if p.returncode != 0:
            return None, f"click failed: {p.stderr.strip()[-400:]}", page, info
        time.sleep(1.2)
        after = self.shot(after_name)
        n = self.diff(before, after, self.control_rect(page))
        info["changed_pixels"] = n
        (self.run_dir / "logs" / f"{report_name}-regions.json").write_text(
            json.dumps(info, indent=2) + "\n")
        marked = self.annotate_panel(after, page, expected, cx, cy, report_name)
        if marked:
            info["annotated"] = str(marked)
        why = (f"clicked ({cx},{cy}); inside page={inside_page}; "
               f"inside expected panel={inside_panel}; page at expected panel={page_at_panel}; "
               f"page={page}; expected panel={expected}; changed pixels={n}")
        return n, why, page, info


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--platform", choices=["linux", "windows"], required=True)
    ap.add_argument("--source", required=True)
    ap.add_argument("--task", default=os.environ.get("INTCAD_E2E_TASK", "accept"))
    args = ap.parse_args()
    d = Driver(args.platform, args.source, args.task)
    d.started = now()
    info = d.status_info()
    d.meta = info
    vm = info.get("vm", f"intcad-{args.task}")
    run_root = STATE / ("windows/runs" if args.platform == "windows" else "runs") / vm
    d.run_dir = run_root / f"{dt.datetime.now(dt.timezone.utc).strftime('%Y%m%dT%H%M%SZ')}-{os.getpid()}"
    (d.run_dir / "screenshots").mkdir(parents=True, exist_ok=True)
    (d.run_dir / "logs").mkdir(parents=True, exist_ok=True)
    run_root.parent.mkdir(parents=True, exist_ok=True)
    (run_root.parent / f"{vm}.latest").write_text(str(d.run_dir) + "\n")
    d.env["INTCAD_E2E_RUN"] = str(d.run_dir)
    d.status_path = d.run_dir / "STATUS.md"
    d.steps = []
    d.write_report()
    print(f"accept {args.platform}: source={d.source} commit={info.get('commit')} vm={vm}")
    print(f"evidence: {d.run_dir}")

    preflight = []
    if info.get("source") and Path(info["source"]).resolve() != Path(d.source):
        preflight.append(f"resolved source {info['source']} != requested {d.source}")
    try:
        free_gb = shutil.disk_usage(STATE if STATE.exists() else STATE.parent).free / 1e9
        if free_gb < 5:
            preflight.append(f"free space {free_gb:.1f} GB below 5 GB")
    except OSError as e:
        preflight.append(f"disk check failed: {e}")
    if preflight:
        d.step(1, "build the selected source", "BLOCKED", "; ".join(preflight),
               [d.run_dir / "logs/build.log"])
        for n, name in [(2, "deploy and start from the expected path"), (3, "open sample and see model"),
                        (4, "real drag rotates the model"), (5, "click a face selects it"),
                        (6, "open Assistant and a control responds"),
                        (7, "resize and Assistant stays in place"), (8, "panel control after resize")]:
            d.step(n, name, "BLOCKED", "preflight failed")
        d.write_report("BLOCKED")
        return 1

    # 1. build
    bp = d.cli(["build"], timeout=2400)
    (d.run_dir / "logs/build.log").write_text(bp.stdout + bp.stderr)
    if bp.returncode != 0:
        log = bp.stdout + bp.stderr
        compile_failure = bool(re.search(r"could not compile|error\[E\d+\]", log))
        st = d.step(1, "build the selected source", "FAIL" if compile_failure else "BLOCKED",
                    ("application compile failure: " if compile_failure else "build/control setup failure: ") +
                    f"exit {bp.returncode}; see logs/build.log", [d.run_dir / "logs/build.log"])
        for n, name in [(2, "deploy and start from the expected path"), (3, "open sample and see model"),
                        (4, "real drag rotates the model"), (5, "click a face selects it"),
                        (6, "open Assistant and a control responds"),
                        (7, "resize and Assistant stays in place"), (8, "panel control after resize")]:
            d.step(n, name, "BLOCKED", f"step 1 failed ({st['status']}); not executed")
        d.write_report("FAIL")
        print(f"RESULT FAIL: {d.run_dir / 'REPORT.md'}")
        return 1
    d.meta = d.status_info()
    d.artifact_json = {}
    art = d.meta.get("artifact")
    if art and Path(art).is_dir() and (Path(art) / "artifact.json").is_file():
        d.artifact_json = json.loads((Path(art) / "artifact.json").read_text())
    if not d.artifact_json.get("solidcraft_sha256"):
        d.step(1, "build the selected source", "BLOCKED", "build returned 0 but artifact.json has no hash")
        for n, name in [(2, "deploy and start from the expected path"), (3, "open sample and see model"),
                        (4, "real drag rotates the model"), (5, "click a face selects it"),
                        (6, "open Assistant and a control responds"),
                        (7, "resize and Assistant stays in place"), (8, "panel control after resize")]:
            d.step(n, name, "BLOCKED", "step 1 did not produce a usable artifact")
        d.write_report("FAIL")
        return 1
    d.step(1, "build the selected source", "PASS",
           f"artifact {d.artifact_json.get('solidcraft_sha256')}; {d.meta.get('commit')}",
           [Path(art) / "artifact.json", d.run_dir / "logs/build.log"])

    # 2. deploy/start
    rp = d.cli(["run"], timeout=1800)
    (d.run_dir / "logs/run.log").write_text(rp.stdout + rp.stderr)
    if rp.returncode != 0:
        d.step(2, "deploy and start from the expected path", "BLOCKED",
               f"run failed (VM/deploy/control): exit {rp.returncode}; see logs/run.log",
               [d.run_dir / "logs/run.log"])
        for n, name in [(3, "open sample and see model"), (4, "real drag rotates the model"),
                        (5, "click a face selects it"), (6, "open Assistant and a control responds"),
                        (7, "resize and Assistant stays in place"), (8, "panel control after resize")]:
            d.step(n, name, "BLOCKED", "deployment/control failed at step 2")
        d.write_report("BLOCKED")
        return 1
    try:
        d.ctl("ui.inspect")
        started_shot = d.shot("01-started")
    except CliError as e:
        d.step(2, "deploy and start from the expected path", "BLOCKED", str(e),
               [d.run_dir / "logs/run.log"])
        for n, name in [(3, "open sample and see model"), (4, "real drag rotates the model"),
                        (5, "click a face selects it"), (6, "open Assistant and a control responds"),
                        (7, "resize and Assistant stays in place"), (8, "panel control after resize")]:
            d.step(n, name, "BLOCKED", "control channel unavailable after run")
        d.write_report("BLOCKED")
        return 1
    expected = d.artifact_json.get("solidcraft_sha256", "")
    guest_path = "/home/intcad/intcad-e2e/run/solidcraft" if args.platform == "linux" else r"C:\Program Files\SolidCraft\solidcraft.exe"
    try:
        if args.platform == "linux":
            guest_sha = d.ssh("sha256sum $HOME/intcad-e2e/run/solidcraft").split()[0]
        else:
            guest_sha = d.ssh("(Get-FileHash 'C:\\Program Files\\SolidCraft\\solidcraft.exe' -Algorithm SHA256).Hash.ToLower()").split()[-1].lower()
    except Exception as e:
        guest_sha = ""
        d.step(2, "deploy and start from the expected path", "BLOCKED",
               f"started, but could not read installed executable hash: {e}")
    else:
        d.step(2, "deploy and start from the expected path", "PASS" if guest_sha == expected else "FAIL",
               f"guest {guest_path} sha256={guest_sha}; expected {expected}",
               [started_shot, d.run_dir / "logs/run.log", d.run_dir / "logs/app.log" if (d.run_dir / "logs/app.log").exists() else d.run_dir / "logs/app.err.log"])
    if guest_sha and guest_sha != expected:
        for n, name in [(3, "open sample and see model"), (4, "real drag rotates the model"),
                        (5, "click a face selects it"), (6, "open Assistant and a control responds"),
                        (7, "resize and Assistant stays in place"), (8, "panel control after resize")]:
            d.step(n, name, "BLOCKED", "guest executable does not match the artifact; UI results would be untrustworthy")
        d.write_report("FAIL")
        return 1

    # 3. sample + model
    try:
        d.reset_ui()
        docs = d.ctl("ui.documents")
        diag = json.dumps(docs)
        main, web = d.geometry()
        if not main:
            raise CliError("app window not found")
        d.window, d.web = main, web
        # ui.pick is not reliable after some resize/camera states; a real
        # click and the app's hover/selection report are the UI-level check.
        hover = {}
        cx = cy = 0
        grid = [(x, y) for y in (40, 45, 50, 55, 60, 65, 70) for x in (35, 38, 40, 42, 45, 48, 50, 52, 55, 58, 60)]
        for pct in grid:
            cx = main[0] + main[2] * pct[0] // 100
            cy = main[1] + main[3] * pct[1] // 100
            d.cli(["click", str(cx), str(cy)], timeout=60)
            time.sleep(0.35)
            sel = d.ctl("ui.selection")
            hover = sel.get("hover") or {}
            if hover.get("body") or sel.get("selection"):
                break
        shot = d.shot("10-model")
        d.screen = d.image_size(shot)
        ok = ("Sample Plate" in diag) and bool(hover.get("body") or sel.get("selection"))
        d.step(3, "open sample and see model", "PASS" if ok else "FAIL",
               f"sample={('Sample Plate' in diag)}; clicked ({cx},{cy}); hover={hover}",
               [shot, d.run_dir / "logs/documents.json"])
        (d.run_dir / "logs/selection-after-model.json").write_text(json.dumps(sel, indent=2))
        (d.run_dir / "logs/documents.json").write_text(json.dumps(docs, indent=2))
    except Exception as e:
        d.step(3, "open sample and see model", "BLOCKED", f"control/model check unavailable: {e}")
        for n, name in [(4, "real drag rotates the model"), (5, "click a face selects it"),
                        (6, "open Assistant and a control responds"),
                        (7, "resize and Assistant stays in place"), (8, "panel control after resize")]:
            d.step(n, name, "BLOCKED", "model/control check failed at step 3")
        d.write_report("BLOCKED")
        return 1
    if not ok:
        for n, name in [(4, "real drag rotates the model"), (5, "click a face selects it"),
                        (6, "open Assistant and a control responds"),
                        (7, "resize and Assistant stays in place"), (8, "panel control after resize")]:
            d.step(n, name, "BLOCKED", "model is not visible; later UI checks are not meaningful")
        d.write_report("FAIL")
        return 1

    # 4. orbit
    try:
        # The Assistant's webview owns the keyboard after it was opened by a
        # previous launch; close it and focus the 3D viewport with a real click
        # so the orbit chord reaches the model.
        try:
            d.ctl("ui.agent_chat", {"open": False})
        except Exception:
            pass
        try:
            d.ctl("ui.key", {"key": "Escape"})
        except Exception:
            d.cli(["key", "esc"], timeout=30)
        time.sleep(0.4)
        cx = d.window[0] + d.window[2] * 55 // 100
        cy = d.window[1] + d.window[3] * 52 // 100
        d.cli(["click", str(cx), str(cy)], timeout=60)
        time.sleep(0.5)
        cam0 = d.ctl("ui.camera")
        p = d.cli(["orbit", str(cx), str(cy), str(cx - 160), str(cy - 40)])
        if p.returncode != 0:
            raise CliError(p.stderr[-500:])
        time.sleep(0.8)
        cam1 = d.ctl("ui.camera")
        shot = d.shot("11-rotated")
        changed = cam0 != cam1
        d.step(4, "real drag rotates the model", "PASS" if changed else "FAIL",
               f"camera before={json.dumps(cam0)[:160]} after={json.dumps(cam1)[:160]}",
               [shot])
    except Exception as e:
        d.step(4, "real drag rotates the model", "BLOCKED", f"orbit input/control failed: {e}")

    # 5. face click
    try:
        sel = None
        hx = hy = 0
        grid = [(x, y) for y in (40, 45, 50, 55, 60, 65, 70) for x in (35, 38, 40, 42, 45, 48, 50, 52, 55, 58, 60)]
        for pct in grid:
            hx = d.window[2] * pct[0] // 100
            hy = d.window[3] * pct[1] // 100
            p = d.cli(["click", str(d.window[0] + hx), str(d.window[1] + hy)])
            if p.returncode != 0:
                raise CliError(p.stderr[-400:])
            time.sleep(0.7)
            sel = d.ctl("ui.selection")
            if any(x.get("type") == "face" for x in sel.get("selection", [])):
                break
        shot = d.shot("12-face-selected")
        ok = bool(sel and any(x.get("type") == "face" for x in sel.get("selection", [])))
        d.step(5, "click a face selects it", "PASS" if ok else "FAIL",
               f"clicked at ({hx},{hy}); selection={json.dumps((sel or {}).get('selection'))[:300]}",
               [shot, d.run_dir / "logs/selection.json"])
        (d.run_dir / "logs/selection.json").write_text(json.dumps(sel, indent=2))
    except Exception as e:
        d.step(5, "click a face selects it", "BLOCKED", f"face input/control failed: {e}")

    # 6. Assistant + control before resize
    try:
        chat = d.ctl("ui.agent_chat")
        if chat.get("open"):
            d.ctl("ui.agent_chat", {"open": False})
            time.sleep(1)
        main, web = d.geometry()
        d.window, d.web = main, web
        handles = d.ctl("ui.handles")
        # #221 moved the Assistant entry from the title bar to the right rail. Accept both so
        # the harness tracks either layout instead of failing on the older control name.
        asst = next((h for h in handles if h.get("name") in ("rail:assistant", "titlebar:assistant")), None)
        if not asst:
            raise CliError("rail:assistant (or titlebar:assistant) handle missing")
        p = d.cli(["click", str(d.window[0] + round(asst["x"])), str(d.window[1] + round(asst["y"]))])
        if p.returncode != 0:
            raise CliError(p.stderr[-400:])
        time.sleep(2)
        chat = d.ctl("ui.agent_chat")
        if not chat.get("open") or not chat.get("webView", {}).get("page"):
            raise CliError(f"Assistant not open/page: {json.dumps(chat)[:300]}")
        shot = d.shot("13-assistant")
        if args.platform == "windows":
            ui = d.assistant_ui()
            if not ui:
                raise CliError("Assistant is open but WebView2 shows no page/Close control to UIA")
            (d.run_dir / "logs/assistant-page-before.json").write_text(json.dumps(ui, indent=2) + "\n")
            n, why, page, info = d.click_assistant_close("14-control-before", "14-control-before-after")
            ok = bool(info.get("responded"))
            if ok:
                d.ctl("ui.agent_chat", {"open": True})
                reopened = d.wait_chat(True, timeout=10)
                if not reopened.get("open"):
                    raise CliError("Assistant did not reopen after its Close control responded")
                if not d.assistant_ui():
                    raise CliError("Assistant reopened but WebView2 shows no page to UIA")
            d.step(6, "open Assistant and a control responds", "PASS" if ok else "FAIL",
                   f"open=true page=true; {why}", [shot])
        else:
            n, why, page, info = d.click_page_control("14-control-before", "14-control-before-after")
            d.cli(["key", "esc"], timeout=30)
            ok = bool(n and n > 200 and info.get("inside_page"))
            d.step(6, "open Assistant and a control responds", "PASS" if ok else "FAIL",
                   f"open=true page=true; {why}", [shot])
    except Exception as e:
        d.step(6, "open Assistant and a control responds", "BLOCKED", f"Assistant input/control failed: {e}")
        d.step(7, "resize and Assistant stays in place", "BLOCKED", "step 6 failed; not executed")
        d.step(8, "panel control after resize responds", "BLOCKED", "step 6 failed; not executed")
        d.write_report("FAIL")
        return 1
    if not ok:
        # still try resize/control to give the drift a second observation
        pass

    # 7. resize and attachment
    try:
        d.ctl("ui.window", {"action": "restore"})
        base = (1440, 873) if args.platform == "linux" else (980, 700)
        target = (1100, 700) if args.platform == "linux" else (800, 600)
        if args.platform == "windows":
            # The page is a WebView2 child: its own UIA frame must follow the window, stay
            # inside it, and still offer its Close control after the resize.
            d.ctl("ui.resize", {"width": base[0], "height": base[1]})
            time.sleep(1.2)
            before = d.shot("15-before-resize")
            main, _ = d.geometry()
            d.window = main
            ui_before = d.assistant_ui()
            d.ctl("ui.resize", {"width": target[0], "height": target[1]})
            time.sleep(1.5)
            after = d.shot("16-after-resize")
            main2, _ = d.geometry()
            d.window = main2
            chat = d.ctl("ui.agent_chat")
            ui_after = d.assistant_ui()
            first_page = ui_before["page"] if ui_before else None
            second_page = ui_after["page"] if ui_after else None
            changed = bool(main and main2 and (main[2] != main2[2] or main[3] != main2[3]))
            followed = bool(first_page and second_page and first_page != second_page)
            inside = bool(second_page and d.rect_inside(main2, second_page)
                          and ui_after and d.rect_inside(main2, ui_after["close"]))
            attached = bool(chat.get("open") and ui_after and followed and inside)
            log = d.run_dir / "logs" / "18-resize-rounds.json"
            log.write_text(json.dumps({
                "base": {"window": main, "page": first_page, "ui": ui_before},
                "target": {"window": main2, "page": second_page, "ui": ui_after},
            }, indent=2) + "\n")
            detail = (f"page {first_page} -> {second_page}; window={main2}; "
                      f"followed={followed}; inside={inside}; page={second_page}")
            d.step(7, "resize and Assistant stays in place", "PASS" if (changed and attached) else "FAIL",
                   f"size {main[2:4] if main else '?'} -> {main2[2:4] if main2 else '?'}; "
                   f"changed={changed} attached={attached}; {detail}", [before, after, log])
        else:
            rounds = [(base, "15-before-resize"), (target, "16-after-resize")]
            # Smaller again, back to the first size, then the target: the page has to follow
            # every change, including a grow and a restored size, not only the first shrink.
            rounds += [((900, 620), "18-resize-smaller"), (base, "19-resize-restored"), (target, "20-resize-again")]
            shots = {}
            measured = []
            for size, name in rounds:
                d.ctl("ui.resize", {"width": size[0], "height": size[1]})
                time.sleep(1.5)
                shots[name] = d.shot(name)
                main_i, web_i = d.geometry()
                d.window, d.web = main_i, web_i
                chat = d.ctl("ui.agent_chat")
                expected_i = d.panel_expected(main_i, chat)
                measured.append({"size": list(size), "window": main_i, "webview": web_i,
                                 "expected_page": expected_i,
                                 "attached": d.page_attached(main_i, web_i, expected_i),
                                 "screenshot": str(shots[name])})
            rounds_log = d.run_dir / "logs" / "18-resize-rounds.json"
            rounds_log.write_text(json.dumps(measured, indent=2) + "\n")
            first, second = measured[0], measured[1]
            changed = bool(first["window"] and second["window"]
                           and (first["window"][2] != second["window"][2] or first["window"][3] != second["window"][3]))
            followed = bool(first["webview"] != second["webview"])
            attached = all(m["attached"] for m in measured)
            ok = changed and followed and attached
            detail = (f"webview={second['webview']}; expected page={second['expected_page']}; window={second['window']}; "
                      + "; ".join(f"{m['size'][0]}x{m['size'][1]}={'PASS' if m['attached'] else 'FAIL'} {m['webview']}" for m in measured))
            d.step(7, "resize and Assistant stays in place", "PASS" if ok else "FAIL",
                   f"size {first['size'][0]}x{first['size'][1]} -> {second['size'][0]}x{second['size'][1]}; "
                   f"changed={changed} followed={followed} attached={attached}; {detail}",
                   [shots[rounds[0][1]], shots[rounds[1][1]], rounds_log])
    except Exception as e:
        d.step(7, "resize and Assistant stays in place", "BLOCKED", f"resize/control failed: {e}")
        d.step(8, "panel control after resize responds", "BLOCKED", "step 7 failed; not executed")
        d.write_report("FAIL")
        return 1

    # 8. panel control after resize
    try:
        if args.platform == "windows":
            n, why, page, info = d.click_assistant_close("17-control-after-before", "17-control-after")
            ok = bool(info.get("responded"))
        else:
            n, why, page, info = d.click_page_control("17-control-after-before", "17-control-after")
            # A response from a displaced/stale page is not a panel response: the
            # click must be inside the observed page *and* that page must sit at the
            # panel position for the resized window.
            ok = bool(n and n > 200 and info.get("inside_page")
                      and info.get("inside_expected_panel")
                      and info.get("page_at_expected_panel"))
        ev = [d.run_dir / "screenshots/17-control-after.png"]
        for extra in ("logs/17-control-after-before-regions.json",
                      "logs/17-control-after-before-regions.png"):
            p = d.run_dir / extra
            if p.exists():
                ev.append(p)
        d.step(8, "panel control after resize responds", "PASS" if ok else "FAIL", why, ev)
    except Exception as e:
        d.step(8, "panel control after resize responds", "BLOCKED", f"panel control input failed: {e}")

    overall = "PASS" if all(s["status"] == "PASS" for s in d.steps) else "FAIL"
    d.write_report(overall)
    print(f"RESULT {overall}: {d.run_dir / 'REPORT.md'}")
    return 0 if overall == "PASS" else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except subprocess.TimeoutExpired as e:
        print(f"accept timeout: {e}", file=sys.stderr)
        sys.exit(1)
