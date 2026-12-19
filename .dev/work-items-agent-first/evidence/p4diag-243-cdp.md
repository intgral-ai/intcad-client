# p4diag-243 — Add address form via WebView2 CDP (Windows, installed 0.1.4 MSI)

VM `…-p4-win-eng`, source 9d647860361d, signed out, app started by `IntcadE2E`. DevTools on for one start
(`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222`, HKCU → browser pid 10200 of intcad 2660,
`--user-data-dir=…\Intcad\assistant-web-view\EBWebView`), ssh `-L` → Playwright `connectOverCDP`. Target `Assistant`
= `http://openskyfall-assistant.localhost/index.html`, 520x360 CSS px.

**#243 did not reproduce.** Two passes, Name/Address/API key/Models:
- Harness `type`: `keydown`(trusted; CapsLock keydowns; letters), `beforeinput`+`input` `inputType:"insertText"`,
  `isTrusted:true`; no `composition*`, one `change` on blur. DOM `Probe`/`https;//example.com/v1`/`dummy`/`m1` and
  **React `__reactProps$.value` matched the DOM in every field**; Add closed the form and listed "Probe ·
  https://example.com/v1" under Custom addresses.
- CDP `page.keyboard.type`: same event shape and React match; Add posted
  `{"type":"conn_custom","name":"Probe2","url":"https://example.com/v1","key":"dummy","models":["m1"]}`; Remove posted
  `{"type":"conn_custom_remove","id":"probe2"}` then `…"probe"}`. No re-render reset a field between typing and Add.

Explanations with evidence:
1. **The harness keyboard cannot type `:`** — `type "https://example.com/v1"` yields `https;//example.com/v1`
   (`:`→`;`); `key colon` and `key shift-semicolon` insert nothing; `key shift-a` gives lowercase `a` (case comes from
   toggling CapsLock, hence the CapsLock keydowns). A URL without `:` fails `plainAddress`, and `add()` then shows
   exactly "Enter a name and an http or https address." while the fields still hold text; an extra keystroke cannot
   help. Most likely source of the reported message in a harness run.
2. **The form's footer is covered at this panel size** — at 520x360 the page's "Sign-in needed / Mastra" bar and the
   composer (`textarea`, CSS y 273-313) lie over the form; a harness click on Add at its own rect (y 294-322) hit the
   `TEXTAREA` (`elementFromPoint` → `TEXTAREA`, event target `TEXTAREA`). Add only worked after scrolling its centre to
   y≈207.
3. **A modal hides the whole webview** — with Preferences and a `solid.shell` dialog open (`ui.inspect` `dialog`), the
   page got zero events (0/24 probe clicks, `rAF` 1 frame in 291 s, `screenshot` timed out) and painted nothing;
   closing both restored input at once (45 frames/700 ms). Viewport clicks had armed that dialog, not the form.

Deviations: the harness pass could only be added after fixing the single `:` via CDP; wry replaces
`window.ipc.postMessage`, so the exact post JSON was captured only for the CDP pass (wrapping
`window.chrome.webview.postMessage`). Cleanup: both test addresses removed (`mastra_custom:[]`, no `SolidCraft`/`Intcad`
cmdkey entry), env var removed, app restarted (DevTools off, nothing on 9222), tunnel closed, Assistant closed, signed out.
