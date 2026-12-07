import { ChevronLeft, ChevronRight, RefreshCw } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { post } from '../host';
import type { TicketsState, WorkItemsSnapshot } from '../host';
import { Badge } from '@/ds/components/Badge';
import { Button } from '@/ds/components/Button';
import { Notice } from '@/ds/components/Notice';

export function WorkItemsView({ view, words }: { view: WorkItemsSnapshot; words: TicketsState['strings'] }) {
  const { context, detail, items } = view;
  const byId = new Map(items.map(row => [row.id, row]));
  const prefixCounts = new Map<string, number>();
  for (const { id } of items) {
    const prefix = id.slice(0, 8);
    prefixCounts.set(prefix, (prefixCounts.get(prefix) ?? 0) + 1);
  }
  const open = (id: string) => post({ type: 'ticket_work_items_open', context, id });
  const heading = useRef<HTMLHeadingElement>(null);
  const previous = useRef<string | null>(null);
  const rows = useRef(new Map<string, HTMLButtonElement>());
  const detailId = detail?.id ?? null;
  useEffect(() => {
    if (detailId) heading.current?.focus();
    else if (previous.current) rows.current.get(previous.current)?.focus();
    previous.current = detailId;
  }, [detailId]);
  const error = view.error ?? detail?.error;
  const links = detail?.definition?.links ?? [];
  return (
    <div className="flex h-dvh min-w-0 flex-col overflow-hidden bg-background text-foreground">
      <header className="flex h-12 shrink-0 items-center justify-between gap-2 border-b border-border px-3">
        {detail ? (
          <Button size="sm" variant="ghost" icon={<ChevronLeft />} onClick={() => post({ type: 'ticket_work_items_close', context })}>
            {words.workItemsTitle}
          </Button>
        ) : <h1 className="min-w-0 truncate text-sm font-semibold">{words.workItemsTitle}</h1>}
        <Button size="sm" variant="ghost" icon={<RefreshCw />} onClick={() => post({ type: 'ticket_work_items_refresh', context })}>
          {words.workItemsRefresh}
        </Button>
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto px-4 py-4">
        {error && <Notice variant="destructive"><Notice.Message>{error}</Notice.Message></Notice>}
        {!detail ? (
          <ul className="divide-y divide-border">
            {!items.length && !error && <li className="text-sm text-muted-foreground">{words.workItemsEmpty}</li>}
            {items.map(row => {
              const diagnostic = row.divergent ? words.workItemsDivergent : row.locations.some(location => location.error) ? words.workItemsRepair : null;
              const prefix = row.id.slice(0, 8);
              const label = prefixCounts.get(prefix) === 1 ? prefix : row.id;
              return (
                <li key={row.id}>
                  <button type="button" data-work-item={row.id} ref={node => { if (node) rows.current.set(row.id, node); else rows.current.delete(row.id); }}
                    onClick={() => open(row.id)} className="flex min-h-11 w-full items-center gap-2 rounded px-1 py-2 text-left hover:bg-fill-subtle focus-visible:outline-2 focus-visible:outline-border-focus">
                    <span className="min-w-0 flex-1">
                      <span className="block break-all text-xs text-muted-foreground" title={row.id}>{row.key ? `${row.key} · ${label}` : row.id}</span>
                      <span className="block break-words text-sm font-medium">{diagnostic ?? row.title}</span>
                    </span>
                    {row.kind && <Badge variant="neutral" emphasis="subtle" size="sm">{row.kind}</Badge>}
                    <ChevronRight className="size-4 shrink-0 text-muted-foreground" aria-hidden />
                  </button>
                </li>
              );
            })}
          </ul>
        ) : (
          <article className="space-y-4">
            <Badge variant="neutral" emphasis="subtle" size="sm">{words.workItemsReadOnly}</Badge>
            <h1 ref={heading} tabIndex={-1} className="break-words text-lg font-semibold focus-visible:outline-2 focus-visible:outline-border-focus">
              {detail.definition?.title ?? (byId.get(detail.id)?.divergent ? words.workItemsDivergent : words.workItemsRepair)}
            </h1>
            <p className="break-all font-mono text-xs text-muted-foreground">{detail.definition?.key ? `${detail.definition.key} · ` : ''}{detail.id}</p>
            {detail.definition?.description && <p className="whitespace-pre-wrap break-words text-sm">{detail.definition.description}</p>}
            {links.length ? <ul className="space-y-1 text-sm">
              {links.map((link, i) => <li key={`${link.rel}/${link.id}/${i}`} className="break-words">
                {link.rel}: {byId.has(link.id) ? <button type="button" className="underline" onClick={() => open(link.id)}>{byId.get(link.id)?.key ?? link.id}</button> : <code>{link.id}</code>}
              </li>)}
            </ul> : null}
            <section className="space-y-2">
              <h2 className="text-sm font-semibold">{words.workItemsLocations}</h2>
              <ul className="space-y-1 border-t border-border pt-2">
                {detail.locations.map(location => <li key={`${location.reference}/${location.tip}`}>
                  <p className="break-all font-mono text-xs">{location.reference}</p>
                  <p className="break-all font-mono text-xs text-muted-foreground">{location.tip}</p>
                  {location.error && <p className="break-words text-xs">{location.error}</p>}
                </li>)}
              </ul>
            </section>
            {detail.definition && <section className="space-y-2">
              <h2 className="text-sm font-semibold">{words.activity}</h2>
              <ul className="divide-y divide-border border-t border-border">
                {detail.events.map((event, i) => <li key={i} className="space-y-1 py-2">
                  <p className="break-words text-xs text-muted-foreground">{event.actor} · {event.type}</p>
                  {event.provenance === 'reported_unverified' && <p className="text-xs">{words.workItemsUnverified}</p>}
                  {event.text && <p className="whitespace-pre-wrap break-words text-sm">{event.text}</p>}
                </li>)}
              </ul>
            </section>}
          </article>
        )}
      </div>
    </div>
  );
}
