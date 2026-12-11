# Desktop account entry: final screenshots

Screenshots of the account entry as merged in Client `develop` at
`0c62231` (#147, #149 and #152). They are referenced from those pull requests.
This branch is not meant to be merged.

- **Build:** the Linux desktop binary built from `0c62231`, SHA-256
  `69d5f369f36674f8052fb8be917566c0dbd167f1d925c3694266368895dea737`.
- **Window:** Ubuntu 24.04 VM (XFCE, X11), 1440 × 900, the Sample Plate
  design open. Images are cropped to the IntCAD window.
- **Account settings:** placeholders (`*.example.invalid`). The account
  services are therefore unreachable, and a sign-in always ends in the
  "not available right now" failure.

States that need a real sign-in are not shown here. They include signed in with
credits, zero credits, waiting with the code and the success confirmation. See
the approved mockups in
[`docs/prototypes/account-entry`](https://github.com/intgral-ai/intcad-client/tree/9790017/docs/prototypes/account-entry)
(#138) for those.

| File | Shows |
| --- | --- |
| `f01-titlebar-window.png` | Whole window, signed out: the account icon and **Sign in** before the window buttons. |
| `f01-titlebar-detail.png` | The same title bar, close up. |
| `f02-titlebar-compact-detail.png` | Compact form: 960 px window at 175 % interface scale, icon only. |
| `f03-panel-signed-out-detail.png` | Account panel opened with the pointer. |
| `f04-panel-keyboard-detail.png` | Account panel opened with Enter; focus ring on **Sign in with browser**. |
| `f05-starting-detail.png` | Starting: step indicator with **Browser** current, **Cancel** only. |
| `f06-failed-detail.png` | Failure (pointer path): **Browser** still current, the reason and **Try signing in again**. |
| `f07-failed-keyboard-detail.png` | Failure (keyboard path): focus moved to the retry button, with its ring. |
| `f08-chat-prompt-window.png`, `f08-chat-prompt-detail.png` | Chat at the bottom centre with the one-line sign-in prompt above it. |
| `f09-review-prompt-window.png`, `f09-review-prompt-detail.png` | DFM Review in the right rail with the one-line prompt. |
| `f10-he-signed-out-detail.png` | Hebrew, signed-out panel. |
| `f11-he-failed-detail.png` | Hebrew, failure panel. |
| `f12-dark-panel-signed-out-detail.png` | Dark theme, signed-out panel. |
| `f13-dark-failed-detail.png` | Dark theme, failure panel. |
| `f14-green-phosphor-focus-detail.png` | Green Phosphor theme, keyboard focus ring on the retry button. |
