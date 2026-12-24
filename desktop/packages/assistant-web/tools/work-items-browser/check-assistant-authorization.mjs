import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

/** The full Assistant page state, with the page's own aliases made the way the host sends them. */
function assistant(words, extra = {}) {
  return {
    view: 'assistant', state: 'ready', items: [], waiting: 0, stopped: false, pending: [],
    attachments: [], loading: [], picked: { groups: [], omitted: null }, dragging: false,
    attachView: false, attachSelection: false, images: false, selected: 0,
    selection: { groups: [], omitted: null }, radius: 0, permissions: 'ask', skill: '', skills: [],
    turn: null, agents: [{ id: 'mastra', name: 'Mastra', detail: '', hint: null }], agent: 'mastra',
    detecting: false, running: true, modes: [], mode: '', models: [], model: '', customModels: false,
    config: null, configPending: false, commands: [], notes: [], auth: null, missing: [],
    confirmNew: false, left: false, dark: false, dfm: { display: 'off', selected: null },
    strings: words, ...extra,
  };
}

const prompt = (text, index = 0) => ({
  kind: 'user', index, text, image: false, pictures: [], files: [], context: { groups: [], omitted: null },
});

const noSaved = async (locator, label) => {
  assert.doesNotMatch(await locator.innerText(), /\bsaved\b|已保存/i, `${label}: never claims the design was saved`);
};

