import { useEffect, useRef, useState } from 'react';
import { post, withinTicketActivation } from '../host';
import type { TicketsState, WorkItemsCheckout, WorkItemsComparison, WorkItemsError, WorkItemsThirdEditor } from '../host';
import { CheckoutNote } from './parts';
import { GitIdentity } from './GitIdentity';
import { Badge } from '@/ds/components/Badge';
import { Button } from '@/ds/components/Button';
import { ErrorNotice, TechnicalDetails } from './ErrorNotice';
import { WorkItemsReview } from './WorkItemsReview';
import { designNames, fill } from './shared';

export function WorkItemsComparisonView({ view, checkout, context, words, canChoose, error, identity, checkoutPending, checkoutError, thirdEditor, thirdBusy, thirdRetained, accessNotices, activation, goalDesign, goalReview, targetLabel }: {
  view: WorkItemsComparison; checkout?: WorkItemsCheckout | null; context: string; words: TicketsState['strings']; canChoose: boolean; error?: WorkItemsError | null;
  identity?: boolean;
  checkoutPending?: boolean; checkoutError?: WorkItemsError | null;
  thirdEditor?: WorkItemsThirdEditor | null; thirdBusy?: boolean; thirdRetained?: string | null;
  accessNotices?: React.ReactNode;
  activation?: string;
  goalDesign?: string | null;
  goalReview?: boolean;
  /** The plain label of the destination this person picked, repeated on confirmation. */
  targetLabel?: string;
}) {
  const comparison = view.id;
  const candidate = view.candidate;
  const names = designNames(view.conflicts.map(entry => entry.path));
  const candidateNames = designNames([
    ...(candidate?.files ?? []).map(file => file.path),
    ...(candidate?.models ?? []).map(file => file.path),
  ]);
  const previewOrder = (a: { path: string }, b: { path: string }) => Number(b.path === goalDesign) - Number(a.path === goalDesign);
  const formalDelivery = view.formalDelivery === true;
  const cancel = () => post({ type: 'ticket_work_items_compare_cancel', context, comparison, keepSaved: goalReview });
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (goalReview) return;
    heading.current?.focus();
  }, [comparison]);
  useEffect(() => {
    if (goalReview) return;
    const escape = withinTicketActivation((event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        if (!thirdEditor) post({ type: 'ticket_work_items_compare_cancel', context, comparison });
      }
    });
    window.addEventListener('keydown', escape);
    return () => window.removeEventListener('keydown', escape);
  }, [activation, context, comparison, thirdEditor, goalReview]);
  const retryHeader = { label: words.workItemsRetryRead, run: () => post({ type: 'ticket_work_items_read_retry', context, comparison }) };
  // The comparison cannot read the page again in place: close it, then read the page again.
  const reload = { label: words.workItemsRefresh, run: () => {
    post({ type: 'ticket_work_items_compare_cancel', context, comparison });
    post({ type: 'ticket_work_items_refresh', context });
  } };
  // A full refresh closes the comparison before reading again.
  const noticeError = (value: WorkItemsError): WorkItemsError => {
    if (value.action === 'refresh') return { ...value, action: 'retry_read' };
    return value;
  };
  // A retry is offered only when it re-sends the request that failed: the last preview.
  const [lastPreview, setLastPreview] = useState<{ path: string; stage: number } | null>(null);
  const preview = (path: string, stage: number) => {
    setLastPreview({ path, stage });
    post({ type: 'ticket_work_items_compare_preview', context, comparison, path, stage });
  };
  const retryPreview = lastPreview ? { run: () => post({ type: 'ticket_work_items_compare_preview', context, comparison, ...lastPreview }) } : null;
  const targetOpen = !!checkout?.branch && checkout.branch === view.targetRef;
  // The publish may have landed although no answer came back: no "has not changed" claim and no
  // second write, only the page check that can show the task as it is now.
  const publishUnverified = !formalDelivery && !view.published && !!candidate && !!error
    && (error.situation === 'incomplete' || error.situation === 'interrupted') && !targetOpen;
  const unresolved = view.conflicts.filter(path => !path.choice).length;
  const sides = [
    { stage: 1, name: words.workItemsAncestor, revision: view.base },
    { stage: 2, name: formalDelivery ? words.workItemsDeliveryTarget : words.workItemsCurrent, ref: view.targetRef, revision: view.targetTip, author: view.targetAuthor },
    { stage: 3, name: formalDelivery ? words.workItemsDeliverySource : words.workItemsIncoming, ref: view.sourceRef, revision: view.sourceTip, author: view.sourceAuthor },
  ];
  const title = formalDelivery ? words.workItemsDeliveryHeading : words.workItemsCompare;
  const prepare = { label: formalDelivery ? words.workItemsDeliveryPrepare : words.workItemsPrepare,
    disabled: unresolved > 0 || !canChoose || !!candidate || !!thirdEditor,
    run: () => post({ type: 'ticket_work_items_compare_prepare', context, comparison }) };
  const publish = { label: words.workItemsPublishTask, disabled: !canChoose || !!thirdEditor || targetOpen,
    run: () => candidate && post({ type: 'ticket_work_items_compare_publish', context, comparison, candidate: candidate.commit }) };
  const checkoutNote = !goalReview && <CheckoutNote checkout={checkout} words={words} pending={checkoutPending} error={checkoutError} context={context} retry={retryHeader} />;
  const body = <div className="space-y-3">
        {error && !(targetOpen && error.refusal === 'publish_open_task') &&
          <ErrorNotice error={publishUnverified ? { ...error, action: 'none', next: '' } : noticeError(error)}
            words={words} context={context} retry={reload} />}
        {error && identity && <GitIdentity context={context} words={words} />}
        {view.previewError && <ErrorNotice error={noticeError(view.previewError)} words={words} context={context} retry={retryPreview} />}
        {view.previewPending && <p role="status" className="text-sm">{words.workItemsPreviewPending}</p>}
        {thirdRetained && <div role="status" className="text-xs">
          <p>{words.workItemsThirdRetained}</p>
          <TechnicalDetails words={words} text={thirdRetained} />
        </div>}
        {thirdEditor && <div className="space-y-2 rounded-lg border border-border bg-card p-3">
          <p role="status" className="text-sm">{thirdEditor === 'running' ? words.workItemsThirdRunning
            : thirdEditor === 'ready' ? words.workItemsThirdReady : words.workItemsThirdFailed}</p>
          <div className="flex flex-wrap gap-2">
            <Button size="sm" variant="primary" disabled={thirdEditor !== 'ready' || !canChoose}
              onClick={() => post({ type: 'ticket_work_items_third_import', context, comparison })}>{words.workItemsThirdImport}</Button>
            <Button size="sm" variant="ghost" disabled={thirdEditor === 'running'}
              onClick={() => post({ type: 'ticket_work_items_third_cancel', context, comparison })}>{words.workItemsThirdCancel}</Button>
          </div>
        </div>}
        <div className="grid gap-2 sm:grid-cols-3">
          {sides.map(side => <div key={side.stage} className="min-w-0 space-y-1 rounded-lg border border-border bg-card p-3">
            <h2 className="text-sm font-semibold">{side.name}</h2>
            {side.author && <p className="break-words text-xs">{side.author}</p>}
            <TechnicalDetails words={words} text={[side.ref, side.revision].filter(Boolean).join('\n')} />
          </div>)}
        </div>
        <p aria-live="polite" className="text-sm">{view.conflicts.length ? `${words.workItemsUnresolved}: ${unresolved}` : words.workItemsNoConflicts}</p>
        {formalDelivery && candidate && <section className="space-y-2 rounded-lg border border-border bg-card p-3">
          <h2 className="text-sm font-semibold">{words.workItemsDeliveryFrozen}</h2>
          <TechnicalDetails words={words} text={candidate.tree} />
          {candidate.files?.length === 0 && <p className="text-xs">{words.workItemsDeliveryNoChanges}</p>}
          <ul className="space-y-2 text-xs">
            {candidate.files?.map(file => <li key={file.path} className="space-y-1 border-t border-border pt-2">
              <p className="break-words font-medium">{candidateNames.get(file.path)}</p>
              <TechnicalDetails words={words} text={file.path} />
              {file.object ? <TechnicalDetails words={words} text={file.object} /> : <p>{words.workItemsFileAbsent}</p>}
            </li>)}
          </ul>
          {candidate.models && <p role="status" className="text-xs">{words.workItemsDeliveryValidated}</p>}
          {!!candidate.models?.length && <section className="space-y-2">
            <h3 className="text-xs font-semibold">{words.workItemsDeliveryModels}</h3>
            {candidate.models.slice().sort(previewOrder).map(file => {
              const image = view.preview;
              const showImage = image?.stage === 4 && image.path === file.path && image.revision === candidate.commit && image.object === file.object;
              const name = candidateNames.get(file.path);
              return <div key={file.path} className="space-y-1 border-t border-border pt-2 text-xs">
                <p className="break-words font-medium">{name}</p>
                <TechnicalDetails words={words} text={file.path} />
                {file.object ? <TechnicalDetails words={words} text={file.object} /> : <p>{words.workItemsFileAbsent}</p>}
                {file.canPreview && <Button size="sm" variant="ghost" disabled={view.previewPending}
                  aria-label={`${words.workItemsPreviewGeometry}: ${name}`}
                  onClick={() => preview(file.path, 4)}>
                  {words.workItemsPreviewGeometry}
                </Button>}
                {showImage && <img width={320} height={240} className="block h-auto max-w-full rounded"
                  src={`data:image/png;base64,${image.png}`} alt={name} />}
              </div>;
            })}
          </section>}
          {view.delivery ? <div role="status" className="space-y-1">
            <h3 className="text-sm font-semibold">{words.workItemsDeliveryRecorded}</h3>
            <TechnicalDetails words={words} text={`${view.delivery.commit}\n${view.delivery.receipt}`} />
          </div> : <>
            <p className="text-xs text-muted-foreground">{words.workItemsDeliveryScope}</p>
            {checkout?.branch === view.targetRef && <p role="status" className="text-xs">{words.workItemsDeliveryWindowUpdate}</p>}
            {view.deliveryBlocked
              ? <p role="status" className="text-xs">{words.workItemsDeliveryBlocked}</p>
              : candidate.models && <Button size="sm" variant="primary" disabled={!canChoose || !!thirdEditor}
                onClick={() => post({ type: 'ticket_work_items_delivery_confirm', context, comparison, targetTip: view.targetTip, tree: candidate.tree })}>
                {targetLabel ? fill(words.workItemsDeliveryConfirmTo, { name: targetLabel }) : words.workItemsDeliveryConfirm}
              </Button>}
          </>}
        </section>}
        {!formalDelivery && candidate && <div className="space-y-2 rounded-lg border border-border bg-card p-3">
          {view.published
            ? <h2 role="status" className="text-sm font-semibold">{words.workItemsTaskPublished}</h2>
            : !publishUnverified && <h2 role="status" className="text-sm font-semibold">{words.workItemsCandidate}</h2>}
          <TechnicalDetails words={words} text={candidate.commit} />
          {!view.published && (publishUnverified
            ? <Button size="sm" variant="primary" disabled={!!thirdEditor} onClick={reload.run}>{reload.label}</Button>
            : <>
              <p className="text-xs text-muted-foreground">{words.workItemsPublishScope}</p>
              {targetOpen && <p role="status" className="text-xs">{words.workItemsPublishOpenTask}</p>}
              {!goalReview && <Button size="sm" variant="primary" disabled={publish.disabled} onClick={publish.run}>{publish.label}</Button>}
            </>)}
        </div>}
        {view.conflicts.slice().sort(previewOrder).map(path => <section key={path.path} className="space-y-2 rounded-lg border border-border p-3" aria-label={names.get(path.path)}>
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="min-w-0 flex-1 break-words text-sm font-semibold">{names.get(path.path)}</h2>
            <TechnicalDetails words={words} text={path.path} />
            <Badge variant="neutral" emphasis="subtle" size="sm">{path.choice
              ? path.choice === 'current' ? words.workItemsKeepCurrent : path.choice === 'incoming' ? words.workItemsTakeIncoming : words.workItemsThirdChoice
              : words.workItemsUnresolved}</Badge>
          </div>
          <div className="grid gap-2 sm:grid-cols-3">
            {sides.map(side => {
              const stage = path.stages.find(entry => entry.stage === side.stage);
              const image = view.preview;
              const showImage = image && image.path === path.path && image.stage === side.stage
                && image.revision === side.revision && image.object === stage?.object;
              const label = `${side.name}: ${names.get(path.path)}`;
              return <div key={side.stage} className="min-w-0 space-y-1 rounded border border-border bg-card p-2">
                <h3 className="text-xs font-semibold">{side.name}</h3>
                {stage ? <TechnicalDetails words={words} text={`${stage.object} · ${stage.mode}`} />
                  : <p className="text-xs">{words.workItemsFileAbsent}</p>}
                {stage?.canPreview && (
                  <Button size="sm" variant="ghost" disabled={view.previewPending} aria-label={`${words.workItemsPreviewGeometry}: ${label}`}
                    onClick={() => preview(path.path, side.stage)}>
                    {words.workItemsPreviewGeometry}
                  </Button>
                )}
                {stage?.canPreview === false && <p className="text-xs text-muted-foreground">{words.workItemsPreviewUnavailable}</p>}
                {stage?.canPreview && side.stage !== 1 && canChoose && !view.choicesLocked &&
                  <Button size="sm" variant="ghost" disabled={thirdBusy} aria-label={`${words.workItemsThirdOpen}: ${label}`}
                    onClick={() => post({ type: 'ticket_work_items_third_open', context, comparison, path: path.path, stage: side.stage })}>
                    {words.workItemsThirdOpen}
                  </Button>}
                {showImage && <img width={320} height={240} className="block h-auto max-w-full rounded"
                  src={`data:image/png;base64,${image.png}`} alt={label} />}
              </div>;
            })}
          </div>
          <div className="flex flex-wrap gap-2">
            {(['current', 'incoming'] as const).map(choice => (
              <button type="button" key={choice} aria-pressed={path.choice === choice} disabled={!canChoose || view.choicesLocked || !!thirdEditor}
                className="rounded border border-border px-2 py-1 text-xs hover:bg-fill-subtle focus-visible:outline-2 focus-visible:outline-border-focus disabled:opacity-60"
                onClick={() => post({ type: 'ticket_work_items_compare_choose', context, comparison, path: path.path, choice })}>
                {choice === 'current' ? words.workItemsKeepCurrent : words.workItemsTakeIncoming}
              </button>
            ))}
          </div>
        </section>)}
  </div>;
  if (goalReview) return <div className="h-dvh min-h-0">
    <WorkItemsReview title={title}
      back={{ label: words.workItemsManualBack, run: cancel, disabled: !!thirdEditor }}
      primary={formalDelivery || view.published || publishUnverified ? undefined : candidate ? publish : prepare}>
      {accessNotices}
      {body}
    </WorkItemsReview>
  </div>;
  return (
    <div className="flex h-dvh flex-col bg-background text-foreground">
      {accessNotices}
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-border px-4 py-3">
        <h1 ref={heading} tabIndex={-1} className="text-lg font-semibold focus-visible:outline-2 focus-visible:outline-border-focus">{title}</h1>
        <div className="flex items-center gap-2">
          <Button size="sm" variant="ghost" disabled={!!thirdEditor} onClick={cancel}>
            {view.published || view.delivery ? words.workItemsCloseComparison : words.workItemsCancel}
          </Button>
          <Button size="sm" variant="primary" disabled={prepare.disabled} onClick={prepare.run}>{prepare.label}</Button>
        </div>
      </header>
      <div className="px-4 pt-3">{checkoutNote}</div>
      <main className="min-h-0 flex-1 overflow-y-auto p-4">{body}</main>
    </div>
  );
}
