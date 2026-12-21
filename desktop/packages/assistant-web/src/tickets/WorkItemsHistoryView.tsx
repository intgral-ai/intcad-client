import { ChevronLeft, RefreshCw } from 'lucide-react';
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Button } from '@/ds/components/Button';
import { ask, post, ticketAnswer } from '../host';
import type { TicketRequest, TicketsState, WorkItemDefinitionPin, WorkItemsDelivered, WorkItemsHistoryReceipt, WorkItemsSnapshot } from '../host';
import { DeliveryResult, WorkItemsDeliveryChangeView } from './WorkItemsDeliveryChangeView';
import { snapshotRequestId, WorkItemsSnapshotView } from './WorkItemsSnapshotView';
import { CheckoutNote } from './parts';
import type { SnapshotAttempt } from './WorkItemsSnapshotView';
import { TechnicalDetails, useActorName } from './ErrorNotice';
import { WorkItemsReview } from './WorkItemsReview';
import { fill } from './shared';

type Words = TicketsState['strings'];
export type DeliveryOpening = { delivery: WorkItemsDelivered; operation: 'snapshot' | 'undo' };
type Picker = { status: 'starting'; request: TicketRequest | null } | { status: 'accepted' | 'unavailable' };
type Scan = { status: 'starting'; request: TicketRequest; previous?: string }
  | { status: 'accepted'; generation: string }
  | { status: 'unavailable' };