await fixture(async function oneAuthorizationActionInBothLayouts(page, push, language, strings) {
  const zh = language === 'zh';
  const words = {
    ...strings,
    title: strings.assistant,
    messageBox: strings.webMessage,
    add: strings.addTip,
    moveBox: strings.webMove,
    alwaysAllow: strings.aiAlwaysAllow,
    details: zh ? '详细信息' : 'Details',
    copy: zh ? '复制' : 'Copy',
    undo: strings.undoChanges,
    turnLabel: 'Message {n}',
    working: strings.stateBusy,
  };
  await page.setViewportSize({ width: 760, height: 720 });

  const title7 = zh ? '允许智能体修改 Box 的宽度吗？' : 'Allow the agent to change Box width?';
  const details7 = 'edit.set_parameter: Box.length';
  const waiting7 = (answer) => assistant(words, {
    centre: 420, waiting: answer === null ? 1 : 0,
    items: [
      prompt('Make the box wider'),
      { kind: 'approval', id: 7, title: title7, details: details7, allowAlways: true, answer },
    ],
  });
  await push(waiting7(null));

  // Collapsed: the line's WaitingRow is the one place to answer the request.
  for (const name of [words.allowOnce, words.alwaysAllow, words.deny]) {
    assert.equal(await page.getByRole('button', { name, exact: true }).count(), 1,
      `oneAuthorizationActionInBothLayouts (${language}): collapsed offers one ${name}`);
  }
  assert.equal(await page.getByRole('button', { name: words.details, exact: true }).count(), 1,
    `oneAuthorizationActionInBothLayouts (${language}): collapsed has one Details toggle`);
  assert.equal(await page.locator('[data-centre-line] [data-approval-actions]').count(), 1,
    `oneAuthorizationActionInBothLayouts (${language}): collapsed shows one action group in the line`);
  await page.getByRole('button', { name: words.details, exact: true }).click();
  const detail = page.locator('[data-centre-line] [data-approval-details]');
  assert.equal(await detail.count(), 1, `oneAuthorizationActionInBothLayouts (${language}): Details opens in the line`);
  assert.ok((await detail.innerText()).includes(details7), `oneAuthorizationActionInBothLayouts (${language}): Details shows the request`);

  // Denying from the collapsed line sends one answer; the history stays in the conversation.
  await page.evaluate(() => { window.messages.length = 0; });
  await page.getByRole('button', { name: words.deny, exact: true }).click();
  const collapsedAnswers = await page.evaluate(() => window.messages.filter(message => message.type === 'approve'));
  assert.deepEqual(collapsedAnswers, [{ type: 'approve', id: 7, allow: false }],
    `oneAuthorizationActionInBothLayouts (${language}): Deny sends one refusal`);
  await push(waiting7(false));
  for (const name of [words.allowOnce, words.alwaysAllow, words.deny]) {
    assert.equal(await page.getByRole('button', { name, exact: true }).count(), 0,
      `oneAuthorizationActionInBothLayouts (${language}): a denied request offers no ${name} again`);
  }
  assert.equal(await page.locator('[data-approval-actions]').count(), 0,
    `oneAuthorizationActionInBothLayouts (${language}): a denied request has no action group`);
  await page.getByRole('button', { name: words.expand, exact: true }).click();
  await page.locator('[data-centre-body][data-open]').waitFor();
  const history7 = page.locator('[data-centre-body]');
  assert.equal(await history7.getByText(title7, { exact: true }).count(), 1,
    `oneAuthorizationActionInBothLayouts (${language}): the denied request is still in the conversation`);
  assert.equal(await history7.getByText(words.denied, { exact: true }).count(), 1,
    `oneAuthorizationActionInBothLayouts (${language}): the conversation records the denial`);
  assert.equal(await history7.locator('[data-approval-actions]').count(), 0,
    `oneAuthorizationActionInBothLayouts (${language}): the denied card has no controls`);

  // Expanded: a new request has one action group, in its conversation card, not the hidden line.
  const title8 = zh ? '允许智能体修改 Box 的高度吗？' : 'Allow the agent to change Box height?';
  const waiting8 = (answer) => assistant(words, {
    centre: 420, waiting: answer === null ? 1 : 0,
    items: [
      prompt('Make the box taller'),
      { kind: 'approval', id: 8, title: title8, details: 'edit.set_parameter: Box.height', allowAlways: true, answer },
    ],
  });
  await push(waiting8(null));
  for (const name of [words.allowOnce, words.alwaysAllow, words.deny]) {
    assert.equal(await page.getByRole('button', { name, exact: true }).count(), 1,
      `oneAuthorizationActionInBothLayouts (${language}): expanded offers one ${name}`);
  }
  assert.equal(await page.getByRole('button', { name: words.details, exact: true }).count(), 1,
    `oneAuthorizationActionInBothLayouts (${language}): expanded has one Details toggle`);
  assert.equal(await page.locator('[data-centre-body] [data-approval-actions]').count(), 1,
    `oneAuthorizationActionInBothLayouts (${language}): the card owns the open request`);
  const hiddenLine = page.locator('[data-centre-line]');
  assert.equal(await hiddenLine.getAttribute('aria-hidden'), 'true',
    `oneAuthorizationActionInBothLayouts (${language}): the closed line's WaitingRow is out of the accessibility tree`);
  assert.equal(await hiddenLine.evaluate(node => node.hasAttribute('inert')), true,
    `oneAuthorizationActionInBothLayouts (${language}): the closed line's WaitingRow is inert`);

  await page.evaluate(() => { window.messages.length = 0; });
  await page.getByRole('button', { name: words.allowOnce, exact: true }).click();
  const expandedAnswers = await page.evaluate(() => window.messages.filter(message => message.type === 'approve'));
  assert.deepEqual(expandedAnswers, [{ type: 'approve', id: 8, allow: true }],
    `oneAuthorizationActionInBothLayouts (${language}): Allow once sends one approval`);
  await push(waiting8(true));
  assert.equal(await page.locator('[data-centre-body]').getByText(words.allowed, { exact: true }).count(), 1,
    `oneAuthorizationActionInBothLayouts (${language}): the allowed request remains as history`);
  assert.equal(await page.locator('[data-approval-actions]').count(), 0,
    `oneAuthorizationActionInBothLayouts (${language}): an allowed request offers no action again`);
  assert.equal(await page.locator('[data-approval-badge="allowed"]').count(), 0,
    `oneAuthorizationActionInBothLayouts (${language}): a standalone approval card uses the neutral notice, not a success badge`);

  // The same single-action rule holds for an agent permission question.
  const heading = zh ? '智能体请求运行：shell.exit' : 'The agent asks to run: shell.exit';
  const permission = (answered) => assistant(words, {
    centre: 420, waiting: answered === null ? 1 : 0,
    items: [prompt('Inspect the model'), {
      kind: 'permission', index: 3, heading, answered,
      options: [
        { id: 'allow', name: zh ? '仅允许一次' : 'Allow once', kind: 'allow_once' },
        { id: 'reject', name: zh ? '拒绝' : 'Reject', kind: 'reject_once' },
      ],
    }],
  });
  await page.getByRole('button', { name: words.collapse, exact: true }).click();
  await page.waitForFunction(() => !document.querySelector('[data-centre-body]')?.hasAttribute('data-open'));
  await push(permission(null));
  assert.equal(await page.getByRole('button', { name: zh ? '仅允许一次' : 'Allow once', exact: true }).count(), 1,
    `oneAuthorizationActionInBothLayouts (${language}): collapsed permission offers one answer`);
  await page.getByRole('button', { name: words.expand, exact: true }).click();
  await page.locator('[data-centre-body][data-open]').waitFor();
  assert.equal(await page.getByRole('button', { name: zh ? '仅允许一次' : 'Allow once', exact: true }).count(), 1,
    `oneAuthorizationActionInBothLayouts (${language}): expanded permission offers one answer`);
  assert.equal(await page.getByRole('button', { name: zh ? '拒绝' : 'Reject', exact: true }).count(), 1,
    `oneAuthorizationActionInBothLayouts (${language}): expanded permission offers one reject`);
  assert.equal(await page.locator('[data-permission-card="3"]').count(), 1,
    `oneAuthorizationActionInBothLayouts (${language}): the conversation has one permission card`);
  await page.evaluate(() => { window.messages.length = 0; });
  await page.getByRole('button', { name: zh ? '仅允许一次' : 'Allow once', exact: true }).click();
  const permissionAnswers = await page.evaluate(() => window.messages.filter(message => message.type === 'permission'));
  assert.deepEqual(permissionAnswers, [{ type: 'permission', index: 3, option: 'allow' }],
    `oneAuthorizationActionInBothLayouts (${language}): a permission answer is sent once`);
  const answered = zh ? '回答：仅允许一次' : 'Answer: Allow once';
  await push(permission(answered));
  const card = page.locator('[data-permission-card="3"]');
  assert.equal(await card.getAttribute('data-tone'), 'note',
    `oneAuthorizationActionInBothLayouts (${language}): the answered permission is history, not a warning`);
  assert.equal(await card.getByText(answered, { exact: true }).count(), 1,
    `oneAuthorizationActionInBothLayouts (${language}): the permission answer remains in the conversation`);
  assert.equal(await page.locator('[data-centre-body] button').filter({ hasText: zh ? '仅允许一次' : 'Allow once' }).count(), 0,
    `oneAuthorizationActionInBothLayouts (${language}): the answered permission offers no action again`);
});

