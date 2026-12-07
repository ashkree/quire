import { useEffect, useRef, useState } from "react";
import type { Selection, Template, VaultBundle } from "@/lib/types";
import {
  formatMonthRange,
  groupEntriesWithHighlights,
} from "@/lib/cv-helpers";
import { cn } from "@/lib/utils";

// A4 aspect ratio (297mm / 210mm) matching embedded Typst templates (`paper: "a4"`).
const A4_HEIGHT_TO_WIDTH = 297 / 210;
const PAGE_OVERFLOW_TOLERANCE_PX = 18;

interface MiniCvPaperProps {
  vault: VaultBundle | null;
  selection: Selection;
  template?: Template | null;
  compact?: boolean;
  showPageBreaks?: boolean;
  onApproxPageCountChange?: (pages: number) => void;
  className?: string;
}

/**
 * Tactile HTML/CSS paper sheet preview of the live CV selection.
 * Used in Create Step 2 (Live Mini CV Preview) and Create Step 3
 * (fallback when rendered PDF PNGs are not available in browser mock mode).
 * Strictly uses Paper & Notes semantic tokens (zero pure white / pure black).
 */
export function MiniCvPaper({
  vault,
  selection,
  template,
  compact = false,
  showPageBreaks = true,
  onApproxPageCountChange,
  className,
}: MiniCvPaperProps) {
  const sheetRef = useRef<HTMLDivElement | null>(null);
  const [sheetMetrics, setSheetMetrics] = useState<{
    pageHeight: number;
    approxPages: number;
  }>({ pageHeight: 560, approxPages: 1 });

  const profile = vault?.profile ?? null;
  const resolvedEntries = groupEntriesWithHighlights(vault, selection);
  const selectedSkills = (vault?.skills ?? []).filter((s) =>
    selection.skill_ids.includes(s.id)
  );
  const educationEntries = (vault?.entries ?? []).filter(
    (e) => e.kind === "education" && !e.archived_at
  );

  const isTwoPage = (template?.page_target ?? 1) >= 2;

  useEffect(() => {
    const el = sheetRef.current;
    if (!el) return;

    const measure = () => {
      const width = el.clientWidth;
      const height = el.scrollHeight;
      if (width <= 0 || height <= 0) return;

      const pageHeight = Math.max(
        compact ? 460 : 560,
        Math.round(width * A4_HEIGHT_TO_WIDTH)
      );
      const effectiveHeight = Math.max(0, height - PAGE_OVERFLOW_TOLERANCE_PX);
      const approxPages = Math.max(1, Math.ceil(effectiveHeight / pageHeight));

      setSheetMetrics((prev) =>
        prev.pageHeight === pageHeight && prev.approxPages === approxPages
          ? prev
          : { pageHeight, approxPages }
      );
    };

    measure();

    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [compact, selection, template?.page_target, vault]);

  useEffect(() => {
    onApproxPageCountChange?.(sheetMetrics.approxPages);
  }, [onApproxPageCountChange, sheetMetrics.approxPages]);

  const breakPageNumbers =
    showPageBreaks && sheetMetrics.approxPages > 1
      ? Array.from({ length: sheetMetrics.approxPages - 1 }, (_, i) => i + 2)
      : [];

  return (
    <div
      ref={sheetRef}
      className={cn(
        "relative rounded-md border border-border bg-[var(--paper-soft)] text-foreground shadow-[0_8px_28px_rgba(48,47,44,0.09),0_1px_3px_rgba(48,47,44,0.05)]",
        compact
          ? "p-5 text-[11px] leading-[1.45]"
          : "p-7 text-[12px] leading-[1.5]",
        className
      )}
    >
      {/* Approximate A4 page-break indicators when content exceeds ~1 page */}
      {breakPageNumbers.map((pageNum) => (
        <div
          key={pageNum}
          aria-hidden="true"
          style={{ top: `${(pageNum - 1) * sheetMetrics.pageHeight}px` }}
          className="pointer-events-none absolute inset-x-0 z-10 flex -translate-y-1/2 items-center gap-2 px-2"
        >
          <div className="h-px flex-1 border-t-2 border-dashed border-[var(--warning)]/70" />
          <span className="rounded-full border border-[var(--warning-border)] bg-[var(--warning-bg)] px-2.5 py-0.5 font-mono text-[9.5px] font-semibold tracking-tight text-[var(--warning-text)] shadow-xs">
            Page {pageNum} break (approx.)
          </span>
          <div className="h-px flex-1 border-t-2 border-dashed border-[var(--warning)]/70" />
        </div>
      ))}

      {/* Header */}
      <div className="border-b border-border/90 pb-3">
        <div className="flex items-baseline justify-between gap-2">
          <h3
            className={cn(
              "font-serif font-semibold tracking-tight text-foreground",
              compact ? "text-[17px]" : "text-[21px]"
            )}
          >
            {profile?.full_name || "Your Name"}
          </h3>
          {template && (
            <span className="font-mono text-[9.5px] uppercase tracking-wider text-muted-foreground">
              {template.name} · {template.page_target}p
            </span>
          )}
        </div>
        {profile?.headline && (
          <p className="mt-0.5 text-[10.5px] font-medium text-[var(--ink-secondary)]">
            {profile.headline}
          </p>
        )}
        <div className="mt-1.5 flex flex-wrap items-center gap-x-2.5 gap-y-0.5 font-mono text-[9.5px] text-muted-foreground">
          {profile?.location && <span>{profile.location}</span>}
          {profile?.email && <span>· {profile.email}</span>}
          {profile?.phone && <span>· {profile.phone}</span>}
          {(vault?.links ?? []).slice(0, 2).map((link) => (
            <span key={link.id}>· {link.label}</span>
          ))}
        </div>
      </div>

      {/* Tailored Summary */}
      {selection.summary.trim() && (
        <section className="mt-3">
          <h4 className="font-mono text-[9.5px] font-semibold uppercase tracking-[0.12em] text-[var(--accent-text)]">
            Summary
          </h4>
          <p className="mt-1 text-[var(--ink-secondary)]">
            {selection.summary}
          </p>
        </section>
      )}

      {/* Selected Experience & Highlights */}
      <section className="mt-3.5">
        <h4 className="font-mono text-[9.5px] font-semibold uppercase tracking-[0.12em] text-[var(--accent-text)]">
          Selected Experience
        </h4>
        {resolvedEntries.length === 0 ? (
          <p className="mt-1.5 italic text-muted-foreground">
            Toggle entries and highlights on the left to populate your CV.
          </p>
        ) : (
          <div
            className={cn(
              "mt-1.5 flex flex-col",
              isTwoPage ? "gap-3.5" : "gap-2.5"
            )}
          >
            {resolvedEntries.map(({ entry, highlights }) => {
              const selEntry = selection.entries.find(
                (e) => e.entry_id === entry.id
              );
              return (
                <div key={entry.id}>
                  <div className="flex items-baseline justify-between gap-2">
                    <p className="font-serif text-[12px] font-semibold text-foreground">
                      {entry.title}
                      {entry.organisation ? (
                        <span className="font-sans text-[11px] font-normal text-[var(--ink-secondary)]">
                          {" "}
                          — {entry.organisation}
                        </span>
                      ) : null}
                    </p>
                    <span className="shrink-0 font-mono text-[9.5px] text-muted-foreground">
                      {formatMonthRange(entry.start_month, entry.end_month)}
                    </span>
                  </div>
                  {highlights.length > 0 && (
                    <ul className="mt-1 list-disc space-y-1 pl-4 text-[var(--ink-secondary)]">
                      {highlights.map((hl) => (
                        <li key={hl.id}>
                          {selEntry?.highlight_overrides?.[hl.id]?.trim() ||
                            hl.body}
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* Education (if present in vault) */}
      {educationEntries.length > 0 && (
        <section className="mt-3.5">
          <h4 className="font-mono text-[9.5px] font-semibold uppercase tracking-[0.12em] text-[var(--accent-text)]">
            Education
          </h4>
          <div className="mt-1 flex flex-col gap-1">
            {educationEntries.map((edu) => (
              <div
                key={edu.id}
                className="flex items-baseline justify-between gap-2"
              >
                <span className="font-medium text-foreground">
                  {edu.title}
                  {edu.organisation ? (
                    <span className="font-normal text-[var(--ink-secondary)]">
                      {" "}
                      · {edu.organisation}
                    </span>
                  ) : null}
                </span>
                <span className="shrink-0 font-mono text-[9.5px] text-muted-foreground">
                  {formatMonthRange(edu.start_month, edu.end_month)}
                </span>
              </div>
            ))}
          </div>
        </section>
      )}

      {/* Skills */}
      {selectedSkills.length > 0 && (
        <section className="mt-3.5 border-t border-border/70 pt-2.5">
          <h4 className="font-mono text-[9.5px] font-semibold uppercase tracking-[0.12em] text-[var(--accent-text)]">
            Skills
          </h4>
          <p className="mt-1 text-[var(--ink-secondary)]">
            {selectedSkills.map((s) => s.name).join(" · ")}
          </p>
        </section>
      )}
    </div>
  );
}
