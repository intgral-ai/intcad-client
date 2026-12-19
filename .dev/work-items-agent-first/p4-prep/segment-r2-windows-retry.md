# Plan 4 R2 — Windows, retry notes (read with `segment-r2-windows.md`)

The first R2 Windows run stopped at New goal (`evidence/p4/9d647860…/windows/r2-a01.md`): **Which design?** offers
only designs listed in the project's manifest (by design; filed as a P3 issue), so the `Block.sc` made with Save As
could not be chosen.

Changes to the brief:
- **Fixture:** use the project's **own** design. In `C:\Users\intcad\R2-Windows-Block`, open the project's original
  design (the one New goal offers, `R2-Windows-Block`), change its box to **40 × 40 × 40 mm**, and **Save** it (not
  Save As). Record the app's Inspect volume (64,000 mm³) and size, the file hash and the main ref. Leave `Block.sc`
  alone (it is not part of this test).
- Then continue exactly as the brief says: a **New chat** in the Assistant (empty) → Tickets › **New goal** with Which
  design = `R2-Windows-Block` and the two requirement lines → **Hand to the assistant**; act as the person in the app's
  cards; deliver only through the acceptance page; #145 case 10 at delivery (the unsaved edit goes into the
  `R2-Windows-Block` tab).
- Append to the same `r2-a01.md` a section "Retry (project design)".
