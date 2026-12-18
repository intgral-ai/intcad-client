import { useEffect, useRef, useState } from 'react';
import { Button } from '@/ds/components/Button';
import { ask, post } from '../host';
import type { TicketsState, WorkItemDefinitionPin, WorkItemsAcceptanceReview, WorkItemsCameraMotion } from '../host';
import { ErrorNotice } from './ErrorNotice';
import { WorkItemsReview } from './WorkItemsReview';
import { WorkItemsModelPreview } from './WorkItemsModelPreview';
import { RequirementText } from './WorkItemsRequestCard';
import { destinationName, workItemRequestId } from './shared';

type Words = TicketsState['strings'];
export type AcceptanceRequest = { page: string; context: string; item: string; tip: string; request: string };

export function WorkItemsAcceptance({ opening, pin, targetTip, native, words, blocked, onClose, onReopen, onHandBack, onContinue, assistantBound, onDoItMyself }: {
  opening: AcceptanceRequest; pin?: WorkItemDefinitionPin; targetTip?: string | null;
  native: TicketsState['workItemsGoal']; words: Words; blocked: boolean; onClose: () => void;
  /** Ask for the review again, pinned to the goal as the page now shows it. */
  onReopen?: (tip: string) => void;
  onHandBack?: () => void;
  /** With a bound Assistant, one continuation turn asks it to bring in the destination changes. */
  onContinue?: () => void; assistantBound?: boolean;
  /** The explicit manual step that brings the destination's changes into the goal. */
  onDoItMyself?: () => void;
}) {
  const [submitted, setSubmitted] = useState<{ request: string; operation: 'accept_deliver' | 'accept_later' | 'accept_decline' }>();
  const submitting = useRef(false);
  const [refused, setRefused] = useState(false);
  const request = submitted?.request ?? opening.request;
  const reply = native?.request === request && native.context === opening.context
    && native.item === opening.item && native.tip === opening.tip ? native : undefined;
  const result = reply?.status === 'acceptance_result' ? reply.result : undefined;
  // The goal moved before the review opened, and a Refresh has since reread it: the refusal
  // said "Refresh, then try again", so ask once more for the goal as it is now. A refusal for
  // the goal as shown is not asked again.
  const reopen = !submitted && reply?.status === 'failed' && reply.error.refusal === 'checkout_changed'
    && !blocked && pin && pin.tip !== opening.tip ? pin.tip : undefined;
  useEffect(() => {
    if (reopen) onReopen?.(reopen);
  }, [reopen]);
  const close = () => {
    post({ type: 'ticket_work_items_goal_close', ...opening, request });
    onClose();
  };
  if (!submitted && reply?.status === 'acceptance_ready') {
    const review = reply.review;
    const moved = opening.tip !== pin?.tip || (targetTip !== undefined && !!review.destinationTip && targetTip !== review.destinationTip);
    return <AcceptanceChecks key={`${review.id}/${moved}`} review={review} words={words} moved={moved} blocked={blocked}
      onMotion={motion => post({ type: 'ticket_work_items_goal_acceptance_camera', ...opening, review: review.id, motion })}
      onClose={close} onSubmit={(operation, checked, reason) => {
        if (submitting.current) return;
        submitting.current = true;
        const request = workItemRequestId();
        setSubmitted({ request, operation });
        const pin = { ...opening, request, review: review.id };
        if (operation === 'accept_decline') {
          ask({ type: 'ticket_work_items_accept_decline', ...pin, reason }, ok => setRefused(!ok));
        } else {
          ask({ type: operation === 'accept_deliver' ? 'ticket_work_items_accept_deliver' : 'ticket_work_items_accept_later',
            ...pin, checked }, ok => setRefused(!ok));
        }
      }} />;
  }
  const pending = !refused && (!reply || reply.status === 'pending');
  const error = reply?.status === 'failed' ? reply.error : result && 'error' in result ? result.error : undefined;
  const conflict = !submitted && error?.refusal === 'choose_each_file';
  return <WorkItemsReview title={words.workItemsAcceptReview}
    primary={conflict
      ? assistantBound && onContinue ? { label: words.workItemsAcceptAskAssistant, disabled: blocked, run: () => { close(); onContinue(); } }
        : onDoItMyself ? { label: words.workItemsManualUpdate, disabled: blocked, run: () => { close(); onDoItMyself(); } }
        : undefined
      : undefined}
    back={{ label: words.workItemsGoalClose, run: close, disabled: !!submitted && pending }}>
    {pending && <p role="status">{submitted ? words.workItemsGoalConfirming : words.workItemsGoalReading}</p>}
    {conflict ? <p role="status">{words.workItemsAcceptDestinationChanged}</p>
      : error && <ErrorNotice error={error} words={words} context={opening.context} />}
    {!error && (refused || reply?.status === 'stale' || result?.status === 'stale') &&
      <p role="alert">{words.workItemsGoalStale}</p>}
    {result?.status === 'recorded' && <p role="status">{
      submitted?.operation === 'accept_decline' ? (reply?.status === 'acceptance_result' && reply.handed_back
        ? words.workItemsAcceptSent : words.workItemsAcceptStopped)
        : submitted?.operation === 'accept_later' ? words.workItemsAcceptLaterRecorded : words.workItemsGoalDelivered
    }</p>}
  </WorkItemsReview>;
}

