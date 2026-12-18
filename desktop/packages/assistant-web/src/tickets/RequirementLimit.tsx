import type { RequestConstraint, WorkItemsDesignChoice, WorkItemsRequestWords } from '../host';

/** The most a whole-design volume limit may be, in mm³; the native write refuses more. */
export const MAX_LIMIT_VOLUME_MM3 = 1e12;
/** The most one maximum dimension may be, in mm; the native write refuses more. */
export const MAX_LIMIT_EXTENT_MM = 1e6;

/** How one requirement is checked, as a person is typing it: by hand, or against a limit. */
export type LimitDraft = {
  kind: RequestConstraint['kind']; design: string;
  values: [string, string, string]; largerUnits: boolean;
};
export type LimitWords = Pick<WorkItemsRequestWords,
  'type' | 'manual' | 'volume' | 'envelope' | 'design' | 'units' | 'axisX' | 'axisY' | 'axisZ'>;
/** What stops a typed limit from being used: its design, its values, or its size. */
export type LimitProblem = 'design' | 'volume' | 'envelope' | 'tooLarge';

export function limitDraft(constraint: RequestConstraint | null | undefined, design: string): LimitDraft {
  return {
    kind: constraint?.kind ?? 'manual',
    design: constraint && 'design' in constraint ? constraint.design : design,
    values: constraint?.kind === 'envelope' ? constraint.max_mm.map(String) as LimitDraft['values']
      : [constraint?.kind === 'volume' ? String(constraint.max_mm3) : '', '', ''],
    largerUnits: false,
  };
}

/** A value converted from larger units, without the binary noise of the multiplication (0.57 cm is 5.7 mm). */
const converted = (value: number) => Number(value.toPrecision(12));

/** The limit a draft states in millimetres, or why it cannot be used yet. */
export function limitOf(draft: LimitDraft, designs: WorkItemsDesignChoice[]): { bound: RequestConstraint } | { problem: LimitProblem } {
  if (draft.kind === 'manual') return { bound: { kind: 'manual' } };
  if (!designs.some(design => design.path === draft.design)) return { problem: 'design' };
  const values = draft.values.map(text => text.trim() ? Number(text) : NaN);
  if (draft.kind === 'volume') {
    if (!(values[0] > 0)) return { problem: 'volume' };
    const max = draft.largerUnits ? converted(values[0] * 1000) : values[0];
    return Number.isFinite(max) && max <= MAX_LIMIT_VOLUME_MM3
      ? { bound: { kind: 'volume', design: draft.design, max_mm3: max } } : { problem: 'tooLarge' };
  }
  if (!values.every(value => value > 0)) return { problem: 'envelope' };
  const dimensions = values.map(value => draft.largerUnits ? converted(value * 10) : value);
  return dimensions.every(value => Number.isFinite(value) && value <= MAX_LIMIT_EXTENT_MM)
    ? { bound: { kind: 'envelope', design: draft.design, max_mm: [dimensions[0], dimensions[1], dimensions[2]] } }
    : { problem: 'tooLarge' };
}

/**
 * The controls that say how a requirement is checked: by hand, against a maximum volume, or
 * against maximum dimensions. The requirement card and the New goal form share them. With
 * `fixedDesign` the limit applies to the design the caller already chose, so none is asked.
 */
export function RequirementLimitFields({ draft, words, designs, editing, onChange, fixedDesign = false }: {
  draft: LimitDraft; words: LimitWords; designs: WorkItemsDesignChoice[]; editing: boolean;
  onChange: (next: LimitDraft) => void; fixedDesign?: boolean;
}) {
  return <>
    <label className="block">{words.type}
      <select className="block w-full rounded border border-border bg-background p-1" value={draft.kind} aria-label={words.type}
        aria-disabled={!editing} onChange={event => {
          if (editing) onChange({ ...draft, kind: event.target.value as LimitDraft['kind'], largerUnits: false });
        }}>
        <option value="manual">{words.manual}</option>
        <option value="volume">{words.volume}</option>
        <option value="envelope">{words.envelope}</option>
      </select>
    </label>
    {draft.kind !== 'manual' && <>
      {!fixedDesign && <label className="block">{words.design}
        <select className="block w-full rounded border border-border bg-background p-1" value={draft.design} aria-label={words.design}
          aria-disabled={!editing} onChange={event => { if (editing) onChange({ ...draft, design: event.target.value }); }}>
          <option value="">—</option>
          {designs.map(design => <option key={design.path} value={design.path}>{design.name}</option>)}
        </select>
      </label>}
      <label className="block">{words.units}
        <select className="block rounded border border-border bg-background p-1" value={draft.largerUnits ? 'cm' : 'mm'} aria-label={words.units}
          aria-disabled={!editing} onChange={event => { if (editing) onChange({ ...draft, largerUnits: event.target.value === 'cm' }); }}>
          <option value="mm">{draft.kind === 'volume' ? 'mm³' : 'mm'}</option>
          <option value="cm">{draft.kind === 'volume' ? 'cm³' : 'cm'}</option>
        </select>
      </label>
      {(draft.kind === 'volume' ? [words.volume] : [words.axisX, words.axisY, words.axisZ]).map((label, index) =>
        <label key={label} className="block">{label}
          <input type="number" step="any" inputMode="decimal" className="block w-full rounded border border-border bg-background p-1"
            value={draft.values[index]} readOnly={!editing} onChange={event => {
              const values: LimitDraft['values'] = [...draft.values];
              values[index] = event.target.value;
              onChange({ ...draft, values });
            }} />
        </label>)}
    </>}
  </>;
}
