import { useContext, useId, useState } from 'react';
import { post } from '../host';
import type { TicketsState, WorkItemsWriteNotice } from '../host';
import { fill } from './shared';
import { Button } from '@/ds/components/Button';
import { WorkItemsOwned, useActorName, useNoticeSignIn } from './ErrorNotice';

type Words = TicketsState['strings'];

/** The terminal result of a Work Items write, above the list/detail and independent of the view
 * state a design reload destroys. Recorded results offer the existing history route and a
 * dismiss control; uncertain or incomplete ones keep one check/recover action and never read as
 * success. Only the collapsed disclosure holds raw technical text. */
export function WorkItemsNotices({ notice, additional, recorded, ...props }: NoticeContext & {
  notice?: WorkItemsWriteNotice | null;
  additional?: WorkItemsWriteNotice[];
  recorded?: WorkItemsWriteNotice | null;
}) {
  const notices = [notice, ...(additional ?? []), recorded];
  return notices.map((entry, index) => entry && (
    <WorkItemsNotice key={`${entry.root}:${entry.commit}:${entry.at}:${index}`} notice={entry} {...props} />
  ));
}

interface NoticeContext {
  words: Words;
  context: string;
  language: string;
  onViewHistory?: (item: string) => void;
}

function WorkItemsNotice({ notice, words, context, language, onViewHistory }: NoticeContext & {
  notice: WorkItemsWriteNotice;
}) {
  const details = useId();
  const owned = useContext(WorkItemsOwned);
  const actorName = useActorName();
  const signIn = useNoticeSignIn(words);
  const [open, setOpen] = useState(false);
  const at = Number.isFinite(notice.at) && notice.at > 0
    ? new Intl.DateTimeFormat(language === 'system' ? undefined : language, { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(notice.at))
    : '';
  const technical = [
    `operation: ${notice.operation}`,
    `outcome: ${notice.outcome}`,
    `item: ${notice.item}`,
    notice.itemName ? `item name: ${notice.itemName}` : null,
    notice.paths.length ? `installed designs: ${notice.paths.join(', ')}` : null,
    notice.file ? `restored file: ${notice.file}` : null,
    `target: ${notice.target}`,
    `commit: ${notice.commit}`,
    `receipt: ${notice.receiptPath}`,
    notice.actor ? `actor: ${notice.actor}` : null,
    notice.error ? `error: ${notice.error.details}` : null,
  ].filter((line): line is string => line !== null).join('\n');
  const who = notice.actor ? actorName(notice.actor, words) : words.workItemsNoticeYou;
  const meta = at ? fill(words.workItemsNoticeBy, { actor: who, at }) : who;
  const title = notice.title ?? words.workItemsNoticeTitle;
  return (
    <section role="status" data-work-items-notice data-outcome={notice.outcome} data-operation={notice.operation}
      aria-label={title}
      className="mb-3 space-y-2 rounded-md border border-border bg-card px-3 py-2 text-sm">
      <h2 className="text-sm font-semibold">{title}</h2>
      <p className="break-words">{notice.headline}</p>
      <p className="break-words text-muted-foreground">{notice.summary}</p>
      <p className="break-words text-xs text-muted-foreground">{meta}</p>
      <div className="flex flex-wrap items-center gap-2">
        {notice.primaryAction === 'history' && onViewHistory &&
          <Button size="sm" variant="primary" data-primary-action onClick={() => onViewHistory(notice.item)}>{words.workItemsNoticeHistory}</Button>}
        {notice.primaryAction === 'recover' && (signIn.required
          ? signIn.action
            ? <Button size="sm" variant="primary" data-primary-action onClick={signIn.action.run}>{signIn.action.label}</Button>
            : <p className="text-xs text-muted-foreground">{words.workItemsSignInUnavailable}</p>
          : <Button size="sm" variant="primary" data-primary-action disabled={owned}
              onClick={() => post({ type: 'ticket_work_items_recovery_run', context })}>{words.workItemsNoticeRecover}</Button>)}
        {notice.outcome === 'recorded' && <Button size="sm" variant="ghost"
          onClick={() => post({ type: 'ticket_work_items_notice_dismiss', context, root: notice.root, commit: notice.commit, at: notice.at })}>
          {words.workItemsNoticeDismiss}
        </Button>}
      </div>
      <button type="button" aria-expanded={open} aria-controls={details} onClick={() => setOpen(value => !value)}
        className="inline-flex items-center gap-1 text-start text-xs underline underline-offset-2">
        {words.workItemsTechnicalDetails}
      </button>
      {open && <div id={details} data-notice-details className="space-y-1">
        <pre dir="auto" tabIndex={0} className="max-h-48 overflow-auto whitespace-pre-wrap break-all rounded border border-border bg-muted p-2 font-mono text-[11px]">{technical}</pre>
        <button type="button" onClick={() => post({ type: 'copy', text: technical })}
          className="inline-flex text-xs underline underline-offset-2">{words.workItemsTechnicalCopy}</button>
      </div>}
      {notice.moreUnverified && <p className="break-words text-muted-foreground">{notice.moreUnverified}</p>}
    </section>
  );
}