function AcceptanceChecks({ review, words, moved, blocked, onClose, onSubmit, onMotion }: {
  review: WorkItemsAcceptanceReview; words: Words; moved: boolean; blocked: boolean; onClose: () => void;
  onSubmit: (operation: 'accept_deliver' | 'accept_later' | 'accept_decline', checked: string[], reason: string) => void;
  onMotion: (motion: WorkItemsCameraMotion) => void;
}) {
  const [checked, setChecked] = useState<string[]>([]);
  const [declining, setDeclining] = useState(false);
  const [reason, setReason] = useState('');
  const manual = review.rows.filter(row => row.manual);
  const measured = review.rows.filter(row => !row.manual);
  const disabled = moved || blocked;
  const canAccept = !disabled && review.canAccept && manual.every(row => checked.includes(row.id));
  const destination = destinationName(words, review.destination ?? { main: review.mainDestination, designName: review.designName });
  const verdicts: Record<string, string> = {
    pass: words.workItemsGoalCheckPass, miss: words.workItemsGoalCheckMiss, waived: words.workItemsGoalCheckWaived,
    uncovered: words.workItemsGoalCheckUncovered, pending: words.workItemsGoalCheckPending,
  };
  return <WorkItemsReview title={review.title}
    back={{ label: words.workItemsGoalClose, run: onClose }}
    decline={!declining ? { label: words.workItemsAcceptDecline, disabled, run: () => setDeclining(true) } : undefined}
    primary={declining ? { label: words.workItemsAcceptReturn, disabled: disabled || !reason.trim(),
      run: () => onSubmit('accept_decline', [], reason.trim()) } : {
      label: words.workItemsAcceptDeliver, disabled: !canAccept, run: () => onSubmit('accept_deliver', checked, ''),
    }}>
    <div className="grid gap-5 sm:grid-cols-2">
      <section className="min-w-0">
        {review.picture ? <WorkItemsModelPreview picture={review.picture} title={review.title} words={words} onMotion={onMotion} />
          : <p>{words.workItemsDecisionNoPicture}</p>}
      </section>
      <div className="min-w-0 space-y-4">
        <section>
          <h2 className="font-medium">{words.workItemsAcceptAppChecks}</h2>
          <ul className="space-y-1">{measured.map(row => <li key={row.id}>
            <bdi>{row.title || words.workItemsGoalCheckUnknown}</bdi> · {verdicts[row.verdict] ?? words.workItemsGoalCheckUnknown}
            {row.measured != null && ` · ${row.measured} ${row.units === 'mm3' ? 'mm³' : row.units ?? ''}`}
            {!!row.extents?.length && ` · ${row.extents.join(' × ')} mm`}
          </li>)}</ul>
        </section>
        <fieldset className="space-y-1" disabled={disabled || declining}>
          <legend className="font-medium">{words.workItemsAcceptManualChecks}</legend>
          {manual.map(row => <div key={row.id} className="space-y-2 border-b border-border pb-2">
            <RequirementText description={row.description} quote={row.sourceQuote} descriptionLabel={words.workItemsDescription} />
            <label className="flex items-start gap-2">
              <input type="checkbox" checked={checked.includes(row.id)} onChange={event => {
                setChecked(event.target.checked ? [...checked, row.id] : checked.filter(id => id !== row.id));
              }} onKeyDown={event => {
                if (event.key === 'Enter') {
                  event.preventDefault();
                  setChecked(checked.includes(row.id) ? checked.filter(id => id !== row.id) : [...checked, row.id]);
                }
              }} />
              <bdi>{row.title}</bdi>
            </label>
          </div>)}
        </fieldset>
        {moved ? <p role="alert">{words.workItemsGoalStale}</p>
          : !review.canAccept && <p role="status">{words.workItemsAcceptBlocked}</p>}
        {declining ? <label className="block">{words.workItemsAcceptReason}
          <textarea autoFocus value={reason} onChange={event => setReason(event.target.value)} maxLength={1000}
            className="block w-full rounded border border-border bg-background p-2" />
        </label> : <>
          <p>{words.workItemsAcceptUpdate.replace('{design}', destination)}</p>
          <details className="text-sm">
            <summary className="w-fit cursor-pointer" aria-label={words.workItemsAcceptMenu}>⋯</summary>
            <Button type="button" size="sm" variant="ghost" disabled={!canAccept}
              onClick={() => onSubmit('accept_later', checked, '')}>{words.workItemsAcceptLater}</Button>
          </details>
        </>}
      </div>
    </div>
  </WorkItemsReview>;
}
