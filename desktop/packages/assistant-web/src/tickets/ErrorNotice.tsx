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
    <div role={role} className="w-full break-words text-xs">
      <p>{error.summary}</p>
      {error.next && <p className="mt-0.5 text-muted-foreground">{error.next}</p>}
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
          <pre className="max-h-48 overflow-auto whitespace-pre-wrap break-all rounded border border-border bg-muted p-2 font-mono text-[11px]">{error.details}</pre>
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
