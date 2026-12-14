import { ChevronLeft } from 'lucide-react';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Button } from '@/ds/components/Button';
import { post } from '../host';
import type {
  DeliveredModel, DeliveredResultEvidence, DeliveredResultView, DeliveredSnapshotPin,
  DeliveredSnapshotRefusal, DeliveredViewReply, TicketsState,
} from '../host';
import { ErrorNotice, TechnicalDetails, useActorName } from './ErrorNotice';
import { WorkItemsModelPreview } from './WorkItemsModelPreview';

export type SnapshotAttempt = Omit<DeliveredSnapshotPin, 'id'> & { kind: 'snapshot'; page: string; request: string };
export type ResultAttempt = { kind: 'result'; page: string; request: string; context: string; generation: string; commit: string };
export type DeliveredViewAttempt = SnapshotAttempt | ResultAttempt;
type Words = TicketsState['strings'];

export function snapshotRequestId() {
  return Array.from(crypto.getRandomValues(new Uint32Array(4)), value => value.toString(16).padStart(8, '0')).join('');
}

const style = 'focus-visible:outline-2 focus-visible:outline-border-focus';

export function WorkItemsSnapshotView({ attempt, nativeReply, refusals, refusalOverflow, words, busy, onClose, deliveredDesignPath }: {
  attempt: DeliveredViewAttempt; nativeReply: DeliveredViewReply | null | undefined; refusals: DeliveredSnapshotRefusal[] | undefined;
  refusalOverflow: boolean; words: Words; busy: boolean; onClose: () => void;
  deliveredDesignPath?: string | null;
}) {
  const kind = attempt.kind;
  const { page, request, context } = attempt;
  const snapshot = kind === 'snapshot' ? attempt : null;
  const heading = useRef<HTMLHeadingElement>(null);
  const inventoryId = useRef<string>(null);
  const modelId = useRef<string>(null);
  const [selected, setSelected] = useState<{ request: string; model: DeliveredModel } | null>(null);
  const liveSelection = useRef<string>(null);
  const nativeKind = (reply: DeliveredViewReply | null | undefined) => reply?.kind ?? 'snapshot';
  const reply = nativeReply?.page === page && nativeReply.request === request && nativeKind(nativeReply) === kind ? nativeReply : null;
  const inventoryPin = reply?.status === 'ready' ? reply.view.request : reply?.status === 'pending' ? reply.pin : null;
  const pinned = (pin: { id: string; context: string; generation: string; commit: string } | null | undefined) =>
    !!pin?.id && pin.context === context && pin.generation === attempt.generation && pin.commit === attempt.commit;
  const pinnedSnapshot = (pin: DeliveredSnapshotPin | null | undefined) => !!pin?.id && pinned(pin)
    && !!snapshot && pin.item === snapshot.item && pin.receiptPath === snapshot.receiptPath;
  const exactInventory = (kind === 'snapshot' ? pinnedSnapshot(inventoryPin) : pinned(inventoryPin))
    && (!inventoryId.current || inventoryPin?.id === inventoryId.current);
  const view = exactInventory && reply?.status === 'ready' ? reply.view : null;
  const resultView = view && 'header' in view ? view : null;
  const snapshotView = view && 'header' in view ? null : view;
  const response = view && selected && reply?.model?.request === selected.request ? reply.model : null;
  const modelPin = response?.pin;
  const exactModel = !!modelPin?.id && !!view
    && (kind === 'snapshot' ? 'snapshot' in modelPin && pinnedSnapshot(modelPin.snapshot)
        && modelPin.snapshot.id === view.request.id
      : 'result' in modelPin && pinned(modelPin.result) && modelPin.result.id === view.request.id)
    && modelPin.model.path === selected?.model.path && modelPin.model.mode === selected.model.mode
    && modelPin.model.object === selected.model.object && (!modelId.current || modelId.current === modelPin.id);
  // Admission errors never own a model job or replace the admitted inventory.
  const modelRefusal = view && selected && refusals?.find(refusal =>
    refusal.page === page && (refusal.kind ?? 'snapshot') === kind
      && refusal.snapshot === view.request.id && refusal.request === selected.request);
  const actorName = useActorName();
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
  const models = view?.models.filter(model => deliveredDesignPath === undefined || model.path === deliveredDesignPath);
  const choose = (path: string) => {
    const model = models?.find(model => model.path === path);
    if (!view || !model || busy || modelPending || capacity || liveSelection.current) return;
    const request = snapshotRequestId();
    modelId.current = null;
    liveSelection.current = request;
    setSelected({ request, model });
    post(kind === 'snapshot'
      ? { type: 'ticket_work_items_snapshot_model', page, context, request, snapshot: view.request.id, path: model.path }
      : { type: 'ticket_work_items_result_model', page, context, request, result: view.request.id, path: model.path });
  };
  useEffect(() => {
    if (!view || !deliveredDesignPath || selected || busy || liveSelection.current) return;
    choose(deliveredDesignPath);
  }, [view, deliveredDesignPath, selected, busy]);
  const inventoryError = reply && reply.status !== 'pending' && reply.status !== 'ready' ? reply
    : !reply && refusals?.find(refusal => refusal.page === page && (refusal.kind ?? 'snapshot') === kind
      && refusal.snapshot === null && refusal.request === request);
  const status = view
    ? modelPhase ? message(words, kind, modelPhase) : modelPending ? kind === 'result' ? words.workItemsResultBuilding : words.workItemsSnapshotBuilding
      : models?.length ? kind === 'result' ? words.workItemsResultChoose : words.workItemsSnapshotChoose
        : kind === 'result' ? words.workItemsResultEmpty : words.workItemsSnapshotEmpty
    : inventoryError ? message(words, kind, inventoryError.status)
      : !reply && refusalOverflow ? kind === 'result' ? words.workItemsResultRequestLimit : words.workItemsSnapshotRequestLimit
        : kind === 'result' ? words.workItemsResultReading : words.workItemsSnapshotReading;
  const diagnosis = view && modelStatus && 'error' in modelStatus ? modelStatus.error
    : inventoryError && 'error' in inventoryError ? inventoryError.error : null;
  const retryDiagnosis = modelStatus && view && selected ? () => {
    const request = snapshotRequestId();
    modelId.current = null;
    liveSelection.current = request;
    setSelected({ request, model: selected.model });
    post(kind === 'snapshot'
      ? { type: 'ticket_work_items_snapshot_model', page, context, request, snapshot: view.request.id, path: selected.model.path }
      : { type: 'ticket_work_items_result_model', page, context, request, result: view.request.id, path: selected.model.path });
  } : null;
  const details = snapshotView?.definition;
  const activity = {
    comment: words.workItemsCommentRecorded,
    decision: words.workItemsGoalActivityDecided,
    check: words.workItemsGoalActivityChecked,
    check_report: words.workItemsGoalActivityChecked,
    check_measurement: words.workItemsGoalActivityChecked,
    goal_closure: words.workItemsGoalRecordedClosure,
    delivery: words.workItemsGoalDelivered,
    delivery_undo: words.workItemsGoalUndone,
  };
  return (
    <section className="min-h-0 flex-1 space-y-4 overflow-y-auto px-4 py-4" aria-labelledby={kind === 'result' ? 'work-items-result' : 'work-items-snapshot'}
      onKeyDown={event => {
        if (event.key === 'Escape' && !event.defaultPrevented && !(event.target instanceof HTMLSelectElement)) {
          event.stopPropagation();
          onClose();
        }
      }}>
      <h1 id={kind === 'result' ? 'work-items-result' : 'work-items-snapshot'} tabIndex={-1} ref={heading}
        className={`text-lg font-semibold ${style}`}>{kind === 'result' ? words.workItemsResultHeading : words.workItemsSnapshotHeading}</h1>
      <Button size="sm" variant="ghost" icon={<ChevronLeft />} onClick={onClose}>
        {kind === 'result' ? words.workItemsResultClose : words.workItemsSnapshotClose}
      </Button>
      <p className="text-sm text-muted-foreground">{kind === 'result' ? words.workItemsResultScope : words.workItemsSnapshotScope}</p>
      {snapshot && !resultView && <details className="text-xs">
        <summary>{words.workItemsTechnicalDetails}</summary>
        <dl className="space-y-2">
          <Field label={words.workItemsSnapshotCommit} value={snapshot.commit} />
          <Field label={words.workItemsHistoryPath} value={snapshot.receiptPath} />
        </dl>
      </details>}
      {resultView && <>
        <dl className="space-y-2">
          <Field label={words.workItemsResultOperation}
            value={resultView.header.partial ? words.workItemsResultPartial : words.workItemsResultUndo} />
          {resultView.header.operation === 'restore' && <Field label={words.workItemsResultRestoreVersion}
            value={resultView.header.version === 'delivery' ? words.workItemsResultVersionDelivery : words.workItemsResultVersionParent} />}
        </dl>
        <details className="space-y-2 rounded-md border border-border p-3">
          <summary className="text-sm font-semibold">{words.workItemsTechnicalDetails}</summary>
          <dl className="space-y-2">
            {resultView.header.operation === 'restore' && <Field label={words.workItemsResultRestorePath} value={resultView.header.path} />}
            <Field label={words.workItemsResultParent} value={resultView.header.parent} />
            <Field label={words.workItemsResultCommit} value={resultView.header.commit} />
          </dl>
          <h2 className="text-sm font-semibold">{words.workItemsResultChangedPaths}</h2>
          {resultView.header.paths.length > 0 && <ul className="space-y-1 text-xs">
            {resultView.header.paths.map(path => <li className="break-all whitespace-pre-wrap font-mono" key={path}>{path}</li>)}
          </ul>}
          <Evidence evidence={resultView.evidence} overflow={resultView.evidenceOverflow} words={words} />
        </details>
      </>}
      {view && deliveredDesignPath === undefined && !!models?.length && <div className="space-y-1">
        <label htmlFor="work-items-snapshot-model" className="block text-xs font-medium">
          {kind === 'result' ? words.workItemsResultModel : words.workItemsSnapshotModel}
        </label>
        <select id="work-items-snapshot-model" value={selected?.model.path ?? ''} disabled={busy || modelPending || capacity}
          className={`w-full rounded border border-border bg-background px-2 py-1 text-sm ${style}`}
          onChange={event => choose(event.target.value)}>
          <option value="" disabled>{kind === 'result' ? words.workItemsResultChoose : words.workItemsSnapshotChoose}</option>
          {models.map(model => <option value={model.path} key={model.path}>{modelName(model.path)}</option>)}
        </select>
      </div>}
      <div role="status" className="space-y-1 text-sm">
        <p>{status}</p>
        {diagnosis && <ErrorNotice error={diagnosis} words={words} role="status" context={attempt.context}
          retry={retryDiagnosis ? { run: retryDiagnosis } : null} />}
      </div>
      {view && selected && <>
        <details className="text-xs">
          <summary>{words.workItemsTechnicalDetails}</summary>
          <dl>
            <Field label={kind === 'result' ? words.workItemsResultPath : words.workItemsSnapshotPath} value={selected.model.path} />
            <Field label={words.workItemsGoalBlob} value={selected.model.object} />
          </dl>
        </details>
        {exactModel && modelReply?.status === 'ready' && (snapshot ?
          <WorkItemsModelPreview key={selected.request} picture={modelReply.png} title={modelName(selected.model.path)}
            words={words} onMotion={motion => post({ type: 'ticket_work_items_snapshot_camera', page, context,
              snapshot: view.request.id, model: selected.request, motion })} />
          : <img className="w-full rounded border border-border" draggable={false}
            src={`data:image/png;base64,${modelReply.png}`} alt={words.workItemsSnapshotPicture} />)}
      </>}
      {resultView?.definition && <Definition details={resultView.definition} title={words.workItemsResultDefinition}
        technicalDetails={words.workItemsTechnicalDetails} />}
      {resultView && !resultView.definition &&
        <p className="rounded-md border border-border p-3 text-sm">
          {resultView.header.partial ? words.workItemsResultDefinitionAbsentRestore : words.workItemsResultDefinitionAbsent}
        </p>}
      {details && <Definition details={details} title={words.workItemsSnapshotDefinition} technicalDetails={words.workItemsTechnicalDetails} />}
      {view && <section aria-labelledby="work-items-snapshot-activity" className="space-y-2 rounded-md border border-border p-3">
        <h2 id="work-items-snapshot-activity" className="text-sm font-semibold">
          {kind === 'result' ? words.workItemsResultActivity : words.workItemsSnapshotActivity}
        </h2>
        {view.activity.length > 0 ? <ul className="space-y-2">{view.activity.map(({ path, event }) => <li key={path} className="space-y-1 border-t border-border pt-2 text-xs">
          <p>{activity[event.type as keyof typeof activity] ?? words.workItemsSnapshotActivity}</p>
          <dl><Field label={words.workItemsHistoryActor} value={actorName(event.actor, words)} /></dl>
          {event.actor && <TechnicalDetails text={event.actor} words={words} />}
          {event.type === 'comment' && event.text && <p className="whitespace-pre-wrap break-words">{event.text}</p>}
        </li>)}</ul> : <p className="text-sm">{kind === 'result' ? words.workItemsResultNoActivity : words.workItemsSnapshotNoActivity}</p>}
      </section>}
      {view && (view.notices.length > 0 || view.noticesOverflow) &&
        <details className="space-y-2 rounded-md border border-border p-3">
          <summary className="text-sm font-semibold">{words.workItemsSnapshotNotices}</summary>
          <ul className="space-y-2 text-xs">{view.notices.map(notice => <li className="break-all" key={notice.path}>
            <p className="whitespace-pre-wrap font-mono">{notice.path}</p>
            <p>{notice.reason === 'json_blob_size' ? words.workItemsSnapshotJsonBlobSize
              : notice.reason === 'json_parser_limit' ? words.workItemsSnapshotJsonParserLimit : words.workItemsSnapshotJsonUnreadable}</p>
          </li>)}</ul>
          {view.noticesOverflow && <p className="text-sm">{words.workItemsSnapshotNoticesOverflow}</p>}
        </details>}
    </section>
  );
}

