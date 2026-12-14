import { useId, useLayoutEffect, useRef } from 'react';
import type { ReactNode } from 'react';
import { Button } from '@/ds/components/Button';
import { post } from '../host';

type Action = { label: string; run: () => void; disabled?: boolean };

/** The main-area frame shared by reviews. Only the body scrolls. */
export function WorkItemsReview({ title, children, primary, back, decline }: {
  title: string; children: ReactNode; primary?: Action; back?: Action; decline?: Action;
}) {
  const heading = useRef<HTMLHeadingElement>(null);
  const label = useId();
  useLayoutEffect(() => {
    const previous = document.activeElement;
    heading.current?.focus();
    post({ type: 'ticket_work_items_review_open', open: true });
    return () => {
      post({ type: 'ticket_work_items_review_open', open: false });
      if (previous instanceof HTMLElement) requestAnimationFrame(() => previous.focus());
    };
  }, []);

  return <form data-work-items-review role="dialog" aria-modal="true" aria-labelledby={label}
    className="flex h-full min-h-0 flex-col bg-background text-foreground"
    onKeyDown={event => {
      if (event.key === 'Escape' && back && !back.disabled) {
        event.preventDefault();
        back.run();
      }
    }}
    onSubmit={event => {
      event.preventDefault();
      if (primary && !primary.disabled) primary.run();
    }}>
    <header className="shrink-0 border-b border-border px-5 py-3">
      <h1 ref={heading} id={label} tabIndex={-1} className="break-words text-lg font-semibold">{title}</h1>
    </header>
    <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">{children}</div>
    <footer className="flex shrink-0 flex-wrap items-center gap-2 border-t border-border bg-card px-5 py-3">
      {back && <Button type="button" variant="ghost" disabled={back.disabled} onClick={back.run}>{back.label}</Button>}
      {decline && <Button type="button" variant="secondary" disabled={decline.disabled} onClick={decline.run}>{decline.label}</Button>}
      {primary && <Button type="submit" className="ms-auto" aria-disabled={primary.disabled}>{primary.label}</Button>}
    </footer>
  </form>;
}
