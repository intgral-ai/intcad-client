import type { TicketsState, WorkItemsError } from '../host';
import { ErrorNotice } from './ErrorNotice';

// Use the native host's resolved catalog for guidance, not the raw language preference.
export function DefinitionNotice({ words, context, summary, detail }: {
  words: TicketsState['strings'];
  context?: string;
  summary: 'workItemsDefAdmission' | 'workItemsDefRefused' | 'workItemsDefUncertain' | 'workItemsDefMissingReceipt';
  detail?: WorkItemsError;
}) {
  return <div role="alert" className="space-y-1 text-sm">
    <p>{words[summary]}</p>
    {detail && <ErrorNotice error={detail} words={words} context={context} />}
  </div>;
}
