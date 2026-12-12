import { useId, useState } from 'react';
import { post } from '../host';
import type { TicketsState, WorkItemsError } from '../host';

/** One Work Items failure, as a person reads it: the plain sentence and next step first, the
 * original technical text behind a collapsed disclosure they can open and copy. */
export function ErrorNotice({ error, words, role = 'alert' }: {
  error: WorkItemsError;
  words: TicketsState['strings'];
  role?: 'alert' | 'status';
}) {
  const [open, setOpen] = useState(false);
  const details = useId();
  return (
    <div className="w-full break-words text-xs">
      <div role={role}>
        <p>{error.summary}</p>
        {error.next && <p className="mt-0.5 text-muted-foreground">{error.next}</p>}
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

/** A legacy Tickets surface error, which carries a host sentence but no typed situation. It is
 * treated as possibly following a write, so the person is asked to Recover rather than told
 * that nothing changed. The sentence stays behind Technical details. */
export function LegacyErrorNotice({ text, words }: { text: string; words: TicketsState['strings'] }) {
  return <ErrorNotice words={words} error={{
    situation: 'incomplete',
    summary: words.workItemsErrorIncomplete,
    next: words.workItemsErrorIncompleteNext,
    details: text,
  }} />;
}
