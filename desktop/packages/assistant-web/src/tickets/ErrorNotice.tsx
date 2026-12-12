import { useId, useState } from 'react';
import { post } from '../host';
import type { TicketsState, WorkItemsError } from '../host';

const actionButton = (action: WorkItemsError['action'], words: TicketsState['strings'], context?: string) => {
  switch (action) {
    case 'recover': return { label: words.workItemsRecordInspect, message: { type: 'ticket_work_items_recovery_run', context } };
    case 'retry': return { label: words.workItemsRecordRetry, message: { type: 'ticket_work_items_record_retry', context } };
    case 'refresh': return { label: words.workItemsRefresh, message: { type: 'ticket_work_items_refresh', context } };
    case 'record_now': return { label: words.workItemsRecordNow, message: { type: 'ticket_work_items_record_now', context } };
    case 'sign_in': return { label: words.workItemsRecordSignIn, message: { type: 'ticket_work_items_sign_in' } };
    case 'identity': return { label: words.workItemsRecordIdentity, message: { type: 'ticket_work_items_identity', context } };
    case 'none': return null;
  }
};

/** One Work Items failure, as a person reads it: the plain sentence, one action that matches its
 * next step, and the original technical text behind a collapsed disclosure. */
export function ErrorNotice({ error, words, role = 'alert', context }: {
  error: WorkItemsError;
  words: TicketsState['strings'];
  role?: 'alert' | 'status';
  context?: string;
}) {
  const [open, setOpen] = useState(false);
  const details = useId();
  const action = actionButton(error.action, words, context);
  return (
    <div className="w-full break-words text-xs">
      <div role={role}>
        <p>{error.summary}</p>
        {error.next && <p className="mt-0.5 text-muted-foreground">{error.next}</p>}
        {action && <button
          type="button"
          onClick={() => post(action.message)}
          className="mt-1 inline-flex items-center rounded border border-border px-2 py-0.5 text-start"
        >
          {action.label}
        </button>}
      </div>
      <button
        type="button"
        aria-expanded={open}
        aria-controls={details}
        onClick={() => setOpen(value => !value)}
        className="mt-1 inline-flex items-center gap-1 text-start underline underline-offset-2"
      >
        {words.workItemsTechnicalDetails}
      </button>
      {open && (
        <div id={details} data-error-details className="mt-1">
          <pre dir="auto" tabIndex={0} className="max-h-48 overflow-auto whitespace-pre-wrap break-all rounded border border-border bg-muted p-2 font-mono text-[11px]">{error.details}</pre>
          <button
            type="button"
            onClick={() => post({ type: 'copy', text: error.details })}
            className="mt-1 inline-flex text-start underline underline-offset-2"
          >
            {words.workItemsTechnicalCopy}
          </button>
        </div>
      )}
    </div>
  );
}

/** A legacy Tickets surface error. These are action results, not Work Items writes, so the notice
 * says the action was not completed and offers Refresh; reads use the read-only wording. */
export function LegacyErrorNotice({ text, words, context, kind = 'write' }: {
  text: string;
  words: TicketsState['strings'];
  context?: string;
  kind?: 'read' | 'write';
}) {
  const read = kind === 'read';
  return <ErrorNotice words={words} context={context} error={{
    situation: read ? 'unknown' : 'incomplete',
    action: read ? 'retry' : 'refresh',
    summary: read ? words.workItemsErrorLegacyRead : words.workItemsErrorLegacyWrite,
    next: read ? words.workItemsErrorLegacyReadNext : words.workItemsErrorLegacyWriteNext,
    details: text,
  }} />;
}
