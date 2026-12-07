# T01 · Work Items walkthrough

This is a disposable GUI prototype for [Client #92](https://github.com/intgral-ai/intcad-client/issues/92), not the product UI. The file works offline and does not connect to Git, the desktop host, or a CAD engine.

**Open it:** download `t01.html` (on GitHub, use **Download raw file**), then double-click it. Start with **Work Items**, then use the comparison and delivery tabs. Press **Reset demo** to start over.

The layout follows the existing IntCAD Tickets panel: right-hand rail, 400 px default width and 280 px minimum alongside the viewport, neutral dark surfaces, compact rows, breadcrumb and activity composer. The bracket is a drawn representation, not a model loaded into IntCAD.

| View | Browser-rendered preview |
| --- | --- |
| Find T01 in the right dock | [01-work-items.png](01-work-items.png) |
| Open T01 alongside the model | [01b-ticket-details.png](01b-ticket-details.png) |
| Refresh after a local update, with the comment draft retained | [01c-refresh-work-item.png](01c-refresh-work-item.png) |
| Enlarged file comparison | [02-compare.png](02-compare.png) |
| Delivery after the target moves | [03-delivery.png](03-delivery.png) |

The refresh step reads local state only. It does not fetch remote branches or submit the draft automatically. The browser prototype does not replace Linux or Windows desktop acceptance.
