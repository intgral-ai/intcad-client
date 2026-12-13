import { Button } from '@/ds/components/Button';
import { post } from '../host';
import type { TicketsState } from '../host';

export function ReadOnlyNotice({ state }: { state: TicketsState }) {
  if (!state.ticketPanelReadOnly) return null;
  const { strings: words } = state;
  return (
    <div role="status" className="flex shrink-0 flex-wrap items-center gap-2 border-b border-border bg-card px-3 py-2 text-xs">
      <p className="min-w-0 flex-1">{words.ticketsSignInToChange}</p>
      {state.workItemsAccountEntry
        ? <Button type="button" size="sm" onClick={() => post({ type: 'ticket_work_items_sign_in' })}>{words.workItemsRecordSignIn}</Button>
        : <p className="text-muted-foreground">{words.workItemsSignInUnavailable}</p>}
    </div>
  );
}
