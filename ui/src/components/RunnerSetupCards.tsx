import { useState } from "react";
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  Copy,
  Loader2,
  Plug,
  RefreshCw,
  Terminal,
  XCircle,
} from "lucide-react";
import { toast } from "sonner";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import type { RunnerHealth, RunnerKind, RunnersStatus } from "@/lib/types";
import { cn } from "@/lib/utils";

interface RunnerMeta {
  id: RunnerKind;
  title: string;
  shortName: string;
  installCmd: string;
  installLabel: string;
  authHint: string;
}

const RUNNER_META: readonly RunnerMeta[] = [
  {
    id: "claude",
    title: "Claude Code",
    shortName: "Claude",
    installCmd: "npm install -g @anthropic-ai/claude-code",
    installLabel: "Install CLI",
    authHint: "Run claude in your terminal to sign in, then click Re-check.",
  },
  {
    id: "agy",
    title: "Antigravity (agy)",
    shortName: "agy",
    installCmd: "agy --version",
    installLabel: "Verify CLI on PATH",
    authHint:
      "Install Antigravity CLI, run agy in your terminal to sign in, then click Re-check.",
  },
] as const;

export function getRunnerStateKind(
  health: RunnerHealth | undefined
): "ready" | "rate_limited" | "unavailable" | "unknown" {
  if (!health) return "unknown";
  if (!health.available) return "unavailable";
  if (health.rate_limited) return "rate_limited";
  return "ready";
}

interface RunnerSetupCardsProps {
  runnersStatus: RunnersStatus | null;
  activeRunner: RunnerKind;
  isChecking: boolean;
  installingRunner: RunnerKind | null;
  onRecheck: () => Promise<void>;
  onInstallMcp: (runner: RunnerKind) => Promise<void>;
  onSelectRunner: (runner: RunnerKind) => Promise<void>;
  compact?: boolean;
}