export function WorkItemsHistoryView({ view, item, busy, words, answers, page, reviewBusy, signedIn, nativeReply, nativeHold,
  snapshotReply, snapshotRefusals, snapshotRefusalOverflow, snapshotBusy, onClose, accessNotices, opening, assistantAvailable, onContinue,
  manual, restoreOnly }: {
  view: WorkItemsSnapshot; item: string; busy: boolean; words: Words; answers: TicketsState['answered']; onClose: () => void;
  page: TicketsState['workItemsGoalPage']; reviewBusy: boolean; signedIn: boolean;
  nativeReply: TicketsState['workItemsDeliveryChange']; nativeHold: TicketsState['workItemsDeliveryHold'];
  snapshotReply: TicketsState['workItemsSnapshot']; snapshotRefusals: TicketsState['workItemsSnapshotRefusals'];
  snapshotRefusalOverflow: boolean; snapshotBusy: boolean;
  accessNotices?: React.ReactNode;
  opening?: DeliveryOpening;
  assistantAvailable?: boolean;
  onContinue?: () => void;
  manual?: boolean;
  restoreOnly?: boolean;
}) {
  const { context } = view;
  const heading = useRef<HTMLHeadingElement>(null);
  const started = useRef(false);
  const [picker, setPicker] = useState<Picker>({ status: 'starting', request: null });
  const [selected, setSelected] = useState<WorkItemDefinitionPin | null>(null);
  const [scan, setScan] = useState<Scan | null>(null);
  const [review, setReview] = useState<{
    operation: 'undo' | 'restore'; receipt: WorkItemsHistoryReceipt; page: string; generation: string;
  } | null>(null);
  const [snapshot, setSnapshot] = useState<SnapshotAttempt | null>(null);
  const [pinExpired, setPinExpired] = useState(false);
  const markPinExpired = useCallback(() => setPinExpired(true), []);
  const returnFromReview = useRef(false);
  const reviewButtons = useRef(new Map<string, HTMLButtonElement>());
  const triggerKey = useRef('');
  const snapshotButtons = useRef(new Map<string, HTMLButtonElement>());
  const snapshotFocus = useRef<string | null>(null);
  const loadTargets = useCallback(() => {
    setPicker({ status: 'starting', request: ask({ type: 'ticket_work_items_history_targets', context, item }) });
    setSelected(opening ? { reference: opening.delivery.target, tip: opening.delivery.tip } : null);
    setScan(null);
    setPinExpired(false);
  }, [context, item, opening]);
  useEffect(() => {
    heading.current?.focus();
    if (!started.current) {
      started.current = true;
      loadTargets();
    }
  }, [loadTargets]);

  const pickerSnapshot = view.detail?.id === item ? view.detail.historyTargets : null;
  const result = view.history;
  // Do not time out and unlock on missing IPC. The native worker owns its
  // lifetime. A closed view can drop these request numbers without retrying.
  useEffect(() => {
    if (picker.status === 'starting' && picker.request !== null) {
      const answer = ticketAnswer(answers, picker.request);
      if (answer) setPicker({ status: answer.ok && pickerSnapshot && pickerSnapshot.status !== 'idle' ? 'accepted' : 'unavailable' });
    } else if (picker.status === 'accepted' && pickerSnapshot?.status === 'idle') {
      setPicker({ status: 'unavailable' });
      setSelected(null);
      setScan(null);
    }
  }, [answers, picker, pickerSnapshot]);
  useEffect(() => {
    if (scan?.status !== 'starting') return;
    const answer = ticketAnswer(answers, scan.request);
    if (!answer) return;
    // Acknowledgement may already carry a terminal result. Bind to the
    // generation in that snapshot, not just a ref/tip we may have read before.
    setScan(answer.ok && result?.context === context && result.item === item && result.generation !== scan.previous
      && result.target === selected?.reference && result.tip === selected.tip
      ? { status: 'accepted', generation: result.generation } : { status: 'unavailable' });
  }, [answers, context, item, result, scan, selected]);

  const targets = picker.status === 'accepted' ? pickerSnapshot : null;
  const branches = targets?.status === 'ready' ? targets.branches : null;
  const pin = branches?.find(branch => branch.reference === selected?.reference && branch.tip === selected.tip);
  const history = pin && scan?.status === 'accepted' && result?.generation === scan.generation
    && result.context === context && result.item === item && result.target === pin.reference && result.tip === pin.tip ? result : null;
  // A recorded change is a finished read-only outcome. Keep it (and the
  // resulting-version entry) visible if the account signs out afterwards.
  const recordedTerminal = nativeReply?.status === 'delivery_result' && nativeReply.result.status === 'recorded'
    && nativeReply.context === context && nativeReply.item === item && nativeReply.tip === pin?.tip;
  const active = page && history?.status === 'receipts' && review?.page === page
    && review.generation === history.generation && (signedIn || recordedTerminal) ? review : null;
  const activeSnapshot = page && history?.status === 'receipts' && snapshot?.page === page
    && snapshot.generation === history.generation && !pinExpired
    && history.receipts.some(receipt => receipt.commit === snapshot.commit && receipt.path === snapshot.receiptPath) ? snapshot : null;
  useLayoutEffect(() => {
    if (snapshot && !activeSnapshot) setSnapshot(null);
    if (!activeSnapshot && snapshotFocus.current) {
      const trigger = snapshotButtons.current.get(snapshotFocus.current);
      const focused = document.activeElement;
      // Restore the entry, or the history heading while a closed worker still
      // owns the slot. Never steal focus once the person has moved elsewhere.
      if (focused === document.body || focused === heading.current) {
        if (trigger && !trigger.disabled) trigger.focus();
        else heading.current?.focus();
      }
      if (!snapshotBusy) snapshotFocus.current = null;
    }
  }, [snapshot, activeSnapshot, snapshotBusy]);
  useLayoutEffect(() => {
    if (review && !active) {
      returnFromReview.current = true;
      setReview(null);
    }
    if (!active && returnFromReview.current) {
      const trigger = reviewButtons.current.get(triggerKey.current);
      if (trigger && !trigger.disabled) trigger.focus();
      else heading.current?.focus();
      returnFromReview.current = false;
    }
  }, [active, review]);
  const start = useCallback(() => {
    if (!pin || busy || reviewBusy || snapshotBusy || pinExpired || scan?.status === 'starting'
      || history?.status === 'pending' || history?.status === 'stale') return;
    setScan({ status: 'starting', previous: result?.generation,
      request: ask({ type: 'ticket_work_items_history_read', context, item, target: pin.reference, tip: pin.tip }) });
  }, [pin, busy, reviewBusy, snapshotBusy, pinExpired, scan, history, result?.generation, context, item]);
  const pendingTargets = picker.status === 'starting' || targets?.status === 'pending';
  const pendingScan = scan?.status === 'starting' || history?.status === 'pending';
  const locked = busy || reviewBusy || snapshotBusy || pendingTargets || pendingScan;
  const hold = nativeHold && nativeHold.target === pin?.reference ? nativeHold : null;
  const directReceipt = opening && history?.status === 'receipts'
    ? history.receipts.find(receipt => receipt.commit === opening.delivery.commit && receipt.path === opening.delivery.path)
    : null;
  const opened = useRef(false);
  useEffect(() => {
    if (!opening || opened.current || locked || !pin || pinExpired) return;
    if (!scan) {
      start();
      return;
    }
    if (!directReceipt || !page || history?.status !== 'receipts') return;
    if (opening.operation === 'snapshot') {
      const attempt = { kind: 'snapshot' as const, page, context, item, generation: history.generation,
        commit: directReceipt.commit, receiptPath: directReceipt.path, request: snapshotRequestId() };
      setSnapshot(attempt);
      post({ type: 'ticket_work_items_snapshot_open', ...attempt });
    } else if (signedIn && !hold && !directReceipt.undone) {
      setReview({ operation: 'undo', receipt: directReceipt, page, generation: history.generation });
    }
    opened.current = true;
  }, [opening, locked, pin, pinExpired, scan, start, directReceipt, page, history, context, item, signedIn, hold]);
  const pickerMessage = pendingTargets ? words.workItemsHistoryTargetsPending
    : picker.status === 'unavailable' || !targets || targets.status === 'idle' || targets.status === 'unavailable' ? words.workItemsHistoryTargetsUnavailable
    : targets.status === 'limited' ? words.workItemsHistoryTargetsLimited
    : targets.status === 'empty' ? words.workItemsHistoryTargetsEmpty : null;
  const historyMessage = pendingScan ? words.workItemsHistoryPending
    : scan?.status === 'unavailable' || history?.status === 'incomplete' ? words.workItemsHistoryIncomplete
    : history?.status === 'stale' ? words.workItemsHistoryStale
    : history?.status === 'limited' ? words.workItemsHistoryLimited
    : history?.status === 'empty' ? words.workItemsHistoryEmpty : null;
  const historyTitle = restoreOnly ? words.workItemsChangeRestore : words.workItemsHistoryOpen;
  const historyBody = <div className="space-y-4">
        <p className="text-sm text-muted-foreground">{words.workItemsHistoryScope}</p>
        <div className="space-y-2 rounded-md border border-border p-3">
          {branches && <>
            <label htmlFor="work-item-history-branch" className="block text-xs font-medium">{words.workItemsHistoryBranch}</label>
            <select id="work-item-history-branch" value={pin?.reference ?? ''} disabled={locked || pinExpired || history?.status === 'stale'}
              className="w-full rounded border border-border bg-background px-2 py-1 text-sm focus-visible:outline-2 focus-visible:outline-border-focus"
              onChange={event => {
                setSelected(branches.find(branch => branch.reference === event.target.value) ?? null);
                setScan(null);
              }}>
              <option value="">{words.workItemsHistoryChoose}</option>
              {branches.map((branch, index) => <option value={branch.reference} key={branch.reference}>{branch.reference === 'refs/heads/main'
                ? words.workItemsAcceptMain : fill(words.workItemsManualOtherNumber, { number: String(index + 1) })}</option>)}
            </select>
            {pin && <TechnicalDetails words={words} text={`${pin.reference}\n${pin.tip}`} />}
          </>}
          <div className="flex flex-wrap gap-2">
            <Button size="sm" variant="ghost" icon={<RefreshCw />} disabled={locked} onClick={loadTargets}>{words.workItemsHistoryReload}</Button>
            {!manual && branches && <Button size="sm" variant="ghost" disabled={!pin || locked || pinExpired || history?.status === 'stale'} onClick={start}>
              {words.workItemsHistoryInspect}
            </Button>}
          </div>
        </div>
        <div role="status" className="text-sm">
          {pickerMessage && <p>{pickerMessage}</p>}
          {historyMessage && <p>{historyMessage}</p>}
          {pinExpired && !historyMessage && <p>{words.workItemsHistoryStale}</p>}
          {hold && <DeliveryResult words={words} context={context} result={{ ...hold, status: 'uncertain' }} />}
        </div>
        {history?.status === 'receipts' && <ul className="space-y-2">
          {history.receipts.map(receipt => <Receipt key={`${receipt.commit}/${receipt.path}`} receipt={receipt} words={words}>
            {page && <div className="flex flex-wrap gap-2">
              {!restoreOnly && <Button size="sm" variant="ghost" disabled={locked || pinExpired} ref={element => {
                const key = `${receipt.commit}/${receipt.path}`;
                if (element instanceof HTMLButtonElement) snapshotButtons.current.set(key, element);
                else snapshotButtons.current.delete(key);
              }} onClick={() => {
                const attempt = { kind: 'snapshot' as const, page, context, item, generation: history.generation, commit: receipt.commit,
                  receiptPath: receipt.path, request: snapshotRequestId() };
                snapshotFocus.current = `${receipt.commit}/${receipt.path}`;
                setSnapshot(attempt);
                post({ type: 'ticket_work_items_snapshot_open', page, context, item,
                  generation: attempt.generation, commit: attempt.commit, receiptPath: attempt.receiptPath, request: attempt.request });
              }}>{words.workItemsSnapshotOpen}</Button>}
              {signedIn && (['undo', 'restore'] as const).filter(operation => !restoreOnly || operation === 'restore').map(operation => {
                const key = `${receipt.commit}/${receipt.path}/${operation}`;
                return <Button key={operation} size="sm" variant="ghost"
                  ref={element => {
                    if (element instanceof HTMLButtonElement) reviewButtons.current.set(key, element);
                    else reviewButtons.current.delete(key);
                  }}
                  disabled={locked || pinExpired || !!hold || (operation === 'undo' && receipt.undone)}
                  onClick={() => {
                    triggerKey.current = key;
                    setReview({ operation, receipt, page, generation: history.generation });
                  }}>
                  {operation === 'undo' ? words.workItemsChangeUndo : words.workItemsChangeRestore}
                </Button>;
              })}
            </div>}
          </Receipt>)}
        </ul>}
  </div>;
  return (
    <div className="flex h-dvh min-w-0 flex-col overflow-hidden bg-background text-foreground">
      {accessNotices}
      {!manual && !activeSnapshot && !(opening && active) && <header className="flex h-12 shrink-0 items-center border-b border-border px-3">
        <Button size="sm" variant="ghost" icon={<ChevronLeft />} onClick={onClose}>{words.workItemsHistoryClose}</Button>
      </header>}
      {!manual && !activeSnapshot && !opening && <div className="px-4 pt-3"><CheckoutNote checkout={view.checkout} words={words} pending={view.checkoutPending} error={view.checkoutError} context={context} /></div>}
      {activeSnapshot ? <WorkItemsSnapshotView key={activeSnapshot.request} attempt={activeSnapshot}
        deliveredDesignPath={opening ? opening.delivery.designPath ?? null : undefined}
        busy={snapshotBusy} words={words} nativeReply={snapshotReply} refusals={snapshotRefusals}
        refusalOverflow={snapshotRefusalOverflow} onClose={() => {
          post({ type: 'ticket_work_items_snapshot_close', page: activeSnapshot.page, context, snapshot: activeSnapshot.request });
          setSnapshot(null);
          if (opening) onClose();
        }} /> : active && pin ? <WorkItemsDeliveryChangeView context={context} page={active.page} item={item}
        target={pin.reference} tip={pin.tip} generation={active.generation} receipt={active.receipt} operation={active.operation}
        assistantAvailable={assistantAvailable} onContinue={onContinue}
        openInWindow={view.checkout?.branch === pin.reference}
        busy={reviewBusy} words={words} nativeReply={nativeReply} onPinExpired={markPinExpired}
        snapshotReply={snapshotReply} snapshotRefusals={snapshotRefusals}
        snapshotRefusalOverflow={snapshotRefusalOverflow} snapshotBusy={snapshotBusy} onClose={() => {
          returnFromReview.current = true;
          setReview(null);
          if (opening) onClose();
        }} /> : opening ? <section className="min-h-0 flex-1 space-y-4 overflow-y-auto px-4 py-4">
          {hold && opening.operation === 'undo' ? <DeliveryResult words={words} context={context}
            result={{ ...hold, status: 'uncertain' }} /> : <p role="status">
            {locked || (pin && !scan) ? words.workItemsHistoryPending : words.workItemsDeliveryReviewAgain}
          </p>}
        </section> : manual ? <WorkItemsReview title={historyTitle}
          back={{ label: words.workItemsManualBack, run: onClose }}
          primary={{ label: words.workItemsHistoryInspect, run: start, disabled: !pin || locked || pinExpired || history?.status === 'stale' }}>
          {historyBody}
        </WorkItemsReview> : <section className="min-h-0 flex-1 space-y-4 overflow-y-auto px-4 py-4" aria-labelledby="work-item-history">
        <h1 id="work-item-history" ref={heading} tabIndex={-1} className="text-lg font-semibold focus-visible:outline-2 focus-visible:outline-border-focus">
          {historyTitle}
        </h1>
        {historyBody}
      </section>}
    </div>
  );
}

