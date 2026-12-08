import { ChevronLeft } from 'lucide-react';
import { useLayoutEffect, useRef, useState } from 'react';
import { Button } from '@/ds/components/Button';
import { post } from '../host';
import type { DeliveredModel, DeliveredSnapshotPin, DeliveredSnapshotRefusal, DeliveredSnapshotReply, TicketsState } from '../host';

export type SnapshotAttempt = Omit<DeliveredSnapshotPin, 'id'> & { page: string; request: string };
type Words = TicketsState['strings'];

export function snapshotRequestId() {
  return Array.from(crypto.getRandomValues(new Uint32Array(4)), value => value.toString(16).padStart(8, '0')).join('');
}

const style = 'focus-visible:outline-2 focus-visible:outline-border-focus';

export function WorkItemsSnapshotView({ attempt, nativeReply, refusals, refusalOverflow, words, busy, onClose }: {
  attempt: SnapshotAttempt; nativeReply: DeliveredSnapshotReply | null | undefined; refusals: DeliveredSnapshotRefusal[] | undefined;
  refusalOverflow: boolean; words: Words; busy: boolean; onClose: () => void;
}) {
  const { page, request, context, item, generation, commit, receiptPath } = attempt;
  const heading = useRef<HTMLHeadingElement>(null);
  const inventoryId = useRef<string>(null);
  const modelId = useRef<string>(null);
  const [selected, setSelected] = useState<{ request: string; model: DeliveredModel } | null>(null);
  const liveSelection = useRef<string>(null);
  const reply = nativeReply?.page === page && nativeReply.request === request ? nativeReply : null;
  const inventoryPin = reply?.status === 'ready' ? reply.view.request : reply?.status === 'pending' ? reply.pin : null;
  const pinned = (pin: DeliveredSnapshotPin | null | undefined) => !!pin?.id && pin.context === context
    && pin.item === item && pin.generation === generation && pin.commit === commit && pin.receiptPath === receiptPath;
  const exactInventory = pinned(inventoryPin) && (!inventoryId.current || inventoryPin?.id === inventoryId.current);
  const view = exactInventory && reply?.status === 'ready' ? reply.view : null;
  const response = view && selected && reply?.model?.request === selected.request ? reply.model : null;
  const modelPin = response?.pin;
  const exactModel = !!modelPin?.id && pinned(modelPin.snapshot) && modelPin.snapshot.id === view?.request.id
    && modelPin.model.path === selected?.model.path && modelPin.model.mode === selected.model.mode
    && modelPin.model.object === selected.model.object && (!modelId.current || modelId.current === modelPin.id);
  // Admission errors never own a model job or replace the admitted inventory.
  const modelRefusal = view && selected && refusals?.find(refusal =>
    refusal.page === page && refusal.snapshot === view.request.id && refusal.request === selected.request);
  const modelReply = exactModel ? response : null;
  const modelStatus = modelReply ?? modelRefusal;
  // A full refusal cache reports exhaustion for requests it cannot retain.
  // A real job/result or an exact refusal takes precedence over this fallback.
  const modelPhase = modelStatus?.status ?? (view && selected && refusalOverflow ? 'request_limit' : null);
  const capacity = modelPhase === 'request_limit';

  useLayoutEffect(() => { heading.current?.focus(); }, []);
  useLayoutEffect(() => {
    if (exactInventory && inventoryPin) inventoryId.current = inventoryPin.id;
    if (exactModel && modelPin) modelId.current = modelPin.id;
    if (modelPhase && modelPhase !== 'pending') liveSelection.current = null;
  }, [exactInventory, inventoryPin, exactModel, modelPin, modelPhase]);

  const modelPending = !!selected && (!modelPhase || modelPhase === 'pending');
  const choose = (path: string) => {
    const model = view?.models.find(model => model.path === path);
    if (!view || !model || busy || modelPending || capacity || liveSelection.current) return;
    const request = snapshotRequestId();
    modelId.current = null;
    liveSelection.current = request;
    setSelected({ request, model });
    post({ type: 'ticket_work_items_snapshot_model', page, context, request, snapshot: view.request.id, path: model.path });
  };
  const inventoryError = reply && reply.status !== 'pending' && reply.status !== 'ready' ? reply
    : !reply && refusals?.find(refusal => refusal.page === page && refusal.snapshot === null && refusal.request === request);
  const status = view
    ? modelPhase ? message(words, modelPhase) : modelPending ? words.workItemsSnapshotBuilding
      : view.models.length ? words.workItemsSnapshotChoose : words.workItemsSnapshotEmpty
    : inventoryError ? message(words, inventoryError.status) : !reply && refusalOverflow ? words.workItemsSnapshotRequestLimit : words.workItemsSnapshotReading;
  const diagnosis = view && modelStatus && 'error' in modelStatus ? modelStatus.error
    : inventoryError && 'error' in inventoryError ? inventoryError.error : null;
  const details = view?.definition;
  return (
    <section className="min-h-0 flex-1 space-y-4 overflow-y-auto px-4 py-4" aria-labelledby="work-items-snapshot"
      onKeyDown={event => {
        if (event.key === 'Escape' && !event.defaultPrevented && !(event.target instanceof HTMLSelectElement)) {
          event.stopPropagation();
          onClose();
        }
      }}>
      <h1 id="work-items-snapshot" tabIndex={-1} ref={heading} className={`text-lg font-semibold ${style}`}>{words.workItemsSnapshotHeading}</h1>
      <Button size="sm" variant="ghost" icon={<ChevronLeft />} onClick={onClose}>{words.workItemsSnapshotClose}</Button>
      <p className="text-sm text-muted-foreground">{words.workItemsSnapshotScope}</p>
      <dl className="space-y-2">
        <Field label={words.workItemsSnapshotCommit} value={commit} />
        <Field label={words.workItemsHistoryPath} value={receiptPath} />
      </dl>
      {view && view.models.length > 0 && <div className="space-y-1">
        <label htmlFor="work-items-snapshot-model" className="block text-xs font-medium">{words.workItemsSnapshotModel}</label>
        <select id="work-items-snapshot-model" value={selected?.model.path ?? ''} disabled={busy || modelPending || capacity}
          className={`w-full rounded border border-border bg-background px-2 py-1 text-sm ${style}`}
          onChange={event => choose(event.target.value)}>
          <option value="" disabled>{words.workItemsSnapshotChoose}</option>
          {view.models.map(model => <option value={model.path} key={model.path}>{model.path}</option>)}
        </select>
      </div>}
      <div role="status" className="space-y-1 text-sm">
        <p>{status}</p>
        {diagnosis && <p className="break-all text-xs text-muted-foreground">{diagnosis}</p>}
      </div>
      {view && selected && <>
        <dl className="space-y-2">
          <Field label={words.workItemsSnapshotPath} value={selected.model.path} />
          <Field label={words.workItemsGoalBlob} value={selected.model.object} />
        </dl>
        {exactModel && modelReply?.status === 'ready' &&
          <img className="w-full rounded border border-border" draggable={false}
            src={`data:image/png;base64,${modelReply.png}`} alt={words.workItemsSnapshotPicture} />}
      </>}
      {details && <section aria-labelledby="work-items-snapshot-definition" className="space-y-2 rounded-md border border-border p-3">
        <h2 id="work-items-snapshot-definition" className="text-sm font-semibold">{words.workItemsSnapshotDefinition}</h2>
        <p className="break-all font-mono text-xs">{[details.kind, details.key, details.id].filter(Boolean).join(' · ')}</p>
        <p className="break-words text-sm font-medium">{details.title}</p>
        {details.description && <p className="whitespace-pre-wrap break-words text-sm">{details.description}</p>}
        {!!details.links?.length && <ul className="space-y-1 text-xs">{details.links.map((link, index) =>
          <li className="break-all font-mono" key={index}>{link.rel}: {link.id}</li>)}</ul>}
      </section>}
      {view && <section aria-labelledby="work-items-snapshot-activity" className="space-y-2 rounded-md border border-border p-3">
        <h2 id="work-items-snapshot-activity" className="text-sm font-semibold">{words.workItemsSnapshotActivity}</h2>
        {view.activity.length > 0 ? <ul className="space-y-2">{view.activity.map(({ path, event }) => <li key={path} className="space-y-1 border-t border-border pt-2 text-xs">
          <p className="break-all font-mono">{path}</p>
          <p>{event.type}</p>
          <dl><Field label={words.workItemsHistoryActor} value={event.actor} /></dl>
          {event.text && <p className="whitespace-pre-wrap break-words">{event.text}</p>}
        </li>)}</ul> : <p className="text-sm">{words.workItemsSnapshotNoActivity}</p>}
      </section>}
      {view && (view.notices.length > 0 || view.noticesOverflow) &&
        <section className="space-y-2 rounded-md border border-border p-3" aria-labelledby="work-items-snapshot-notices">
          <h2 id="work-items-snapshot-notices" className="text-sm font-semibold">{words.workItemsSnapshotNotices}</h2>
          <ul className="space-y-2 text-xs">{view.notices.map(notice => <li className="break-all" key={notice.path}>
            <p className="whitespace-pre-wrap font-mono">{notice.path}</p>
            <p>{notice.reason === 'json_blob_size' ? words.workItemsSnapshotJsonBlobSize
              : notice.reason === 'json_parser_limit' ? words.workItemsSnapshotJsonParserLimit : words.workItemsSnapshotJsonUnreadable}</p>
          </li>)}</ul>
          {view.noticesOverflow && <p className="text-sm">{words.workItemsSnapshotNoticesOverflow}</p>}
        </section>}
    </section>
  );
}

function Field({ label, value }: { label: string; value: string }) {
  return <div className="text-xs"><dt className="font-medium">{label}</dt><dd className="whitespace-pre-wrap break-all font-mono text-muted-foreground">{value}</dd></div>;
}

function message(words: Words, status: 'pending' | 'ready' | 'stale' | 'busy' | 'limited' | 'incomplete' | 'unsupported' | 'refused' | 'render_failed' | 'request_limit') {
  switch (status) {
    case 'pending': return words.workItemsSnapshotBuilding;
    case 'ready': return words.workItemsSnapshotReady;
    case 'stale': return words.workItemsSnapshotStale;
    case 'busy': return words.workItemsSnapshotBusy;
    case 'limited': return words.workItemsSnapshotLimited;
    case 'incomplete': return words.workItemsSnapshotIncomplete;
    case 'unsupported': return words.workItemsSnapshotUnsupported;
    case 'refused': return words.workItemsSnapshotRefused;
    case 'request_limit': return words.workItemsSnapshotRequestLimit;
    case 'render_failed': return words.workItemsSnapshotRenderFailed;
  }
}
