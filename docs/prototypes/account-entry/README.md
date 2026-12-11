# Account entry · #138

Disposable GUI prototype for [Client #138](https://github.com/intgral-ai/intcad-client/issues/138), based on the [approved account-entry design](https://github.com/intgral-ai/intcad-doc/blob/0f043ed3a7883e114f2902c647d4d4192b8183b9/docs/future/account-entry.md). It works offline. The desktop chrome, browser page, account data, and notifications are simulations.

**Open it:** download the raw [`account-entry.html`](account-entry.html) and double-click it. The **Walkthrough controls** below the window set the scenario, width, built-in theme, language, Review rail, and annotations. Leave annotations off for the unaided walkthrough. For a direct view, append a hash such as `#state=waiting&theme=dark&lang=en&browser=1&annotations=1`. The hash also supports `width=520`, `feature=review` or `feature=chat`, `panel=0`, and `disclosure=1`.

## Views

| View | Light | Dark |
| --- | --- | --- |
| Narrow title bar | [Signed out](narrow-entry-light.png) · [Signed in](narrow-signed-in-light.png) | [Signed out](narrow-entry-dark.png) · [Signed in](narrow-signed-in-dark.png) |
| Signed out; starting | [Signed out](signed-out-light.png) · [Starting](starting-light.png) | [Signed out](signed-out-dark.png) · [Starting](starting-dark.png) |
| Waiting; manual options | [Compare](waiting-light.png) · [Disclosure](waiting-disclosure-light.png) · [Enter](manual-light.png) | [Compare](waiting-dark.png) · [Disclosure](waiting-disclosure-dark.png) · [Enter](manual-dark.png) |
| Sign-in interrupted | [Expired](expired-light.png) · [Failed](failed-light.png) | [Expired](expired-dark.png) · [Failed](failed-dark.png) |
| Signed in | [With credits](signed-in-light.png) · [Zero](zero-light.png) | [With credits](signed-in-dark.png) · [Zero](zero-dark.png) |
| Credit status | [Unknown](unknown-light.png) · [Refreshing](refreshing-light.png) · [Stale](stale-light.png) | [Unknown](unknown-dark.png) · [Refreshing](refreshing-dark.png) · [Stale](stale-dark.png) |
| Saved sign-in | [Restoring](restoring-light.png) · [Confirming](verifying-light.png) | [Restoring](restoring-dark.png) · [Confirming](verifying-dark.png) |
| Sign-out | [Pending](sign-out-pending-light.png) · [Recovery](sign-out-recovery-light.png) · [Failed](sign-out-failed-light.png) | [Pending](sign-out-pending-dark.png) · [Recovery](sign-out-recovery-dark.png) · [Failed](sign-out-failed-dark.png) |
| Upgrade; account support absent | [Upgrade](upgrade-light.png) · [Unsupported](unsupported-light.png) | [Upgrade](upgrade-dark.png) · [Unsupported](unsupported-dark.png) |
| Sign-in confirmation; account switch | [Done](just-signed-in-light.png) · [Switch waiting](switch-waiting-light.png) · [Same account](same-account-light.png) | [Done](just-signed-in-dark.png) · [Switch waiting](switch-waiting-dark.png) · [Same account](same-account-dark.png) |
| Feature prompts | [Review](review-prompt-light.png) · [Chat](chat-prompt-light.png) | [Review](review-prompt-dark.png) · [Chat](chat-prompt-dark.png) |

## Walkthrough questions

1. At 520 px, where do you find your account? Can you reach it with the keyboard and find your place again after closing it?
2. Are you signed in now? How can you tell? If so, which account is active?
3. When the browser opens, what do you check and where do you confirm? Can you proceed without typing or copying the code? What would you do if the page didn't open?
4. How many credits are available now? What does the other number mean? At zero, what still works?
5. Where would you sign out? What would you do if sign-out failed or switching returned you to the same account?
6. Starting in Chat or Review, where does the prompt take you, and where do you continue after sign-in?
7. In each state, what would you do next? Do the labels, icons, focus outline and type still convey the state if you ignore color? Is the text legible in both themes?

## Contrast

WCAG sRGB relative luminance, including the 30/255 title-bar hover overlay. Values below are ratios to 1. `dialog_body` is the menu surface. The outline uses `accent` on light and dark surfaces and `app_bar_text` on the title bar. Outlined controls use `text_dim`; the low-contrast frame and rail strokes are decorative. Chrome actions use the app bar's borderless treatment and visible symbols or text.

| Pair | Light | Dark |
| --- | ---: | ---: |
| `text` / `panel` · `dialog_body` · `nav_viewport` | 13.89 · 14.39 · 12.70 | 10.90 · 10.90 · 10.92 |
| `text_dim` / `panel` · `dialog_body` | 4.53 · 4.69 | 5.07 · 5.07 |
| `app_bar_text` / bar · bar with hover (text and focus) | 9.75 · 6.77 | 13.68 · 9.54 |
| `text` / `accent_soft` (initial, annotations, hover) | 11.34 | 7.34 |
| `form_error` / `dialog_body` (including the title-bar zero inset) | 6.90 | 4.52 |
| `form_success` / `dialog_body` | 6.51 | 8.62 |
| Primary ink / `form_primary_fill` | 5.38 | 5.94 |
| `form_primary_fill` / `dialog_body` (primary button edge) | 5.38 | 4.01 |
| `text_dim` / `dialog_body` · `accent_soft` (control borders) | 4.69 · 3.70 | 5.07 · 3.42 |
| `accent` / `panel` · `dialog_body` · `nav_viewport` (focus) | 4.24 · 4.39 · 3.88 | 4.01 · 4.01 · 4.01 |
| `app_bar_separator` / `app_bar` | 3.70 | 5.19 |

## Open questions for the walkthrough

- **Compact entry:** Does the original head-and-shoulders outline read as account without its label? The demo compacts at 800 px (also hiding the Report text), after keeping the right-hand cluster and window glyphs in place. Is the initial alone recognizable when signed in?
- **Zero on dark chrome in Light:** Is the small menu-surface inset behind the error-colored `0` quiet enough? It keeps the exact `form_error` token legible on the title bar without changing the healthy balance.
- **Panel and progress:** Is a right-aligned 320 px panel with a close glyph comfortable over Chat or Review? The demo uses a numbered row with checks for completed steps, a bold underline for the current step and a bold, tracked code at `font_heading`. Is the code prominent enough at the built-in 14 px heading size?
- **Credits and secondary actions:** Is the 22 px value with a smaller surrounding label easy to scan? Does putting snapshot age and **Refresh** below the balance, then **Switch account**, **Sign out**, and the deletion disclosure, make the actions easy to find?
- **Prompts and return:** The prototype gives the feature a 400 px right rail, a lock and an outlined action. It returns focus to the feature heading when the prompt disappears. Does that return point make it clear where to continue?
- **Recovery and confirmation:** The attention glyph is a text `!`; recovery uses outlined actions, and the closed-panel confirmation is a quiet lower-right notice. Are the reasons, next steps and account confirmation easy to spot?
- **Walkthrough presentation:** The browser is an adjacent simulation with an explicit confirm button and the same displayed code (an input only for the manual-address case). The host controls and lettered annotations sit outside the mock workspace, with markers next to the relevant UI. The viewport is blank, the rest of the chrome is a visual scaffold, and fonts fall back to local system sans/monospace. Are any of these choices distracting?

**Icon attribution:** Account and supporting line glyphs were drawn for this prototype as inline SVGs; no external icon set is used.

The prototype does not exercise native window attention, actual provider behavior or revocation, clipboard support outside the tested browser, native title-bar layout, right-to-left locales, or a second account identity. The switch example deliberately uses the same synthetic identity. Chinese uses the Client’s pending locale terminology; the new copy is for walkthrough review.
