import type { Selection, Template, VaultBundle } from "@/lib/types";
import {
  formatMonthRange,
  groupEntriesWithHighlights,
} from "@/lib/cv-helpers";
import { cn } from "@/lib/utils";

interface MiniCvPaperProps {
  vault: VaultBundle | null;
  selection: Selection;
  template?: Template | null;
  compact?: boolean;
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
  className,
}: MiniCvPaperProps) {
  const profile = vault?.profile ?? null;
  const resolvedEntries = groupEntriesWithHighlights(vault, selection);
  const selectedSkills = (vault?.skills ?? []).filter((s) =>
    selection.skill_ids.includes(s.id)
  );
  const educationEntries = (vault?.entries ?? []).filter(
    (e) => e.kind === "education" && !e.archived_at
  );

  const isTwoPage = (template?.page_target ?? 1) >= 2;

  return (
    <div
      className={cn(
        "rounded-md border border-border bg-[var(--paper-soft)] text-foreground shadow-[0_8px_28px_rgba(48,47,44,0.09),0_1px_3px_rgba(48,47,44,0.05)]",
        compact ? "p-5 text-[11px] leading-[1.45]" : "p-7 text-[12px] leading-[1.5]",
        className
      )}
    >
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

      {/* Selected Experience & Verbatim Highlights */}
      <section className="mt-3.5">
        <h4 className="font-mono text-[9.5px] font-semibold uppercase tracking-[0.12em] text-[var(--accent-text)]">
          Selected Experience
        </h4>
        {resolvedEntries.length === 0 ? (
          <p className="mt-1.5 italic text-muted-foreground">
            Toggle entries and highlights on the left to populate your CV.
          </p>
        ) : (
          <div className={cn("mt-1.5 flex flex-col", isTwoPage ? "gap-3.5" : "gap-2.5")}>
            {resolvedEntries.map(({ entry, highlights }) => (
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
                      <li key={hl.id}>{hl.body}</li>
                    ))}
                  </ul>
                )}
              </div>
            ))}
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