function modelName(path: string) {
  return (path.split('/').at(-1) ?? path).replace(/\.[^.]+$/, '');
}

function Definition({ details, title, technicalDetails }: {
  details: NonNullable<DeliveredResultView['definition']>; title: string; technicalDetails: string;
}) {
  return <section aria-labelledby="work-items-snapshot-definition" className="space-y-2 rounded-md border border-border p-3">
    <h2 id="work-items-snapshot-definition" className="text-sm font-semibold">{title}</h2>
    <p className="break-words text-sm font-medium">{details.title}</p>
    {details.description && <p className="whitespace-pre-wrap break-words text-sm">{details.description}</p>}
    {!!details.links?.length && <details className="text-xs">
      <summary>{technicalDetails}</summary>
      <ul className="space-y-1">{details.links.map((link, index) =>
        <li className="break-all font-mono" key={index}>{link.rel}: {link.id}</li>)}</ul>
    </details>}
  </section>;
}

function Evidence({ evidence, overflow, words }: { evidence: DeliveredResultEvidence[]; overflow: boolean; words: Words }) {
  const actorName = useActorName();
  return <section aria-labelledby="work-items-result-evidence" className="space-y-2 rounded-md border border-border p-3">
    <h2 id="work-items-result-evidence" className="text-sm font-semibold">{words.workItemsResultEvidence}</h2>
    <p className="text-xs text-muted-foreground">{words.workItemsResultActorNote}</p>
    {evidence.length > 0 ? <ul className="space-y-3">{evidence.map(entry => <li key={entry.path} className="space-y-1 border-t border-border pt-2 text-xs">
      <p className="break-all whitespace-pre-wrap font-mono">{entry.path}</p>
      <p>{entry.kind === 'goal_closure' ? words.workItemsResultClosureClaim
        : entry.kind === 'check_measurement' ? words.workItemsResultCheckClaim : entry.kind}</p>
      <dl><Field label={words.workItemsGoalActorUnverified} value={actorName(entry.actor, words)} /></dl>
      {entry.actor && <TechnicalDetails text={entry.actor} words={words} />}
      {entry.requirement && <dl><Field label={words.workItemsGoalRequirement} value={entry.requirement} /></dl>}
      <Applicability applicability={entry.applicability} words={words} />
    </li>)}</ul> : <p className="text-sm">{words.workItemsResultNoEvidence}</p>}
    {overflow && <p className="text-sm">{words.workItemsResultEvidenceOverflow}</p>}
  </section>;
}

