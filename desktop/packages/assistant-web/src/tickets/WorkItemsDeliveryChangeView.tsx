import { useCallback, useId, useLayoutEffect, useRef, useState } from 'react';
import { Button } from '@/ds/components/Button';
import { post } from '../host';
import type {
  TicketsState, WorkItemsDeliveryChange, WorkItemsDeliveryPreview, WorkItemsDeliveryResult, WorkItemsError, WorkItemsHistoryReceipt,
} from '../host';
import { ErrorNotice, TechnicalDetails } from './ErrorNotice';
import { snapshotRequestId, WorkItemsSnapshotView } from './WorkItemsSnapshotView';
import { designNames } from './shared';
import { GitIdentity } from './GitIdentity';
import { WorkItemsReview } from './WorkItemsReview';
import type { ResultAttempt } from './WorkItemsSnapshotView';

type Words = TicketsState['strings'];
type Version = Extract<WorkItemsDeliveryChange, { operation: 'restore' }>['version'];
type Attempt =
  | { request: string; operation: 'delivery_preview'; change: WorkItemsDeliveryChange }
  | { request: string; operation: 'delivery_confirm'; review: WorkItemsDeliveryPreview };
type InspectionRetired = { kind: 'stale' | 'request_limit' } | { kind: 'refused'; error: WorkItemsError | null };

const fieldClass = 'w-full rounded border border-border bg-background px-2 py-1 text-sm focus-visible:outline-2 focus-visible:outline-border-focus';
const pathEncoder = new TextEncoder();
// Match the native literal restore path limit, which counts UTF-8 bytes.
const MAX_RESTORE_PATH_BYTES = 1024;

