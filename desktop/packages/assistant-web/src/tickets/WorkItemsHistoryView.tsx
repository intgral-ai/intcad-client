import { ChevronLeft, RefreshCw } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Button } from '@/ds/components/Button';
import { ask, ticketAnswer } from '../host';
import type { TicketRequest, TicketsState, WorkItemDefinitionPin, WorkItemsHistoryReceipt, WorkItemsSnapshot } from '../host';

type Words = TicketsState['strings'];
type Picker = { status: 'starting'; request: TicketRequest | null } | { status: 'accepted' | 'unavailable' };
type Scan = { status: 'starting'; request: TicketRequest; previous?: string }
  | { status: 'accepted'; generation: string }
  | { status: 'unavailable' };

export function WorkItemsHistoryView({ view, item, busy, words, answers, onClose }: {
  view: WorkItemsSnapshot; item: string; busy: boolean; words: Words; answers: TicketsState['answered']; onClose: () => void;
}) {
  const { context } = view;
  const heading = useRef<HTMLHeadingElement>(null);
  const started = useRef(false);
  const [picker, setPicker] = useState<Picker>({ status: 'starting', request: null });
  const [selected, setSelected] = useState<WorkItemDefinitionPin | null>(null);
  const [scan, setScan] = useState<Scan | null>(null);
  const loadTargets = useCallback(() => {
    setPicker({ status: 'starting', request: ask({ type: 'ticket_work_items_history_targets', context, item }) });
    setSelected(null);
    setScan(null);
  }, [context, item]);
  useEffect(() => {
    heading.current?.focus();
    if (!started.current) {
      started.current = true;
      loadTargets();
    }
  }, [loadTargets]);

  const pickerSnapshot = view.detail?.id === item ? view.detail.historyTargets : null;
  const result = view.history;
  // Do not time out and unlock on missing IPC. The native worker owns its
  // lifetime. A closed view can drop these request numbers without retrying.
  useEffect(() => {
    if (picker.status === 'starting' && picker.request !== null) {
      const answer = ticketAnswer(answers, picker.request);
      if (answer) setPicker({ status: answer.ok && pickerSnapshot && pickerSnapshot.status !== 'idle' ? 'accepted' : 'unavailable' });
    } else if (picker.status === 'accepted' && pickerSnapshot?.status === 'idle') {
      setPicker({ status: 'unavailable' });
      setSelected(null);
      setScan(null);
    }
  }, [answers, picker, pickerSnapshot]);
  useEffect(() => {
    if (scan?.status !== 'starting') return;
    const answer = ticketAnswer(answers, scan.request);
    if (!answer) return;
    // Acknowledgement may already carry a terminal result. Bind to the
    // generation in that snapshot, not just a ref/tip we may have read before.
    setScan(answer.ok && result?.context === context && result.item === item && result.generation !== scan.previous
      && result.target === selected?.reference && result.tip === selected.tip
      ? { status: 'accepted', generation: result.generation } : { status: 'unavailable' });
  }, [answers, context, item, result, scan, selected]);

  const targets = picker.status === 'accepted' ? pickerSnapshot : null;
  const branches = targets?.status === 'ready' ? targets.branches : null;
  const pin = branches?.find(branch => branch.reference === selected?.reference && branch.tip === selected.tip);
  const history = pin && scan?.status === 'accepted' && result?.generation === scan.generation
    && result.context === context && result.item === item && result.target === pin.reference && result.tip === pin.tip ? result : null;
  const start = () => {
    if (!pin || busy || scan?.status === 'starting' || history?.status === 'pending' || history?.status === 'stale') return;
    setScan({ status: 'starting', previous: result?.generation,
      request: ask({ type: 'ticket_work_items_history_read', context, item, target: pin.reference, tip: pin.tip }) });
  };
  const pendingTargets = picker.status === 'starting' || targets?.status === 'pending';
  const pendingScan = scan?.status === 'starting' || history?.status === 'pending';
  const locked = busy || pendingTargets || pendingScan;
  const pickerMessage = pendingTargets ? words.workItemsHistoryTargetsPending
    : picker.status === 'unavailable' || !targets || targets.status === 'idle' || targets.status === 'unavailable' ? words.workItemsHistoryTargetsUnavailable
    : targets.status === 'limited' ? words.workItemsHistoryTargetsLimited
    : targets.status === 'empty' ? words.workItemsHistoryTargetsEmpty : null;
  const historyMessage = pendingScan ? words.workItemsHistoryPending
    : scan?.status === 'unavailable' || history?.status === 'incomplete' ? words.workItemsHistoryIncomplete
    : history?.status === 'stale' ? words.workItemsHistoryStale
    : history?.status === 'limited' ? words.workItemsHistoryLimited
    : history?.status === 'empty' ? words.workItemsHistoryEmpty : null;
  return (
    <div className="flex h-dvh min-w-0 flex-col overflow-hidden bg-background text-foreground">
      <header className="flex h-12 shrink-0 items-center border-b border-border px-3">
        <Button size="sm" variant="ghost" icon={<ChevronLeft />} onClick={onClose}>{words.workItemsHistoryClose}</Button>
      </header>
      <section className="min-h-0 flex-1 space-y-4 overflow-y-auto px-4 py-4" aria-labelledby="work-item-history">
        <h1 id="work-item-history" ref={heading} tabIndex={-1} className="text-lg font-semibold focus-visible:outline-2 focus-visible:outline-border-focus">
          {words.workItemsHistoryOpen}
        </h1>
        <p className="break-all font-mono text-xs text-muted-foreground">{item}</p>
        <p className="text-sm text-muted-foreground">{words.workItemsHistoryScope}</p>
        <div className="space-y-2 rounded-md border border-border p-3">
          {branches && <>
            <label htmlFor="work-item-history-branch" className="block text-xs font-medium">{words.workItemsHistoryBranch}</label>
            <select id="work-item-history-branch" value={pin?.reference ?? ''} disabled={locked || history?.status === 'stale'}
              className="w-full rounded border border-border bg-background px-2 py-1 text-sm focus-visible:outline-2 focus-visible:outline-border-focus"
              onChange={event => {
                setSelected(branches.find(branch => branch.reference === event.target.value) ?? null);
                setScan(null);
              }}>
              <option value="">{words.workItemsHistoryChoose}</option>
              {branches.map(branch => <option value={branch.reference} key={branch.reference}>{branch.reference}</option>)}
            </select>
            {pin && <div className="break-all font-mono text-xs text-muted-foreground"><p>{pin.reference}</p><p>{pin.tip}</p></div>}
          </>}
          <div className="flex flex-wrap gap-2">
            <Button size="sm" variant="ghost" icon={<RefreshCw />} disabled={locked} onClick={loadTargets}>{words.workItemsHistoryReload}</Button>
            {branches && <Button size="sm" variant="ghost" disabled={!pin || locked || history?.status === 'stale'} onClick={start}>
              {words.workItemsHistoryInspect}
            </Button>}
          </div>
        </div>
        <div role="status" className="text-sm">
          {pickerMessage && <p>{pickerMessage}</p>}
          {historyMessage && <p>{historyMessage}</p>}
        </div>
        {history?.status === 'receipts' && <ul className="space-y-2">
          {history.receipts.map(receipt => <Receipt key={`${receipt.commit}/${receipt.path}`} receipt={receipt} words={words} />)}
        </ul>}
      </section>
    </div>
  );
}

function Receipt({ receipt, words }: { receipt: WorkItemsHistoryReceipt; words: Words }) {
  const fields = [
    [words.workItemsHistoryCommit, receipt.commit],
    [words.workItemsHistoryPath, receipt.path],
    [words.workItemsHistoryActor, receipt.actor],
    [words.workItemsHistoryTarget, receipt.target],
    [words.workItemsHistorySource, receipt.source],
    [words.workItemsHistoryCandidate, receipt.candidate],
    ...(receipt.decision !== null ? [[words.workItemsHistoryDecision, receipt.decision]] : []),
  ];
  return (
    <li className="space-y-2 rounded-lg border border-border bg-card p-3 text-xs">
      <dl className="space-y-2">
        {fields.map(([label, value]) => <div key={label}>
          <dt className="font-medium">{label}</dt>
          <dd className="break-all font-mono text-muted-foreground">{value}</dd>
        </div>)}
      </dl>
      <p>{receipt.present ? words.workItemsHistoryPresent : words.workItemsHistoryAbsent}</p>
      <p>{receipt.undone ? words.workItemsHistoryUndone : words.workItemsHistoryNotUndone}</p>
    </li>
  );
}