export function RunnerSetupCards({
  runnersStatus,
  activeRunner,
  isChecking,
  installingRunner,
  onRecheck,
  onInstallMcp,
  onSelectRunner,
  compact = false,
}: RunnerSetupCardsProps) {
  const [copiedId, setCopiedId] = useState<RunnerKind | null>(null);

  async function handleCopyCommand(meta: RunnerMeta) {
    try {
      await navigator.clipboard.writeText(meta.installCmd);
      setCopiedId(meta.id);
      toast.success(`Copied ${meta.shortName} command`);
      window.setTimeout(() => {
        setCopiedId((prev) => (prev === meta.id ? null : prev));
      }, 1800);
    } catch {
      toast.error("Could not copy to clipboard");
    }
  }

  return (
    <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
      {RUNNER_META.map((meta) => {
        const health = runnersStatus?.[meta.id];
        const stateKind = getRunnerStateKind(health);
        const isActive = activeRunner === meta.id;
        const isInstalling = installingRunner === meta.id;

        return (
          <div
            key={meta.id}
            className={cn(
              "flex flex-col justify-between gap-3.5 rounded-lg border bg-card transition-colors",
              compact ? "p-4" : "p-4.5",
              isActive
                ? "border-[var(--accent-border)] shadow-[0_4px_16px_rgba(48,47,44,0.06)]"
                : "border-border"
            )}
          >
            <div className="flex flex-col gap-3">
              {/* Header row: Name + Active + Status Badge */}
              <div className="flex flex-wrap items-start justify-between gap-2">
                <div className="flex flex-col gap-0.5">
                  <div className="flex items-center gap-2">
                    <h3 className="font-serif text-[16px] font-semibold leading-tight text-foreground">
                      {meta.title}
                    </h3>
                    {isActive && (
                      <Badge variant="accent" className="text-[10px]">
                        Active
                      </Badge>
                    )}
                  </div>
                  <p className="font-mono text-[11px] text-muted-foreground">
                    {health?.version
                      ? health.version
                      : stateKind === "unavailable"
                        ? "CLI not detected on PATH"
                        : "Checking version…"}
                  </p>
                </div>

                {/* Availability Status Badge */}
                {stateKind === "ready" && (
                  <span className="inline-flex items-center gap-1 rounded-full border border-[var(--success-border)] bg-[var(--success-bg)] px-2.5 py-0.5 font-mono text-[10.5px] font-semibold uppercase tracking-wide text-[var(--success-text)]">
                    <CheckCircle2 className="size-3" />
                    Ready
                  </span>
                )}
                {stateKind === "rate_limited" && (
                  <span className="inline-flex items-center gap-1 rounded-full border border-[var(--warning-border)] bg-[var(--warning-bg)] px-2.5 py-0.5 font-mono text-[10.5px] font-semibold uppercase tracking-wide text-[var(--warning-text)]">
                    <AlertTriangle className="size-3" />
                    Rate-limited
                  </span>
                )}
                {stateKind === "unavailable" && (
                  <span className="inline-flex items-center gap-1 rounded-full border border-[var(--danger-border)] bg-[var(--danger-bg)] px-2.5 py-0.5 font-mono text-[10.5px] font-semibold uppercase tracking-wide text-[var(--danger-text)]">
                    <XCircle className="size-3" />
                    Not Installed
                  </span>
                )}
                {stateKind === "unknown" && (
                  <span className="inline-flex items-center gap-1 rounded-full border border-border bg-secondary px-2.5 py-0.5 font-mono text-[10.5px] font-semibold uppercase tracking-wide text-muted-foreground">
                    <Loader2 className="size-3 animate-spin" />
                    Checking
                  </span>
                )}
              </div>

              {/* Binary path & MCP status row */}
              <div className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-border/80 bg-secondary/55 px-3 py-2 text-[11.5px]">
                <div className="flex min-w-0 items-center gap-1.5 font-mono text-muted-foreground">
                  <Terminal className="size-3.5 shrink-0" />
                  <span
                    className="truncate"
                    title={health?.resolved_path ?? "Not resolved"}
                  >
                    {health?.resolved_path ?? "Not found on PATH"}
                  </span>
                </div>
                <span
                  className={cn(
                    "inline-flex shrink-0 items-center gap-1 rounded-full border px-2 py-0.5 font-mono text-[10px] font-semibold uppercase tracking-wide",
                    health?.mcp_installed
                      ? "border-[var(--success-border)] bg-[var(--success-bg)] text-[var(--success-text)]"
                      : "border-border bg-card text-muted-foreground"
                  )}
                >
                  <Plug className="size-2.5" />
                  {health?.mcp_installed ? "MCP Registered" : "MCP Pending"}
                </span>
              </div>

              {/* Error / rate-limit notice */}
              {health?.error && (
                <div
                  className={cn(
                    "flex items-start gap-2 rounded-md border px-3 py-2 text-[11.5px]",
                    stateKind === "rate_limited"
                      ? "border-[var(--warning-border)] bg-[var(--warning-bg)] text-[var(--warning-text)]"
                      : "border-[var(--danger-border)] bg-[var(--danger-bg)] text-[var(--danger-text)]"
                  )}
                >
                  <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
                  <span className="leading-snug">{health.error}</span>
                </div>
              )}

              {/* Setup / Auth Instructions */}
              <div className="flex flex-col gap-1.5">
                <div className="flex items-center justify-between gap-2 rounded-md border border-border bg-secondary/40 px-2.5 py-1.5">
                  <div className="min-w-0">
                    <span className="block font-mono text-[9.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                      {meta.installLabel}
                    </span>
                    <code className="block truncate font-mono text-[11px] text-foreground">
                      {meta.installCmd}
                    </code>
                  </div>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="h-7 shrink-0 px-2 text-[11px]"
                    onClick={() => void handleCopyCommand(meta)}
                  >
                    {copiedId === meta.id ? (
                      <Check className="size-3.5 text-[var(--success)]" />
                    ) : (
                      <Copy className="size-3.5" />
                    )}
                    {copiedId === meta.id ? "Copied" : "Copy"}
                  </Button>
                </div>
                <p className="text-[11.5px] leading-snug text-muted-foreground">
                  {meta.authHint}
                </p>
              </div>
            </div>

            {/* Action buttons: Re-check, Register MCP, Set Active */}
            <div className="flex flex-wrap items-center gap-2 border-t border-border/60 pt-3">
              <Button
                type="button"
                variant="secondary"
                size="sm"
                className="h-8 text-xs"
                disabled={isChecking}
                onClick={() => void onRecheck()}
              >
                {isChecking ? (
                  <Loader2 className="size-3.5 animate-spin" />
                ) : (
                  <RefreshCw className="size-3.5" />
                )}
                Re-check
              </Button>

              <Button
                type="button"
                variant="secondary"
                size="sm"
                className="h-8 text-xs"
                disabled={isInstalling || !health?.available}
                onClick={() => void onInstallMcp(meta.id)}
              >
                {isInstalling ? (
                  <Loader2 className="size-3.5 animate-spin" />
                ) : (
                  <Plug className="size-3.5" />
                )}
                {health?.mcp_installed ? "Re-register MCP" : "Register MCP"}
              </Button>

              <Button
                type="button"
                variant={isActive ? "outline" : "default"}
                size="sm"
                className="ml-auto h-8 text-xs"
                disabled={isActive}
                onClick={() => void onSelectRunner(meta.id)}
              >
                {isActive ? (
                  <>
                    <Check className="size-3.5" />
                    Active
                  </>
                ) : (
                  "Set Active"
                )}
              </Button>
            </div>
          </div>
        );
      })}
    </div>
  );
}
