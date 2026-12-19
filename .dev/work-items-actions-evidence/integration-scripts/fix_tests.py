#!/usr/bin/env python3
"""Align new_project_tests.rs literals with the integrated strings (run from a checkout root)."""
import pathlib

p = pathlib.Path("desktop/apps/solidcraft/src/assistant_web/new_project_tests.rs")
s = p.read_text()
pairs = [
    ("请查看当前预览，然后选择“创建仓库和基线”。", "请查看当前预览，然后选择“开始版本历史”。"),
    ("Review the preview, then choose “Create repository and baseline”.", "Review the preview, then choose “Start version history”."),
    ("{install}重新打开此项目：如果工作项提示完成版本历史设置，请完成设置；如果记录更改时提示输入姓名和邮箱，请填写；如果无需提示即可查看版本历史或记录更改，对应的步骤就已完成。",
     "{install}重新打开此项目。如果工作项提供版本历史设置，请完成设置；如果记录更改时要求输入姓名和邮箱，请填写；如果两者都未要求，说明都已完成。"),
    ("{install} Open this project again: finish version history setup if Work Items asks, or enter your name and email if it asks when you record a change; if history is available or the change is recorded without asking, that part is already complete.",
     "{install} Open this project again. If Work Items offers version history setup, finish it. If recording a change asks for your name and email, enter them. If you are not asked for either, both are already complete."),
]
for old, new in pairs:
    assert s.count(old) == 1, (s.count(old), old[:40])
    s = s.replace(old, new)
p.write_text(s)
print("fixed", len(pairs))
