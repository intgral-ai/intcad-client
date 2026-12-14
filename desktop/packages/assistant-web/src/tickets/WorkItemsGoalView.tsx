import { useLayoutEffect, useRef, useState } from 'react';
import { Button } from '@/ds/components/Button';
import { post } from '../host';
import { GitIdentity } from './GitIdentity';
import type {
  TicketsState, WorkItemDefinitionPin, WorkItemsError, WorkItemsGoalCheck, WorkItemsGoalClosure, WorkItemsGoalReceipt,
  WorkItemsGoalReview, WorkItemsGoalUncertain,
} from '../host';
import { ErrorNotice } from './ErrorNotice';

type Words = TicketsState['strings'];
type Sheet = {
  request: string; tip: string; operation: 'review' | 'confirm' | 'history'; review?: WorkItemsGoalReview;
};

function requestId() {
  // Unlike the generic ask sequence, this never starts over on WebView reload.
  return Array.from(crypto.getRandomValues(new Uint32Array(4)), n => n.toString(16).padStart(8, '0')).join('');
}

export function WorkItemsGoalView({ page, context, item, pin, words, signedIn, showEntry, blocked, busy, nativeReply, nativeUncertain, setActive, focusDetail }: {
  page: string; context: string; item: string; pin?: WorkItemDefinitionPin; words: Words;
  signedIn: boolean; showEntry: boolean; blocked: boolean; busy: boolean; nativeReply: TicketsState['workItemsGoal'];
  nativeUncertain: TicketsState['workItemsGoalUncertain']; setActive: (active: boolean) => void; focusDetail: () => void;
}) {
  const [sheet, setSheet] = useState<Sheet | null>(null);
  const [localUncertain, setLocalUncertain] = useState<WorkItemsGoalUncertain | null>(null);
  const [staleRequest, setStaleRequest] = useState<string | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const reviewButton = useRef<HTMLButtonElement>(null);
  const historyButton = useRef<HTMLButtonElement>(null);
  const focusBack = useRef<'review' | 'history' | null>(null);
  const focusResult = useRef<HTMLDivElement>(null);
  const reply = sheet && nativeReply?.request === sheet.request && nativeReply.context === context
    && nativeReply.item === item && nativeReply.tip === sheet.tip && nativeReply.operation === sheet.operation ? nativeReply : null;
  const publication = reply?.status === 'publication' ? reply.publication : null;
  const uncertain = nativeUncertain ?? localUncertain;
  const history = sheet?.operation === 'history';
  const shown = sheet !== null && (history || signedIn);
  const storedReview = reply?.status === 'ready' ? reply.review : sheet?.review;
  const review = storedReview?.context === context && storedReview.item === item
    && storedReview.tip === sheet?.tip && storedReview.reference === `refs/heads/task/${item}` ? storedReview : undefined;
  const pending = shown && (!reply || reply.status === 'pending');
  // A missing pin is a read that did not land, never a changed version.
  const pinChanged = shown && !publication && !pending && !!pin && sheet.tip !== pin.tip;
  const stale = publication?.status === 'stale' || reply?.status === 'stale'
    || (reply?.status === 'ready' && reply.stale) || pinChanged || (shown && sheet.request === staleRequest);

  useLayoutEffect(() => {
    if (pinChanged) setStaleRequest(sheet.request);
  }, [pinChanged, sheet]);
  useLayoutEffect(() => {
    if (publication?.status === 'uncertain') setLocalUncertain(publication);
  }, [publication]);
  useLayoutEffect(() => {
    if (!signedIn && sheet && !history) {
      post({ type: 'ticket_work_items_goal_close', page, context, item, request: sheet.request, tip: sheet.tip });
      setSheet(null);
      setActive(false);
    }
  }, [signedIn, sheet, history, page, context, item, setActive]);
  useLayoutEffect(() => {
    if (shown) heading.current?.focus();
    else if (focusBack.current) {
      const trigger = focusBack.current === 'review' ? reviewButton.current : historyButton.current;
      if (trigger && trigger.getAttribute('aria-disabled') !== 'true') trigger.focus();
      else focusDetail();
      focusBack.current = null;
    }
  }, [shown, focusDetail]);
  const terminal = reply && reply.status !== 'pending';
  useLayoutEffect(() => {
    if (shown && terminal) focusResult.current?.focus();
  }, [shown, terminal]);

  const start = (operation: 'review' | 'history') => {
    if (!pin || busy || blocked || sheet || (operation === 'review' && (!signedIn || uncertain))) return;
    const request = requestId();
    setSheet({ request, tip: pin.tip, operation });
    setActive(true);
    post({ type: operation === 'review' ? 'ticket_work_items_goal_review' : 'ticket_work_items_goal_history',
      page, context, item, request, tip: pin.tip });
  };
  const mayConfirm = !!(reply?.status === 'ready' && review?.canConfirm && review.check?.result === 'pass'
    && signedIn && !uncertain && !stale && !busy && !blocked);
  const confirm = () => {
    if (!mayConfirm || !review) return;
    const request = requestId();
    setSheet({ request, tip: review.tip, operation: 'confirm', review });
    post({ type: 'ticket_work_items_goal_confirm', page, context, item, request, tip: review.tip, tree: review.tree, review: review.id });
  };
  const retrySheet = () => {
    if (!sheet || sheet.operation === 'confirm') return;
    const request = requestId();
    setSheet({ request, tip: sheet.tip, operation: sheet.operation });
    setActive(true);
    post({ type: sheet.operation === 'review' ? 'ticket_work_items_goal_review' : 'ticket_work_items_goal_history',
      page, context, item, request, tip: sheet.tip });
  };
  const close = () => {
    if (!sheet) return;
    post({ type: 'ticket_work_items_goal_close', page, context, item, request: sheet.request, tip: sheet.tip });
    focusBack.current = history ? 'history' : 'review';
    setSheet(null);
    setActive(false);
  };

  if (!shown && !showEntry && !uncertain) return null;
  if (!shown) return <div className="space-y-2">
    <div className="flex flex-wrap gap-1">
      {signedIn && <Button ref={reviewButton} size="sm" variant="ghost" aria-disabled={!pin || blocked || busy || !!uncertain}
        onClick={() => start('review')}>{words.workItemsGoalReview}</Button>}
      <Button ref={historyButton} size="sm" variant="ghost" aria-disabled={!pin || blocked || busy}
        onClick={() => start('history')}>{words.workItemsGoalHistory}</Button>
    </div>
    {uncertain && <Uncertain value={uncertain} words={words} context={context} />}
  </div>;

  const title = history ? words.workItemsGoalHistoryHeading : words.workItemsGoalHeading;
  return <section aria-label={title} className="space-y-3 rounded-md border border-border p-3 text-sm">
    <h2 ref={heading} tabIndex={-1} className="font-semibold">{title}</h2>
    <p>{history ? words.workItemsGoalScope : words.workItemsGoalProcedure}</p>
    <div ref={focusResult} tabIndex={-1} className="space-y-2">
      {pending && <p role="status">{history ? words.workItemsGoalHistoryReading
        : sheet.operation === 'confirm' ? words.workItemsGoalConfirming : words.workItemsGoalReading}</p>}
      {stale && <div role="alert">
        <p>{history ? words.workItemsGoalHistoryStale : words.workItemsGoalStale}</p>
        {pin && pin.tip !== sheet.tip && <Technical words={words}>
          <Facts entries={[[words.workItemsGoalCurrentTip, pin.tip]]} />
        </Technical>}
      </div>}
      {reply?.status === 'failed' && <Diagnostic words={words} context={context} error={reply.error} history={history}
        retry={sheet && sheet.operation !== 'confirm' ? { run: retrySheet } : null} />}
      {publication?.status === 'refused' && <div className="space-y-2">
        <Diagnostic words={words} context={context} error={publication.error} retry={null} />
        {publication.identity && <GitIdentity context={context} words={words} />}
      </div>}
      {!history && uncertain && <Uncertain value={uncertain} words={words} context={context} />}
      {publication?.status === 'recorded' && <div role="status">
        <p>{words.workItemsGoalRecorded}</p>
        <Receipt value={publication.receipt} words={words} />
        <p>{words.workItemsGoalRefresh}</p>
      </div>}
      {review && <>
        <p role="status">{review.check?.result === 'pass' ? words.workItemsGoalPass
          : review.check?.result === 'miss' ? words.workItemsGoalMiss : words.workItemsGoalUncovered}</p>
        <Technical words={words}>
          <Facts entries={[[words.workItemsGoalReference, review.reference], [words.workItemsGoalTip, review.tip],
            [words.workItemsGoalTree, review.tree], [words.workItemsGoalActor, review.actor]]} />
          {!!review.reasons.length && <ul className="list-disc pl-4">{review.reasons.map((value, i) => <li key={i}>{value}</li>)}</ul>}
        </Technical>
        {review.check && <Evidence check={review.check} max={review.maxMm3} words={words} />}
      </>}
      {history && <>
        <Technical words={words}>
          <Facts entries={[[words.workItemsGoalReference, `refs/heads/task/${item}`], [words.workItemsGoalTip, sheet.tip]]} />
        </Technical>
        {!stale && reply?.status === 'history' && (reply.closures.length
          ? <ul className="space-y-2">{reply.closures.map(closure => <Closure key={`${closure.commit}/${closure.closurePath}`} closure={closure} words={words} />)}</ul>
          : <p role="status">{words.workItemsGoalHistoryEmpty}</p>)}
      </>}
    </div>
    <div className="flex flex-wrap gap-2">
      {review && <Button size="sm" variant="primary" aria-disabled={!mayConfirm} onClick={confirm}>{words.workItemsGoalConfirm}</Button>}
      <Button size="sm" variant="ghost" onClick={close}>{history ? words.workItemsGoalHistoryClose : words.workItemsGoalClose}</Button>
    </div>
  </section>;
}