function Receipt({ receipt, words, children }: { receipt: WorkItemsHistoryReceipt; words: Words; children: React.ReactNode }) {
  const actorName = useActorName();
  // An undone delivery's row names who undid it and when, never the original delivery's person.
  const at = receipt.undone ? receipt.undoneAt : receipt.recordedAt;
  const date = at ? new Date(at) : null;
  const when = date && Number.isFinite(date.valueOf())
    ? new Intl.DateTimeFormat(document.documentElement.lang || undefined, { dateStyle: 'medium', timeStyle: 'short' }).format(date) : null;
  const who = receipt.undone
    ? (receipt.undoneActor ? actorName(receipt.undoneActor, words) : words.workItemsActorNotRecorded)
    : actorName(receipt.actor, words);
  const fields = [
    [words.workItemsHistoryCommit, receipt.commit],
    [words.workItemsHistoryPath, receipt.path],
    [words.workItemsHistoryActor, receipt.actor],
    ...(receipt.undoneActor ? [[words.workItemsGoalActor, receipt.undoneActor]] : []),
    [words.workItemsHistoryTarget, receipt.target],
    [words.workItemsHistorySource, receipt.source],
    [words.workItemsHistoryCandidate, receipt.candidate],
    ...(receipt.decision !== null ? [[words.workItemsHistoryDecision, receipt.decision]] : []),
  ];
  return (
    <li className="space-y-2 rounded-lg border border-border bg-card p-3 text-xs">
      <p className="text-sm"><bdi>{who}</bdi> · {when && `${when} · `}
        {receipt.undone ? words.workItemsHistoryUndone : words.workItemsGoalDelivered}</p>
      <TechnicalDetails words={words} text={fields.map(([label, value]) => `${label}: ${value}`).join('\n')} />
      <p>{receipt.present ? words.workItemsHistoryPresent : words.workItemsHistoryAbsent}</p>
      <p>{receipt.undone ? words.workItemsHistoryUndone : words.workItemsHistoryNotUndone}</p>
      {children}
    </li>
  );
}
