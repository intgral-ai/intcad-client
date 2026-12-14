/**
 * One shared scan of every Work Items surface.
 *
 * Every fixture calls it after its own assertions. It pushes states whose technical values are
 * unique sentinels (a filesystem path, a project path, an item id, a relation code, a ref, a
 * hash and an account id) and checks that they appear only inside collapsed technical details:
 * not in visible text, `title` or accessible names. It also opens every technical disclosure
 * from the keyboard and checks it offers Copy.
 */

const SENTINELS = {
  file: '/private/fs-sentinel-7719/Secret.sc',
  project: 'project-sentinel-7719/Part.sc',
  id: 'id-sentinel-7719',
  rel: 'rel-sentinel-7719',
  ref: 'refs/heads/ref-sentinel-7719',
  hash: 'deadbeefcafe7719',
  account: 'acct-sentinel-7719',
};

function withSentinels(state) {
  const value = JSON.parse(JSON.stringify(state));
  const workItems = value.workItems;
  if (workItems && typeof workItems === 'object') {
    workItems.checkout = { root: SENTINELS.file, branch: SENTINELS.ref, head: SENTINELS.hash, kind: 'main' };
    if (workItems.detail) {
      const detail = workItems.detail;
      detail.editTarget = { reference: SENTINELS.ref, tip: SENTINELS.hash };
      detail.locations = [{ reference: SENTINELS.ref, tip: SENTINELS.hash }];
      if (detail.definition) detail.definition.links = [{ rel: SENTINELS.rel, id: SENTINELS.id }];
      detail.links = [{ rel: SENTINELS.rel, id: SENTINELS.id }];
      detail.events = [{ type: 'comment', actor: SENTINELS.account, text: 'a note' }];
    }
    if (workItems.comparison) {
      const comparison = workItems.comparison;
      comparison.sourceRef = SENTINELS.ref;
      comparison.sourceTip = SENTINELS.hash;
      comparison.targetRef = SENTINELS.ref;
      comparison.targetTip = SENTINELS.hash;
      comparison.base = SENTINELS.hash;
      if (!comparison.conflicts) comparison.conflicts = [];
      comparison.conflicts = [{ path: SENTINELS.project, stages: [], choice: null }];
    }
  }
  value.workItemsThirdRetained = SENTINELS.file;
  if (value.workItemsContribution && typeof value.workItemsContribution === 'object') {
    value.workItemsContribution.directory = SENTINELS.file;
    value.workItemsContribution.label = 'reviewer';
  }
  value.workItemsUnrecorded = {
    paths: [SENTINELS.project], manual: [SENTINELS.project], inspect: [{ path: SENTINELS.project, base: SENTINELS.hash, current: SENTINELS.hash }],
    error: null, lock: null,
  };
  value.workItemsNotice = {
    root: SENTINELS.file, headline: 'Delivery recorded.', summary: 'The delivered version was recorded.',
    primaryAction: 'history', operation: 'delivered', outcome: 'recorded', item: SENTINELS.id,
    paths: [SENTINELS.project], target: SENTINELS.ref, commit: SENTINELS.hash, receiptPath: SENTINELS.project,
    actor: SENTINELS.account, at: 1,
  };
  return value;
}

async function rendered(page) {
  return page.evaluate(() => {
    const attributes = Array.from(document.querySelectorAll('body [title], body [aria-label], body [alt]'))
      .flatMap(node => [node.getAttribute('title'), node.getAttribute('aria-label'), node.getAttribute('alt')])
      .filter(Boolean).join('\n');
    return `${document.body.innerText}\n${attributes}`;
  });
}

async function closeDisclosures(page) {
  await page.evaluate(() => {
    document.querySelectorAll('[aria-expanded="true"][aria-controls]').forEach(node => node.click());
  });
}

async function scanState(page, push, language, state, label) {
  try {
    await push(withSentinels(state));
  } catch (error) {
    throw new Error(`${language}/${label}: the surface failed to render: ${error.message}`);
  }
  await closeDisclosures(page);
  const text = await rendered(page);
  for (const [kind, sentinel] of Object.entries(SENTINELS)) {
    if (text.includes(sentinel)) {
      throw new Error(`${language}/${label}: the ${kind} value ${sentinel} is outside the details`);
    }
  }
}

