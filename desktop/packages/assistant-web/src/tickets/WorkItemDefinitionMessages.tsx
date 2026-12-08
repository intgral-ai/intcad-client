import { Notice } from '@/ds/components/Notice';
import type { TicketsState } from '../host';

// Use the native host's resolved catalog for guidance, not the raw language preference.
export function DefinitionNotice({ words, summary, detail }: {
  words: TicketsState['strings'];
  summary: 'workItemsDefAdmission' | 'workItemsDefRefused' | 'workItemsDefUncertain' | 'workItemsDefMissingReceipt';
  detail?: string;
}) {
  return <Notice variant="destructive" role="alert">
    <Notice.Message>
      <p>{words[summary]}</p>
      {detail && <dl className="space-y-1">
        <dt className="text-xs font-medium">{words.workItemsDefNativeDetail}</dt>
        <dd className="whitespace-pre-wrap break-words text-xs">{detail}</dd>
      </dl>}
    </Notice.Message>
  </Notice>;
}
