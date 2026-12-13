// One "Set Git name and email" action wherever a Work Items write was refused for a missing
// author identity. The native form writes the repository's local configuration only; it never
// creates a repository or a commit, and it needs no sign-in.
import { Button } from '@/ds/components/Button';
import { useContext } from 'react';
import { post } from '../host';
import type { TicketsState } from '../host';
import { WorkItemsOwned } from './ErrorNotice';

export function GitIdentity({ context, words }: { context: string; words: TicketsState['strings'] }) {
  const owned = useContext(WorkItemsOwned);
  return (
    <Button type="button" size="sm" data-git-identity disabled={owned} onClick={() => post({ type: 'ticket_work_items_identity', context })}>
      {words.workItemsRecordIdentity}
    </Button>
  );
}