/** Every technical disclosure is reachable from the keyboard and offers Copy. */
async function scanCopies(page, strings) {
  const details = page.getByRole('button', { name: strings.workItemsTechnicalDetails });
  const count = await details.count();
  for (let index = 0; index < count; index += 1) {
    const toggle = details.nth(index);
    if (!(await toggle.isVisible())) continue;
    await toggle.focus();
    await page.keyboard.press('Enter');
    const expanded = await page.evaluate(() => document.activeElement?.getAttribute('aria-expanded'));
    const copies = page.getByRole('button', { name: strings.workItemsTechnicalCopy });
    if ((await copies.count()) === 0 || expanded !== 'true') {
      throw new Error('a technical disclosure has no keyboard-reachable Copy');
    }
    const label = await copies.last().getAttribute('aria-label');
    const text = (await copies.last().innerText()).trim();
    if (!label && !text) throw new Error('a technical Copy control has no accessible label');
    await copies.last().focus();
    await page.keyboard.press('Enter');
    await toggle.focus();
    await page.keyboard.press('Enter');
  }
}

export async function scanWorkItemsSurfaces(page, push, language, strings) {
  const base = { workItemsContext: '1', workItemsCanComment: true, strings };
  const goal = { goal: 'bracket', seen: 'goal-tip', title: 'Finish the bracket', requirements: [], tasks: [] };
  const detail = (kind) => ({
    id: 'bracket', definition: { kind, title: 'Finish the bracket' }, locations: [], editTarget: null, events: [], error: null,
  });
  const surfaces = [
    ['home', { ...base, workItems: { context: '1', items: [], detail: null, error: null },
      workItemsInbox: { loaded: true, generation: 2, goals: [goal], requests: [] } }],
    ['detail', { ...base, workItems: { context: '1', error: null,
        items: [{ id: 'bracket', kind: 'ticket', title: 'Finish the bracket', locations: [] }], detail: detail('ticket') } }],
    ['goal detail', { ...base, workItems: { context: '1', error: null,
        items: [{ id: 'bracket', kind: 'goal', title: 'Finish the bracket', locations: [] }], detail: detail('goal') },
      workItemsInbox: { loaded: true, generation: 2, goals: [goal], requests: [] }, workItemsGoalPage: 'page' }],
    ['comparison', { ...base, workItems: { context: '1', error: null,
        items: [{ id: 'bracket', kind: 'ticket', title: 'Finish the bracket', locations: [] }], detail: detail('ticket'),
        comparison: { id: 'cmp', item: 'bracket', sourceRef: '', sourceTip: '', targetRef: '', targetTip: '', base: '',
          conflicts: [], choicesLocked: false, candidate: null, published: false, formalDelivery: false, deliveryBlocked: false } } }],
    ['prepared delivery', { ...base, workItems: { context: '1', error: null,
        items: [{ id: 'bracket', kind: 'ticket', title: 'Finish the bracket', locations: [] }], detail: detail('ticket'),
        comparison: { id: 'cmp', item: 'bracket', sourceRef: SENTINELS.ref, sourceTip: SENTINELS.hash,
          targetRef: SENTINELS.ref, targetTip: SENTINELS.hash, base: SENTINELS.hash, conflicts: [], choicesLocked: true,
          candidate: { commit: SENTINELS.hash, tree: SENTINELS.hash,
            files: [{ path: SENTINELS.project, mode: '100644', object: SENTINELS.hash, canPreview: false }],
            models: [{ path: SENTINELS.project, mode: '100644', object: SENTINELS.hash, canPreview: false }] },
          published: false, formalDelivery: true, deliveryBlocked: false } } }],
    ['notice', { ...base, workItems: { context: '1', items: [], detail: null, error: null } }],
    ['contribution receipt', { ...base, workItems: { context: '1', error: null,
        items: [{ id: 'bracket', kind: 'ticket', title: 'Finish the bracket', locations: [] }], detail: detail('ticket') },
      workItemsContribution: { status: 'started', label: 'reviewer', directory: SENTINELS.file } }],
  ];
  for (const [label, state] of surfaces) {
    await scanState(page, push, language, state, label);
    await scanCopies(page, strings);
  }
}