await fixture(async function allowanceIsNotSuccessAndChangesAreNotSaved(page, push, language, strings) {
  const zh = language === 'zh';
  const words = {
    ...strings,
    title: strings.assistant,
    messageBox: strings.webMessage,
    add: strings.addTip,
    moveBox: strings.webMove,
    alwaysAllow: strings.aiAlwaysAllow,
    details: zh ? '详细信息' : 'Details',
    copy: zh ? '复制' : 'Copy',
    undo: strings.undoChanges,
    turnLabel: 'Message {n}',
    working: strings.stateBusy,
  };
  await page.setViewportSize({ width: 900, height: 800 });

  // An automatic allowance is a note about permission; it does not turn a failed call into success.
  const autoText = zh ? '已自动允许：编辑 Box（你的权限设置）' : 'Auto-allowed: edit Box (your permission setting)';
  await push(assistant(words, {
    items: [
      prompt('Change the box'),
      { kind: 'notice', text: autoText, error: false },
    ],
  }));
  const autoNotice = page.locator('[data-slot="notice"]').filter({ hasText: autoText });
  assert.equal(await autoNotice.count(), 1, `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): the auto-allowed note is shown once`);
  assert.equal(await autoNotice.getAttribute('data-tone'), 'note',
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): auto-allowed is informational, not a success notice`);
  await noSaved(autoNotice, `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): auto-allowed notice`);

  const approvalTitle = zh ? '允许智能体修改 Box 吗？' : 'Allow the agent to change Box?';
  await push(assistant(words, {
    items: [
      prompt('Change the box, then report it failed'),
      {
        kind: 'tool', id: 'call-1', index: 1, title: 'edit: Box', toolKind: 'edit', status: 'failed',
        words: null, input: '{"length":40}', output: 'Error: the edit failed', pictures: [], file: null,
      },
      { kind: 'approval', id: 9, title: approvalTitle, details: null, allowAlways: false, answer: true },
    ],
  }));
  const badge = page.locator('[data-approval-badge="allowed"]');
  assert.equal(await badge.count(), 1, `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): the allowed row carries an authorization badge`);
  assert.equal((await badge.innerText()).trim(), strings.allowed,
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): the badge says allowed, not done`);
  const badgeClass = await badge.getAttribute('class') ?? '';
  assert.match(badgeClass, /badge-blue/, `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): Allowed is an info badge`);
  assert.doesNotMatch(badgeClass, /badge-green/, `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): Allowed is not a success badge`);
  assert.equal(await page.locator('[data-status="error"]').count(), 1,
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): the failed call still shows its failure after being allowed`);
  assert.ok((await page.locator('body').innerText()).includes(strings.allowed),
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): the allowed label is visible beside the failed call`);

  // Preview Accept/Reject updates the design's undo history, never a saved-file status.
  const reviewTitle = zh ? '修改 Box 的宽度' : 'Change Box width';
  const label = zh ? '1 项更改，一步撤销' : 'Changes: 1, one undo step';
  const review = (id, outcome) => ({
    kind: 'review', index: 1, review: id, steps: [reviewTitle], more: 0,
    made: [], changed: [{ name: 'Box', before: 40, after: 50 }], removed: [], outcome,
  });
  const changes = (undone) => ({ kind: 'changes', index: 2, label, undone, undoable: !undone });
  const pending = assistant(words, { items: [prompt('Make it wider'), review(11, 'Waiting'), changes(false)] });
  await push(pending);
  let card = page.locator('[data-review-card="11"]');
  assert.equal(await card.count(), 1, `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): the preview card is shown once`);
  assert.equal(await card.getByText(strings.reviewTitle, { exact: true }).count(), 1,
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): the preview card is titled as a preview`);
  const accept = card.getByRole('button', { name: strings.reviewAccept, exact: true });
  const reject = card.getByRole('button', { name: strings.reviewReject, exact: true });
  assert.equal(await accept.count(), 1, `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): a pending preview offers Accept`);
  assert.equal(await reject.count(), 1, `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): a pending preview offers Reject`);
  await noSaved(card, `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): pending preview`);
  await noSaved(page.locator('[data-changes-index="2"]'), `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): change count`);

  await page.evaluate(() => { window.messages.length = 0; });
  await accept.click();
  assert.deepEqual(await page.evaluate(() => window.messages.filter(message => message.type === 'review')),
    [{ type: 'review', id: 11, accept: true }],
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): Accept asks to apply the preview once`);
  await push(assistant(words, { items: [prompt('Make it wider'), review(11, 'Accepted'), changes(false)] }));
  card = page.locator('[data-review-card="11"]');
  assert.equal(await card.getAttribute('data-review-outcome'), 'Accepted',
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): the accepted preview keeps its outcome`);
  assert.equal(await card.getByText(strings.reviewAccepted, { exact: true }).count(), 1,
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): the accepted result says it applied to the design`);
  assert.equal(await card.getByRole('button').count(), 0,
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): an accepted preview offers no review action again`);
  await noSaved(card, `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): accepted preview`);
  assert.equal(await page.locator('[data-slot="notice"][data-tone="success"]').count(), 0,
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): accepting a preview is not styled as a success/saved toast`);

  await push(assistant(words, { items: [prompt('Make it narrower'), review(12, 'Waiting')] }));
  await page.evaluate(() => { window.messages.length = 0; });
  await page.locator('[data-review-card="12"]').getByRole('button', { name: strings.reviewReject, exact: true }).click();
  assert.deepEqual(await page.evaluate(() => window.messages.filter(message => message.type === 'review')),
    [{ type: 'review', id: 12, accept: false }],
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): Reject declines the preview once`);
  await push(assistant(words, { items: [prompt('Make it narrower'), review(12, 'Rejected')] }));
  card = page.locator('[data-review-card="12"]');
  assert.equal(await card.getByText(strings.reviewRejected, { exact: true }).count(), 1,
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): rejecting says nothing changed`);
  await noSaved(card, `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): rejected preview`);

  // Undo is one design-history action; its count never says the file was saved.
  const unsaved = zh ? '未保存的更改' : 'Unsaved changes';
  await push(assistant(words, { items: [prompt('Undo it'), { ...changes(false), unsaved }] }));
  const before = page.locator('[data-changes-index="2"]');
  assert.equal(await before.getByText(label, { exact: false }).count(), 1,
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): the actual change count is shown`);
  const undo = before.getByRole('button', { name: words.undo, exact: true });
  assert.equal(await undo.count(), 1, `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): undo is offered while it is the newest change`);
  assert.equal(await undo.getAttribute('data-variant'), 'ghost',
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): undo stays a secondary action`);
  assert.ok((await before.innerText()).includes(unsaved), 'the current dirty design is marked as unsaved');
  await page.evaluate(() => { window.messages.length = 0; });
  await undo.click();
  assert.deepEqual(await page.evaluate(() => window.messages.filter(message => message.type === 'undo')),
    [{ type: 'undo', index: 2 }],
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): Undo sends one undo for the changes`);
  await push(assistant(words, { items: [prompt('Undo it'), changes(true)] }));
  const after = page.locator('[data-changes-index="2"]');
  assert.equal(await after.getAttribute('data-undone'), 'true',
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): the undone change says so`);
  assert.equal(await after.getByText(strings.undone, { exact: false }).count(), 1,
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): the undone mark is visible`);
  assert.equal(await after.getByRole('button').count(), 0,
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): an undone change cannot be undone again`);
  await noSaved(after, `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): undone changes`);

  // The running turn's actual change count is a count, not a saved state.
  const turn = zh ? '2 项更改' : '2 changes';
  await push(assistant(words, { state: 'busy', turn, items: [] }));
  assert.equal(await page.getByText(turn, { exact: true }).count(), 1,
    `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): the running turn shows its change count`);
  await noSaved(page.locator('body'), `allowanceIsNotSuccessAndChangesAreNotSaved (${language}): running turn count`);

  const previewChanges = zh ? '预览修改' : 'Preview agent changes';
  const previewWords = { ...words, previewChanges, previewChangesNote: 'Preview on a copy' };
  await push(assistant(previewWords, { previewChanges: false, previewLocked: false }));
  const mode = page.getByRole('button', { name: words.modeAsk, exact: true });
  await mode.click({ timeout: 3000 });
  const toggle = page.getByRole('menuitemcheckbox', { name: previewChanges });
  await page.evaluate(() => { window.messages.length = 0; });
  await toggle.click({ timeout: 3000 });
  assert.deepEqual(await page.evaluate(() => window.messages.filter(m => ['permissions', 'preview_changes'].includes(m.type))),
    [{ type: 'preview_changes', on: true }], 'previewing must not grant permissions');
  await push(assistant(previewWords, { previewChanges: true, previewLocked: true }));
  if (!(await toggle.isVisible())) await mode.click({ timeout: 3000 });
  assert.equal(await toggle.getAttribute('aria-checked'), 'true');
  assert.equal(await toggle.isDisabled(), true);
  await page.keyboard.press('Escape');
});
