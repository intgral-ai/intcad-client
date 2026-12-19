#!/usr/bin/env python3
"""Integration helpers, run from a checkout root.

  finish_integration.py reword   -> apply the reviewed shorter reopen sentence (R20 re-review P3)
  finish_integration.py rehash   -> recompute SOURCES.tsv working hashes from the files' bytes
"""
import hashlib
import json
import pathlib
import sys

desktop = pathlib.Path("desktop")


def reword():
    p = desktop / "assets/locales/pending/work-items-project.json"
    key = "ui.work_items_baseline_git_install_reopen_outcome"
    text = p.read_text()
    data = json.loads(text)
    new = {
        "en": "{install} Open this project again. If Work Items offers version history setup, finish it. "
              "If recording a change asks for your name and email, enter them. "
              "If you are not asked for either, both are already complete.",
        "zh": "{install}重新打开此项目。如果工作项提供版本历史设置，请完成设置；如果记录更改时要求输入姓名和邮箱，请填写；如果两者都未要求，说明都已完成。",
    }
    for lang, sentence in new.items():
        old = data[lang][key]
        old_line = json.dumps(old, ensure_ascii=False)
        assert text.count(old_line) == 1, (lang, text.count(old_line))
        text = text.replace(old_line, json.dumps(sentence, ensure_ascii=False))
    json.loads(text)
    p.write_text(text)
    print("reworded", key)


def rehash():
    p = desktop / "SOURCES.tsv"
    lines = p.read_text().split("\n")
    changed = []
    for i, line in enumerate(lines[1:], 1):
        c = line.split("\t")
        if len(c) != 5:
            continue
        f = desktop / c[0]
        if f.is_file():
            h = hashlib.sha256(f.read_bytes()).hexdigest()
            if h != c[2]:
                assert c[3] != "verbatim", c[0]
                changed.append(c[0])
                c[2] = h
                lines[i] = "\t".join(c)
    p.write_text("\n".join(lines))
    print("rehash", len(changed), changed)


{"reword": reword, "rehash": rehash}[sys.argv[1]]()