export function WorkItemsDeliveryChangeView({ context, page, generation, item, target, tip, receipt, operation, openInWindow,
  busy, words, nativeReply, snapshotReply, snapshotRefusals, snapshotRefusalOverflow, snapshotBusy, onClose, onPinExpired,
  assistantAvailable, onContinue }: {
  context: string; page: string; generation: string; item: string; target: string; tip: string; openInWindow: boolean;
  receipt: WorkItemsHistoryReceipt; operation: WorkItemsDeliveryChange['operation']; busy: boolean; words: Words;
  nativeReply: TicketsState['workItemsDeliveryChange'];
  snapshotReply: TicketsState['workItemsSnapshot']; snapshotRefusals: TicketsState['workItemsSnapshotRefusals'];
  snapshotRefusalOverflow: boolean; snapshotBusy: boolean;
  onClose: () => void; onPinExpired: () => void;
  assistantAvailable?: boolean; onContinue?: () => void;
}) {
  const [attempt, setAttempt] = useState<Attempt | null>(null);
  const [inspection, setInspection] = useState<ResultAttempt | null>(null);
  const [inspectionRetired, setInspectionRetired] = useState<InspectionRetired | null>(null);
  const requestInFlight = useRef(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const status = useRef<HTMLDivElement>(null);
  const inspectButton = useRef<HTMLButtonElement>(null);
  const returnToInspect = useRef(false);
  const pathErrorId = useId();
  const [version, setVersion] = useState<Version | ''>('');
  const [path, setPath] = useState('');
  const [mainline, setMainline] = useState('');
  const [exclusive, setExclusive] = useState(false);
  const undo = operation === 'undo';
  const reply = attempt && nativeReply?.request === attempt.request && nativeReply.operation === attempt.operation
    && nativeReply.context === context && nativeReply.item === item && nativeReply.tip === tip ? nativeReply : null;
  const result = reply?.status === 'delivery_result' ? reply.result : null;
  const evidence = reply?.status === 'delivery_ready' ? reply.review : attempt?.operation === 'delivery_confirm' ? attempt.review : null;
  const review = evidence?.context === context && evidence.generation === generation && evidence.item === item
    && evidence.target === target && evidence.tip === tip && evidence.commit === receipt.commit && evidence.receiptPath === receipt.path
    && evidence.operation === operation ? evidence : null;
  const requested = attempt?.operation === 'delivery_preview' ? attempt.change : null;
  const exactVersion = requested?.operation !== 'restore' || (review?.operation === 'restore'
    && review.path === requested.path && review.version === requested.version
    && review.sourceCommit === (requested.version === 'delivery' ? receipt.commit : receipt.target));
  const mergeUndo = undo && review?.parents.length === 2;
  const targetParent = mergeUndo ? review.parents[0] : undefined;
  const pending = attempt !== null && (!reply || reply.status === 'pending');
  const ready = reply?.status === 'delivery_ready' && !!review && exactVersion;
  const failed = reply?.status === 'failed' ? reply.error : reply?.status === 'delivery_ready' && (!review || !exactVersion) ? '' : null;
  const invalidPin = result?.status === 'stale' || result?.status === 'recorded' || result?.status === 'recorded_needs_recovery';
  const recordedCommit = result?.status === 'recorded' ? result.commit : null;
  const inspectionRefusal = inspection && snapshotRefusals?.find(refusal =>
    refusal.page === inspection.page && (refusal.kind ?? 'snapshot') === 'result' && refusal.request === inspection.request);
  const inspectionReply = inspection && snapshotReply?.page === inspection.page && snapshotReply.request === inspection.request
    && snapshotReply.kind === 'result' ? snapshotReply : null;
  const retiredKind: InspectionRetired['kind'] | null = inspectionRefusal?.status === 'stale'
      || inspectionReply?.status === 'stale' ? 'stale'
    : inspectionRefusal?.status === 'request_limit' ? 'request_limit'
    : inspectionRefusal?.status === 'refused' ? 'refused'
    : inspectionReply?.status === 'refused' ? 'refused' : null;
  const retiredError = inspectionRefusal?.status === 'refused' ? inspectionRefusal.error
    : inspectionReply?.status === 'refused' ? inspectionReply.error : null;
  const pathTooLong = pathEncoder.encode(path).length > MAX_RESTORE_PATH_BYTES;
  const canPreviewRestore = !!version && path.length > 0 && !pathTooLong && !busy;

  const preview = useCallback((change: WorkItemsDeliveryChange) => {
    if (requestInFlight.current) return;
    requestInFlight.current = true;
    const request = requestId();
    setAttempt({ request, operation: 'delivery_preview', change });
    post({ type: 'ticket_work_items_delivery_change_preview', page, context, item, tip, request, generation, target,
      commit: receipt.commit, receiptPath: receipt.path, change });
  }, [page, context, item, tip, generation, target, receipt.commit, receipt.path]);

  useLayoutEffect(() => {
    heading.current?.focus();
    if (undo) preview({ operation: 'undo' });
  }, [undo, preview]);
  useLayoutEffect(() => {
    // The merge undo keeps the delivery target's parent. On its own that is the only earlier
    // version, so the choice starts there instead of blank.
    if (review?.parents.length === 2) setMainline('1');
  }, [review?.parents.length]);
  useLayoutEffect(() => {
    if (invalidPin) onPinExpired();
  }, [invalidPin, onPinExpired]);
  useLayoutEffect(() => {
    if (ready || result?.status || failed !== null) status.current?.focus();
  }, [ready, result?.status, failed]);
  useLayoutEffect(() => {
    if (!retiredKind) return;
    setInspectionRetired(retiredKind === 'refused' ? { kind: 'refused', error: retiredError } : { kind: retiredKind });
  }, [retiredKind, retiredError]);
  useLayoutEffect(() => {
    setInspectionRetired(null);
  }, [recordedCommit]);
  useLayoutEffect(() => {
    if (inspection || !returnToInspect.current) return;
    const button = inspectButton.current;
    if (button && !button.disabled) button.focus();
    else status.current?.focus();
    returnToInspect.current = false;
  }, [inspection, snapshotBusy, inspectionRetired]);

  const close = () => {
    if (attempt) post({ type: 'ticket_work_items_delivery_change_close', page, context, item, tip, request: attempt.request });
    onClose();
  };
  const canConfirm = ready && !busy && exclusive && (!mergeUndo || (targetParent?.number === 1 && mainline === '1'));
  const confirm = () => {
    if (!canConfirm || !review || attempt?.operation !== 'delivery_preview') return;
    const request = requestId();
    status.current?.focus();
    setAttempt({ request, operation: 'delivery_confirm', review });
    post({ type: 'ticket_work_items_delivery_change_confirm', page, context, item, tip, request, review: review.id,
      mainline: mergeUndo ? 1 : undefined, exclusive: true });
  };
  const inspect = () => {
    if (result?.status !== 'recorded' || snapshotBusy || inspectionRetired) return;
    const next = { kind: 'result' as const, page, request: snapshotRequestId(), context, generation, commit: result.commit };
    setInspection(next);
    post({ type: 'ticket_work_items_result_open', page: next.page, context: next.context,
      generation: next.generation, commit: next.commit, request: next.request });
  };
  if (inspection) return <WorkItemsSnapshotView key={inspection.request} attempt={inspection} busy={snapshotBusy}
    words={words} nativeReply={snapshotReply} refusals={snapshotRefusals} refusalOverflow={snapshotRefusalOverflow}
    onClose={() => {
      post({ type: 'ticket_work_items_result_close', page: inspection.page, context: inspection.context, result: inspection.request });
      returnToInspect.current = true;
      setInspection(null);
    }} />;
  if (undo) return <WorkItemsReview
    title={result?.status === 'recorded' ? words.workItemsGoalUndone : words.workItemsDeliveryUndoThis}
    back={{ label: words.workItemsChangeClose, run: close, disabled: pending && attempt?.operation === 'delivery_confirm' }}
    primary={ready ? { label: words.workItemsChangeConfirmUndo, run: confirm, disabled: !canConfirm }
      : result?.status === 'recorded' && assistantAvailable && onContinue
        ? { label: words.workItemsDeliveryContinue, run: onContinue, disabled: busy }
        : undefined}>
    <div className="space-y-3 text-sm">
      <p>{words.workItemsChangeUndoScope}</p>
      {openInWindow && <p>{words.workItemsChangeWindowUpdate}</p>}
      <div ref={status} role="status" tabIndex={-1}>
        {pending && <p>{attempt?.operation === 'delivery_confirm' ? words.workItemsChangePreparing : words.workItemsChangeReading}</p>}
        {failed && <ErrorNotice error={failed} words={words} context={context} />}
        {result?.status === 'conflict' && <><p>{words.workItemsChangeConflict}</p><p>{words.workItemsDeliveryReviewLaterWork}</p></>}
        {(failed === '' || result?.status === 'stale' || result?.status === 'limited') &&
          <p>{words.workItemsDeliveryReviewAgain}</p>}
        {result && !['stale', 'limited', 'conflict', 'recorded'].includes(result.status) &&
          <DeliveryResult result={result} words={words} context={context} />}
        {result?.status === 'recorded' && !assistantAvailable && <p>{words.workItemsGoalStopped}</p>}
      </div>
      {recordedCommit && <>
        <Button ref={inspectButton} size="sm" type="button" variant="subtle" disabled={snapshotBusy || !!inspectionRetired} onClick={inspect}>
          {words.workItemsResultInspect}
        </Button>
        {inspectionRetired && <p role="status">{words.workItemsDeliveryReviewAgain}</p>}
      </>}
      {ready && <>
        {targetParent && <label className="flex items-start gap-2">
          <input type="radio" name="undo-parent" value="1" checked={mainline === '1'}
            onChange={() => setMainline('1')}
            onKeyDown={event => { if (event.key === 'Enter') { event.preventDefault(); setMainline('1'); } }} />
          {words.workItemsDeliveryPreviousVersion}
        </label>}
        <label className="flex items-start gap-2">
          <input type="checkbox" checked={exclusive} onChange={event => setExclusive(event.target.checked)}
            onKeyDown={event => { if (event.key === 'Enter') { event.preventDefault(); setExclusive(!exclusive); } }} />
          {words.workItemsChangeExclusive}
        </label>
      </>}
      {review && <details className="text-xs">
        <summary>{words.workItemsTechnicalDetails}</summary>
        <dl>
          <Pin label={words.workItemsHistoryBranch} value={target} />
          <Pin label={words.workItemsHistoryCommit} value={receipt.commit} />
          <Pin label={words.workItemsHistoryPath} value={receipt.path} />
          {review.paths.map(entry => <Pin key={entry.path} label={words.workItemsChangePaths} value={entry.path} />)}
        </dl>
      </details>}
    </div>
  </WorkItemsReview>;
  const previewRestore = () => {
    if (!canPreviewRestore || !version) return;
    status.current?.focus();
    preview({ operation: 'restore', version, path });
  };
  return <WorkItemsReview title={words.workItemsChangeRestore}
    back={{ label: words.workItemsChangeClose, run: close }}
    primary={ready ? { label: words.workItemsChangeConfirmRestore, run: confirm, disabled: !canConfirm }
      : !attempt ? { label: words.workItemsChangePreviewRestore, run: previewRestore, disabled: !canPreviewRestore } : undefined}>
    <div className="space-y-4">
      <div className="space-y-2 text-sm">
        <p>{words.workItemsChangeRestoreScope}</p>
        <p>{words.workItemsChangeRestoreWriteScope}</p>
        {openInWindow && <p role="status">{words.workItemsChangeWindowUpdate}</p>}
        {/* Keep the live region mounted before the first update and through each result. */}
        <div ref={status} tabIndex={-1} role="status" className="space-y-2 focus-visible:outline-2 focus-visible:outline-border-focus">
          {pending && <p>{attempt?.operation === 'delivery_confirm' ? words.workItemsChangePreparing : words.workItemsChangeReading}</p>}
          {ready && <p>{words.workItemsChangeReady}</p>}
          {result && <DeliveryResult result={result} words={words} context={context} />}
          {failed !== null && <><p>{words.workItemsChangeRefused}</p>{failed && <ErrorNotice error={failed} words={words} context={context} />}</>}
        </div>
      </div>
      {recordedCommit && <div className="space-y-1">
        <Button ref={inspectButton} size="sm" variant="subtle" disabled={snapshotBusy || !!inspectionRetired} onClick={inspect}>
          {words.workItemsResultInspect}
        </Button>
        {snapshotBusy && <p role="status" className="text-sm">{words.workItemsResultBusy}</p>}
        {inspectionRetired?.kind === 'stale' && <p role="status" className="text-sm">{words.workItemsResultStale}</p>}
        {inspectionRetired?.kind === 'request_limit' && <p role="status" className="text-sm">{words.workItemsResultRequestLimit}</p>}
        {inspectionRetired?.kind === 'refused' && <>
          <p role="status" className="text-sm">{words.workItemsResultRefused}</p>
          {inspectionRetired.error && <ErrorNotice error={inspectionRetired.error} words={words} role="status" context={context} />}
        </>}
      </div>}
      <details className="text-xs"><summary>{words.workItemsTechnicalDetails}</summary><dl className="space-y-2">
        <Pin label={words.workItemsHistoryBranch} value={target} />
        <Pin label={words.workItemsChangeTip} value={tip} />
        <Pin label={words.workItemsHistoryCommit} value={receipt.commit} />
        <Pin label={words.workItemsHistoryPath} value={receipt.path} />
        {review && <>
          <Pin label={words.workItemsGoalActor} value={review.actor} />
          <Pin label={words.workItemsChangeCheckout} value={review.checkoutRef ?? words.workItemsChangeDetached} />
          <Pin label={words.workItemsChangeCheckoutTip} value={review.checkoutTip} />
          {review.sourceCommit !== null && <Pin label={words.workItemsChangeActualSource} value={review.sourceCommit} />}
        </>}
      </dl></details>
      {!attempt && <div className="space-y-3">
        <label className="block space-y-1 text-sm">
          <span>{words.workItemsChangeVersion}</span>
          <select className={fieldClass} value={version} onChange={event => {
            const value = event.target.value;
            setVersion(value === 'delivery' || value === 'target_parent' ? value : '');
          }}>
            <option value="">{words.workItemsChangeChooseVersion}</option>
            <option value="delivery">{words.workItemsChangeDeliveryVersion}</option>
            <option value="target_parent">{words.workItemsChangeParentVersion}</option>
          </select>
        </label>
        <label className="block space-y-1 text-sm">
          <span>{words.workItemsChangePath}</span>
          <input className={fieldClass} value={path} spellCheck={false} aria-invalid={pathTooLong || undefined}
            aria-describedby={pathTooLong ? pathErrorId : undefined} onChange={event => setPath(event.target.value)} />
        </label>
        <div aria-live="polite" className="text-sm">
          {pathTooLong && <p id={pathErrorId}>{words.workItemsChangePathTooLong}</p>}
        </div>
      </div>}
      {review && <>
        <details className="space-y-2 text-xs">
          <summary>{words.workItemsChangeParents}</summary>
          <ol className="space-y-1">
            {review.parents.map(parent => <li key={parent.number}>
              {words.workItemsChangeParent} {parent.number}: <code className="break-all">{parent.commit}</code>
            </li>)}
          </ol>
        </details>
        <div className="space-y-2 text-xs">
          <h2 className="font-medium">{words.workItemsChangePaths}</h2>
          <ul className="space-y-2">
            {review.paths.map(entry => <li key={entry.path} className="rounded border border-border p-2">
              <p className="break-words">{designNames(review.paths.map(change => change.path)).get(entry.path)}</p>
              <TechnicalDetails text={entry.path} words={words} />
              <details><summary>{words.workItemsTechnicalDetails}</summary><dl className="space-y-1">
                <Pin label={words.workItemsChangeBefore} value={entry.before ? `${entry.before.mode} ${entry.before.object}` : words.workItemsFileAbsent} />
                <Pin label={words.workItemsChangeAfter} value={entry.after ? `${entry.after.mode} ${entry.after.object}` : words.workItemsFileAbsent} />
              </dl></details>
            </li>)}
          </ul>
        </div>
      </>}
      {ready && <>
        <label className="flex items-start gap-2 text-sm">
          <input type="checkbox" className="mt-1" checked={exclusive} onChange={event => setExclusive(event.target.checked)} />
          {words.workItemsChangeExclusive}
        </label>
      </>}
    </div>
  </WorkItemsReview>;
}

function Pin({ label, value }: { label: string; value: string }) {
  return <div><dt className="font-medium">{label}</dt><dd className="break-all whitespace-pre-wrap font-mono">{value}</dd></div>;
}

export function DeliveryResult({ result, words, context }: { result: WorkItemsDeliveryResult; words: Words; context: string }) {
  const message = {
    recorded: words.workItemsChangeRecorded, no_change: words.workItemsChangeNoChange, conflict: words.workItemsChangeConflict,
    stale: words.workItemsChangeStale, limited: words.workItemsChangeLimited, refused: words.workItemsChangeRefused,
    uncertain: words.workItemsChangeUncertain, recorded_needs_recovery: words.workItemsErrorIncomplete,
  }[result.status];
  return <>
    <p>{message}</p>
    {(result.status === 'uncertain' || result.status === 'recorded' || result.status === 'recorded_needs_recovery') && <details>
      <summary>{words.workItemsTechnicalDetails}</summary>
      <dl className="space-y-2 text-xs">
        <Pin label={words.workItemsHistoryBranch} value={result.target} />
        <Pin label={words.workItemsChangeCommit} value={result.commit} />
      </dl>
    </details>}
    {result.status === 'conflict' && <details>
      <summary>{words.workItemsTechnicalDetails}</summary>
      <ul>{result.paths.map(path => <li className="break-all whitespace-pre-wrap font-mono" key={path}>{path}</li>)}</ul>
    </details>}
    {(result.status === 'uncertain' || result.status === 'refused' || result.status === 'recorded_needs_recovery')
      && <ErrorNotice error={result.error} words={words} context={context} />}
    {result.status === 'refused' && result.identity && <GitIdentity context={context} words={words} />}
  </>;
}

// The ask counter resets on WebView reload; review actions never reuse it.
function requestId() {
  return Array.from(crypto.getRandomValues(new Uint32Array(4)), value => value.toString(16).padStart(8, '0')).join('');
}