function Technical({ words, children }: { words: Words; children: React.ReactNode }) {
  const details = useRef<HTMLDetailsElement>(null);
  return <details ref={details} className="space-y-1 text-xs">
    <summary className="cursor-pointer">{words.workItemsTechnicalDetails}</summary>
    {children}
    <button type="button" className="mt-1 underline underline-offset-2"
      onClick={() => post({ type: 'copy', text: details.current?.innerText ?? '' })}>
      {words.workItemsTechnicalCopy}
    </button>
  </details>;
}

function Facts({ entries }: { entries: [string, string | number][] }) {
  return <dl className="space-y-1 text-xs">{entries.map(([label, value]) => <div key={label}>
    <dt className="font-medium text-muted-foreground">{label}</dt><dd className="break-all font-mono">{value}</dd>
  </div>)}</dl>;
}

function Evidence({ check, max, words }: { check: WorkItemsGoalCheck; max: number | null; words: Words }) {
  return <>
    {check.measured != null && <p>{words.workItemsGoalMeasured}: {check.measured} mm³</p>}
    {max != null && <p>{words.workItemsGoalMaximum}: {max} mm³</p>}
    <Technical words={words}>
      <Facts entries={[
        [words.workItemsGoalMethod, check.inputs.method], [words.workItemsGoalVersion, check.inputs.version],
        [words.workItemsGoalUnits, check.inputs.units], [words.workItemsGoalSelection, JSON.stringify(check.inputs.selection)],
      ]} />
      {check.inputs.paths.map(pin => <Facts key={pin.path} entries={[[words.workItemsGoalModel, pin.path], [words.workItemsGoalBlob, pin.blob]]} />)}
      {check.inputs.requirements.map(pin => <Facts key={pin.id} entries={[[words.workItemsGoalRequirement, pin.id], [words.workItemsGoalBlob, pin.blob]]} />)}
      {!!check.uncovered.length && <ul className="list-disc pl-4">{check.uncovered.map((value, i) => <li key={i}>{value}</li>)}</ul>}
    </Technical>
  </>;
}

