# Blind participant session brief — Work Items panel (read to the participant)

You are taking part in a usability session for a desktop CAD application. We are testing
the application, not you. There are no trick questions and no time limit.

How the session works:

- The app is already open, signed in, with the mounting block design on screen. Use it as
  you normally would. Between tasks I will set up the next starting state; please wait for
  me to give the next sentence.
- I will give you one task at a time, in my words. Do the task, then tell me you are
  done. Say out loud what you are looking at, what you expect, and anything that
  surprises you. Thinking aloud is the useful part.
- If you get stuck, say so; I will note it and may move on. I cannot answer questions
  about how the feature works or tell you where to click.
- Please do not use a terminal, a file manager, or any other program. Stay in the app.
  Do not quit or relaunch it unless I ask.
- Please do not open the account menu or change account settings.
- Everything on screen is recorded locally for this study and is not shared with your
  name attached. Do not type passwords or codes anywhere.

## The tasks, one at a time, exactly as written

Give the observation sentence (item 6) **before** item 1 as a standing instruction, then
items 1–5 in order. Item 7 is a separate pass over reset copies. Item 8 is a final pass
over reset copies with input restrictions. Ask the participant to confirm each task is
finished before giving the next one.

**Standing instruction, before item 1 (item 6):**
> As you do this work, tell me whenever you see words or numbers you do not understand.

1. > Ask the assistant to slim down the mounting block while keeping its volume at or
   > below 20,000 mm³ and its overall dimensions within 20 × 30 × 35 mm.

2. > Agree to use the proposed size limit for this job and leave the material requirement
   > for another time.

3. > Decide which of the assistant's proposed mounting blocks to use so it can keep
   > working.

4. > Tell me why the mounting block change was delivered and then undo that delivery.

5. > Make the mounting block 35 mm tall and save it, then tell me what happened and
   > whether the file is still there before finishing the save.

6. (Already given as the standing instruction above; do not repeat it as a task. If the
   participant stops reporting, you may say once: “Keep telling me about any words or
   numbers you do not understand.”)

7. > At each stage, show me what you would do next.

8. > Do these jobs again using only the mouse wheel to scroll and Tab and Enter to
   > navigate and act, and explain what each result says without using its color.

## Rules for the session host

- Read each sentence exactly as written above, in the participant's language of the
  session (English UI → English prompts; if Chinese, use the neutral in-language
  equivalents frozen before the run, and record them). Do not paraphrase, add hints,
  name a menu, panel, button, file, number or expected result.
- Never mention engineering notes, pass criteria, fixtures, seeds, hashes, the fault, the
  observer's checks, or that this is item N of 8.
- Item 6 is a standing observation, not a task to complete. Item 7 needs fresh copies of
  the item 1–5 starting states. Item 8 needs fresh copies of items 1–5 and runs with
  wheel, Tab and Enter only; ordinary typing for entered values is allowed.
- If the participant asks whether something is “right”, answer only: “What do you think
  it means?” and record the question verbatim.
- Stop the session if the app crashes, the build identity is in doubt, or the participant
  sees anything that looks like engineering notes. Report, do not repair. For item 5, if
  the save failure appears before the participant saves, or Retry cannot recover in the
  window, stop that item and mark it `BLOCKED`; continue with the remaining items.
- Do not discuss results with the participant afterwards, and do not tell them which
  tasks succeeded.

## v2 changes

- Opening line no longer names `Box.sc`: in the v2 package the project's own design is
  saved under the project folder's name, so the design the participant sees is not
  `Box.sc`. The sentence now says "the mounting block design".
- Added one participant line and a host note about swapping the prepared starting state
  between tasks (v2 uses one prepared project per item and reset copies for items 7 and
  8; the observer closes and re-opens the project in the pause).
- Added the item 5 stop rule (pre-save failure or no in-window recovery → `BLOCKED`),
  matching the pre-armed fault rehearsal in `fault-5.md` and `observer.tmpl.md`.
- The eight task sentences above are unchanged.

