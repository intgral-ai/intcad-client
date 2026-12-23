import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

await fixture(async function decisionReviewSettlesAndKeepsMotion(page, push, language, words) {
  await page.setViewportSize({ width: 1024, height: 720 });
  const zh = language === 'zh';
  const stale = zh ? '要求在检查后已更改，此结果不再有效。' : 'The requirement changed after this check, so this result no longer counts.';
  const pending = zh ? '正在记录你的选择。' : 'Recording your choice.';
  const initial = {
    workItems: { context: '1', items: [], detail: null },
    workItemsDecision: { id: 'review', title: 'Review options', options: [
      { id: 'updated', title: 'Earlier design', ready: false, requirementChanged: true,
        checks: [{ title: 'Width', verdict: 'requirement_changed' }] },
    ] },
  };
  const assertions = [];
  await push(initial);
  assertions.push([await page.getByText(stale, { exact: true }).count() === 1, 'the stale check explains why its evidence no longer counts']);
  await push({ ...initial, workItemsDecision: { ...initial.workItemsDecision, choosing: true } });
  const later = page.getByRole('button', { name: words.workItemsDecisionLater });
  const none = page.getByRole('button', { name: words.workItemsDecisionNone });
  assert.equal(await later.isDisabled(), true);
  assert.equal(await none.isDisabled(), true);
  assertions.push([await page.getByText(pending, { exact: true }).count() === 1, 'a pending choice explains why exits are disabled']);
  await page.keyboard.press('Escape');
  assert.equal(await page.evaluate(() => window.messages.some(message => message.type === 'ticket_work_items_decision_close')), false);
  for (const error of ['Refused', 'Uncertain']) {
    await push({ ...initial, workItemsDecision: { ...initial.workItemsDecision, choosing: false, error } });
    assert.equal(await later.isDisabled(), false);
    assert.equal(await none.isDisabled(), false);
  }
  // "None of these" is an answer of its own: it carries the reason and does not just close the
  // page, and it needs no verified option (the only option here cannot be chosen).
  await push(initial);
  await page.evaluate(() => { window.messages.length = 0; });
  await page.getByRole('textbox').fill('  Keep the width limit.  ');
  await none.click();
  const answered = await page.evaluate(() => window.messages
    .filter(message => message.type.startsWith('ticket_work_items_decision_'))
    .map(message => [message.type, message.none, message.option ?? null, message.reason, message.review]));
  assert.deepEqual(answered, [['ticket_work_items_decision_choose', true, null, 'Keep the width limit.', 'review']],
    'None of these answers the Decision with no option');
  await push({ ...initial, workItemsDecision: { ...initial.workItemsDecision, preview: { option: 'updated', title: 'Option' } } });
  const surface = page.getByRole('region', { name: words.workItemsDecisionCamera });
  const box = await surface.boundingBox();
  const drag = async steps => {
    await page.evaluate(() => { window.messages.length = 0; });
    const start = box.x + 40;
    const y = box.y + 75;
    await page.mouse.move(start, y);
    await page.mouse.down();
    for (const dx of steps) await page.mouse.move(start + dx, y);
    // The release event can arrive beyond the last reported movement.
    await surface.evaluate((node, [x, y]) => node.dispatchEvent(new PointerEvent('pointerup',
      { bubbles: true, pointerId: 1, pointerType: 'mouse', clientX: x, clientY: y })), [start + 345, y]);
    const motion = await page.evaluate(() => window.messages
      .filter(message => message.type === 'ticket_work_items_preview_orbit').map(message => message.dx));
    await page.mouse.up();
    return motion.reduce((sum, dx) => sum + Math.max(-120, Math.min(120, dx)), 0);
  };
  const fast = await drag([300]);
  const slow = await drag([60, 120, 180, 240, 300]);
  assertions.push([fast === slow && fast === 345, 'fast and slow drags apply the same complete camera movement by release']);
  const failures = assertions.filter(([ok]) => !ok).map(([, text]) => text);
  assert.deepEqual(failures, [], 'decisionReviewSettlesAndKeepsMotion');
});