function Applicability({ applicability, words }: { applicability: DeliveredResultEvidence['applicability']; words: Words }) {
  if (applicability.status === 'locally_recomputed') {
    const result = applicability.check.result;
    const uncovered = applicability.check.uncovered ?? [];
    return <>
      <p>{result === 'pass' ? words.workItemsResultRecomputedPass
        : result === 'miss' ? words.workItemsResultRecomputedMiss : words.workItemsResultRecomputedUnmeasured}</p>
      {result !== 'pass' && result !== 'miss' && uncovered.length > 0 &&
        <p className="break-words text-xs text-muted-foreground">{uncovered.join(' ')}</p>}
    </>;
  }
  if (applicability.status === 'stale') {
    return <p className="break-words">{words.workItemsResultEvidenceStale}: {applicability.reasons.join(' ')}</p>;
  }
  return <p className="break-words">{words.workItemsResultEvidenceUnverified}: {applicability.reasons.join(' ')}</p>;
}

function Field({ label, value }: { label: string; value: string }) {
  return <div className="text-xs"><dt className="font-medium">{label}</dt><dd className="whitespace-pre-wrap break-all font-mono text-muted-foreground">{value}</dd></div>;
}

function message(words: Words, kind: 'snapshot' | 'result',
  status: 'pending' | 'ready' | 'stale' | 'busy' | 'limited' | 'incomplete' | 'unsupported' | 'refused' | 'render_failed' | 'request_limit') {
  if (kind === 'result') {
    switch (status) {
      case 'pending': return words.workItemsResultReading;
      case 'ready': return words.workItemsResultReady;
      case 'stale': return words.workItemsResultStale;
      case 'busy': return words.workItemsResultBusy;
      case 'limited': return words.workItemsResultLimited;
      case 'incomplete': return words.workItemsResultIncomplete;
      case 'unsupported': return words.workItemsResultUnsupported;
      case 'refused': return words.workItemsResultRefused;
      case 'request_limit': return words.workItemsResultRequestLimit;
      case 'render_failed': return words.workItemsResultRenderFailed;
    }
  }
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