function Receipt({ value, words }: { value: WorkItemsGoalReceipt; words: Words }) {
  return <Technical words={words}><Facts entries={[[words.workItemsGoalReference, value.reference], [words.workItemsGoalCommit, value.commit],
    [words.workItemsGoalCheckPath, value.checkPath], [words.workItemsGoalClosurePath, value.closurePath]]} /></Technical>;
}

function Diagnostic({ words, context, error, history, retry }: { words: Words; context: string; error: WorkItemsError; history?: boolean; retry?: { run: () => void } | null }) {
  return <div role="alert">
    <p>{history ? words.workItemsGoalHistoryFailed : words.workItemsGoalRefused}</p>
    <ErrorNotice error={error} words={words} context={context} retry={retry} />
  </div>;
}

function Uncertain({ value, words, context }: { value: WorkItemsGoalUncertain; words: Words; context: string }) {
  return <div role="alert" className="space-y-1 text-sm">
    <p>{words.workItemsGoalUncertain}</p>
    <Receipt value={value.receipt} words={words} />
    <ErrorNotice error={value.error} words={words} context={context} />
  </div>;
}

function Closure({ closure, words }: { closure: WorkItemsGoalClosure; words: Words }) {
  return <li className="space-y-2 border-t border-border pt-2">
    <Technical words={words}><Facts entries={[[words.workItemsGoalCommit, closure.commit], [words.workItemsGoalTip, closure.candidate],
      [words.workItemsGoalTree, closure.tree], [words.workItemsGoalActorUnverified, closure.actor],
      [words.workItemsGoalCheckPath, closure.checkPath], [words.workItemsGoalClosurePath, closure.closurePath]]} /></Technical>
    <p>{closure.present ? words.workItemsGoalPresent : words.workItemsGoalAbsent}</p>
    <p>{closure.applicable ? words.workItemsGoalApplicable : words.workItemsGoalNotApplicable}</p>
    <p>{words.workItemsGoalHistoricalCheck}</p>
    <Evidence check={closure.check} max={closure.maxMm3} words={words} />
  </li>;
}
