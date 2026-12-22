import { createContext, useContext, useId, useState } from 'react';
import { post } from '../host';
import type { TicketsState, WorkItemsError } from '../host';

/** Whether this build has the title-bar account entry a page Sign in action can open. */
export const AccountEntry = createContext(true);

/** Whether the signed-in native host may record a saved change right now; the banner uses
 * the same `workItemsCanComment` gate. */
export const WorkItemsCanWrite = createContext(true);

/** The app's own labels for the signed-in account. Recorded actors are opaque account ids; the
 * page only ever shows them through this classification, never raw. */
export const WorkItemsSelfActor = createContext<{ human: string; agent: string | null } | null>(null);

/** The plain name for one recorded actor: you, the assistant for you, another account, or an
 * account when signed out. The raw label belongs only in collapsed technical details. */
export function useActorName() {
  const self = useContext(WorkItemsSelfActor);
  return (actor: string | null | undefined, words: TicketsState['strings']) => {
    if (!actor || !self) return words.workItemsActorAnAccount;
    if (actor === self.human) return words.workItemsActorYou;
    // The host writes an agent's change as `agent <name> for <account>`. The in-app Assistant pins
    // its own name when a goal is handed to it, which need not be the name the window reports as
    // `self.agent`: any agent acting for the signed-in account is the assistant, for you (#319).
    if ((self.agent && actor === self.agent) || (actor.startsWith('agent ') && actor.endsWith(` for ${self.human}`))) {
      return words.workItemsActorAssistantForYou;
    }
    return words.workItemsActorAnother;
  };
}

/** Whether the native Work Items owner slot blocks new page writes. */
export const WorkItemsOwned = createContext(false);

/** A view's own read retry, for a notice whose read can be repeated exactly. `disabled` keeps the
 * control visible while the host would refuse it (the same rule as the view's own action). */
export type ErrorRetry = { label?: string; run: () => void; disabled?: boolean };

/** `retry`: customize a read retry, or `null` to offer no button when the view cannot repeat
 * its read. The record Retry route is never reachable from a read-only notice. */
const actionButton = (action: WorkItemsError['action'], words: TicketsState['strings'], context: string | undefined,
  retry: ErrorRetry | null | undefined, owned: boolean) => {
  switch (action) {
    case 'recover': return { label: words.workItemsRecordInspect, disabled: owned,
      run: () => post({ type: 'ticket_work_items_recovery_run', context }) };
    case 'retry': return { label: words.workItemsRecordRetry, disabled: owned,
      run: () => post({ type: 'ticket_work_items_record_retry', context }) };
    case 'retry_read': return retry === null ? null
      : retry ? { label: retry.label ?? words.workItemsRetryRead, disabled: retry.disabled === true, run: retry.run }
      : { label: words.workItemsRetryRead, disabled: false, run: () => post({ type: 'ticket_work_items_refresh', context }) };
    case 'refresh': return { label: words.workItemsRefresh, disabled: false, run: () => post({ type: 'ticket_work_items_refresh', context }) };
    case 'record_now': return { label: words.workItemsRecordNow, disabled: owned, run: () => post({ type: 'ticket_work_items_record_now', context }) };
    case 'sign_in': return { label: words.workItemsRecordSignIn, disabled: false, run: () => post({ type: 'ticket_work_items_sign_in' }) };
    case 'identity': return { label: words.workItemsRecordIdentity, disabled: owned, run: () => post({ type: 'ticket_work_items_identity', context }) };
    case 'none': return null;
  }
};

export function useNoticeSignIn(words: TicketsState['strings']) {
  const available = useContext(AccountEntry);
  const required = !useContext(WorkItemsCanWrite);
  return { required, action: available ? actionButton('sign_in', words, undefined, undefined, false) : null };
}

/** One Work Items failure, as a person reads it: the plain sentence, one action that matches its
 * next step, and the original technical text behind a collapsed disclosure. */
export function ErrorNotice({ error, words, role = 'alert', context, retry }: {
  error: WorkItemsError;
  words: TicketsState['strings'];
  role?: 'alert' | 'status';
  context?: string;
  retry?: ErrorRetry | null;
}) {
  const signIn = useNoticeSignIn(words);
  const owned = useContext(WorkItemsOwned);
  // Signed out, the banner replaces every write route with the sign-in route; the notice uses
  // the same gate, so it never offers a write control the host would refuse.
  const writeAction = error.action === 'record_now' || error.action === 'retry' || error.action === 'recover' || error.action === 'identity';
  const visible = writeAction && signIn.required
    ? { ...error, action: 'sign_in' as const,
        next: words.workItemsRecordSignInNext }
    : error;
  const action = visible.action === 'sign_in'
    ? signIn.action : actionButton(visible.action, words, context, retry, owned);
  return (
    <div className="w-full break-words text-xs">
      <div role={role}>
        {visible.summary && <p>{visible.summary}</p>}
        {writeAction && signIn.required && <p>{words.workItemsRecordSignInSummary}</p>}
        {visible.next && <p className="mt-0.5 text-muted-foreground">{visible.next}</p>}
        {visible.action === 'sign_in' && !signIn.action
          ? <p className="mt-0.5 text-muted-foreground">{words.workItemsSignInUnavailable}</p>
          : action && <button
            type="button"
            onClick={action.run}
            disabled={action.disabled}
            className="mt-1 inline-flex items-center rounded border border-border px-2 py-0.5 text-start disabled:opacity-60"
          >
            {action.label}
          </button>}
      </div>
      <TechnicalDetails key={error.details} text={error.details} words={words} />
    </div>
  );
}

export function TechnicalDetails({ text, words }: { text: string; words: TicketsState['strings'] }) {
  const [open, setOpen] = useState(false);
  const details = useId();
  return (
    <>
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
          <pre dir="auto" tabIndex={0} className="max-h-48 overflow-auto whitespace-pre-wrap break-all rounded border border-border bg-muted p-2 font-mono text-[11px]">{text}</pre>
          <button
            type="button"
            onClick={() => post({ type: 'copy', text })}
            className="mt-1 inline-flex text-start underline underline-offset-2"
          >
            {words.workItemsTechnicalCopy}
          </button>
        </div>
      )}
    </>
  );
}

/** A legacy Tickets surface error. These are action results, not Work Items writes, so the notice
 * says the action was not completed and offers the real legacy Refresh route. */
export function LegacyErrorNotice({ text, words, context }: {
  text: string;
  words: TicketsState['strings'];
  context?: string;
}) {
  return <ErrorNotice words={words} context={context} error={{
    situation: 'incomplete',
    action: 'refresh',
    summary: words.workItemsErrorLegacyWrite,
    next: words.workItemsErrorLegacyWriteNext,
    details: text,
  }} />;
}
