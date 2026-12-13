// One "Set Git name and email" action wherever a Work Items write was refused for a missing
// author identity. The native form writes the repository's local configuration only; it never
// creates a repository or a commit. The Tickets host requires a signed-in writer.
import { useContext } from 'react';
import { Button } from '@/ds/components/Button';
import { post } from '../host';
import type { TicketsState } from '../host';
import { WorkItemsCanWrite } from './ErrorNotice';

export function GitIdentity({ context, words }: { context: string; words: TicketsState['strings'] }) {
  return (
    <Button type="button" size="sm" data-git-identity disabled={!useContext(WorkItemsCanWrite)} onClick={() => post({ type: 'ticket_work_items_identity', context })}>
      {words.workItemsRecordIdentity}
    </Button>
  );
}
