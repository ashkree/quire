import { useEffect, useState } from "react";
import {
  Activity,
  AlertTriangle,
  Check,
  CheckCircle2,
  Compass,
  Loader2,
  RefreshCw,
  Stethoscope,
  XCircle,
} from "lucide-react";
import { toast } from "sonner";

import { RunnerSetupCards } from "@/components/RunnerSetupCards";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Separator } from "@/components/ui/separator";
import { Switch } from "@/components/ui/switch";
import { api } from "@/lib/api";
import type {
  DoctorReport,
  RunnerKind,
  RunnerUsage,
  RunnersStatus,
  RunnersUsage,
  Settings,
} from "@/lib/types";
import { cn } from "@/lib/utils";

interface SettingsScreenProps {
  settings: Settings | null;
  runner: RunnerKind;
  runnersStatus: RunnersStatus | null;
  runnersUsage: RunnersUsage | null;
  isCheckingRunners: boolean;
  installingMcpRunner: RunnerKind | null;
  onSelectRunner: (runner: RunnerKind) => Promise<void>;
  onRecheckRunners: () => Promise<void>;
  onRefreshUsage: () => Promise<void>;
  onInstallMcp: (runner: RunnerKind) => Promise<void>;
  onOpenOnboarding: () => void;
  onSettingsSaved: (next: Settings) => void;
  onRecordActivity: (
    label: string,
    detail: string,
    target: "create" | "profile" | "applications" | "settings"
  ) => void;
}

function formatUsd(amount: number): string {
  return `$${amount.toFixed(2)}`;
}

function formatLastRun(iso: string | null): string {
  if (!iso) return "No runs yet";
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) return iso;
  return parsed.toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function RunnerUsageRow({
  label,
  usage,
  budgetCap,
  isActive,
}: {
  label: string;
  usage: RunnerUsage | undefined;
  budgetCap: number;
  isActive: boolean;
}) {
  const effectiveCap = Math.max(0.05, usage?.max_budget_usd ?? budgetCap);
  const spendToday = usage?.cost_today_usd ?? 0;
  const pct = Math.min(100, Math.round((spendToday / effectiveCap) * 100));
  const isRateLimited = usage?.is_rate_limited ?? false;

  const barTone =
    isRateLimited || pct >= 95
      ? "bg-[var(--destructive)]"
      : pct >= 70
        ? "bg-[var(--warning)]"
        : "bg-[var(--success)]";

  return (
    <div className="flex flex-col gap-3 rounded-lg border border-border bg-secondary/45 p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <span className="font-serif text-[15px] font-semibold text-foreground">
            {label}
          </span>
          {isActive && (
            <Badge variant="accent" className="text-[10px]">
              Active
            </Badge>
          )}
        </div>
        {isRateLimited ? (
          <span className="inline-flex items-center gap-1 rounded-full border border-[var(--warning-border)] bg-[var(--warning-bg)] px-2.5 py-0.5 font-mono text-[10px] font-semibold uppercase tracking-wide text-[var(--warning-text)]">
            <AlertTriangle className="size-3" />
            Rate-limited
          </span>
        ) : (
          <span className="font-mono text-[11px] text-muted-foreground">
            Last run: {formatLastRun(usage?.last_run_at ?? null)}
          </span>
        )}
      </div>

      {/* Runs & Spend grid */}
      <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-4">
        <div className="rounded-md border border-border/75 bg-card px-3 py-2">
          <p className="font-mono text-[10px] uppercase tracking-wider text-muted-foreground">
            Runs (Today / 7d / All)
          </p>
          <p className="mt-0.5 font-mono text-[13px] font-semibold text-foreground">
            {usage?.runs_today ?? 0} / {usage?.runs_7d ?? 0} /{" "}
            {usage?.runs_total ?? 0}
          </p>
        </div>
        <div className="rounded-md border border-border/75 bg-card px-3 py-2">
          <p className="font-mono text-[10px] uppercase tracking-wider text-muted-foreground">
            Spend Today
          </p>
          <p className="mt-0.5 font-mono text-[13px] font-semibold text-foreground">
            {formatUsd(usage?.cost_today_usd ?? 0)}
          </p>
        </div>
        <div className="rounded-md border border-border/75 bg-card px-3 py-2">
          <p className="font-mono text-[10px] uppercase tracking-wider text-muted-foreground">
            Spend 7d / Total
          </p>
          <p className="mt-0.5 font-mono text-[13px] font-semibold text-foreground">
            {formatUsd(usage?.cost_7d_usd ?? 0)} /{" "}
            {formatUsd(usage?.cost_total_usd ?? 0)}
          </p>
        </div>
        <div className="rounded-md border border-border/75 bg-card px-3 py-2">
          <p className="font-mono text-[10px] uppercase tracking-wider text-muted-foreground">
            Per-Run Cap
          </p>
          <p className="mt-0.5 font-mono text-[13px] font-semibold text-foreground">
            {formatUsd(effectiveCap)}
          </p>
        </div>
      </div>

      {/* Visual budget bar */}
      <div className="flex flex-col gap-1.5">
        <div className="flex items-center justify-between font-mono text-[10.5px] text-muted-foreground">
          <span>Today&apos;s spend vs. per-run cap</span>
          <span>
            {formatUsd(spendToday)} / {formatUsd(effectiveCap)} ({pct}%)
          </span>
        </div>
        <div className="h-2 w-full overflow-hidden rounded-full bg-muted">
          <div
            className={cn("h-full rounded-full transition-all duration-300", barTone)}
            style={{ width: `${pct}%` }}
          />
        </div>
      </div>

      {/* Recent error or rate-limit detail */}
      {usage?.last_error && (
        <div
          className={cn(
            "flex items-start gap-2 rounded-md border px-3 py-2 text-[11.5px]",
            isRateLimited
              ? "border-[var(--warning-border)] bg-[var(--warning-bg)] text-[var(--warning-text)]"
              : "border-[var(--danger-border)] bg-[var(--danger-bg)] text-[var(--danger-text)]"
          )}
        >
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
          <span className="font-mono text-[11px] leading-snug">
            {usage.last_error}
          </span>
        </div>
      )}
    </div>
  );
}

export function SettingsScreen({
  settings,
  runner,
  runnersStatus,
  runnersUsage,
  isCheckingRunners,
  installingMcpRunner,
  onSelectRunner,
  onRecheckRunners,
  onRefreshUsage,
  onInstallMcp,
  onOpenOnboarding,
  onSettingsSaved,
  onRecordActivity,
}: SettingsScreenProps) {
  const [selectedRunner, setSelectedRunner] = useState<RunnerKind>(runner);
  const [model, setModel] = useState(settings?.agent.model ?? "");
  const [claudePath, setClaudePath] = useState(
    settings?.agent.claude_path ?? ""
  );
  const [agyPath, setAgyPath] = useState(settings?.agent.agy_path ?? "");
  const [timeoutSecs, setTimeoutSecs] = useState(
    String(settings?.agent.timeout_secs ?? 300)
  );
  const [maxBudgetUsd, setMaxBudgetUsd] = useState(
    String(settings?.agent.max_budget_usd ?? 1.0)
  );
  const [useBare, setUseBare] = useState(settings?.agent.use_bare ?? false);
  const [exportDir, setExportDir] = useState(settings?.export.dir ?? "");
  const [exportFilename, setExportFilename] = useState(
    settings?.export.filename ?? "{full_name} - {company} - {role}.pdf"
  );
  const [useJina, setUseJina] = useState(settings?.intake.use_jina ?? false);

  const [isSaving, setIsSaving] = useState(false);
  const [isRefreshingUsage, setIsRefreshingUsage] = useState(false);
  const [doctorReport, setDoctorReport] = useState<DoctorReport | null>(null);
  const [isRunningDoctor, setIsRunningDoctor] = useState(false);

  // Keep synced with left-rail driver pill & reloaded settings
  useEffect(() => {
    setSelectedRunner(runner);
  }, [runner]);

  useEffect(() => {
    if (!settings) return;
    setSelectedRunner(settings.agent.runner);
    setModel(settings.agent.model ?? "");
    setClaudePath(settings.agent.claude_path ?? "");
    setAgyPath(settings.agent.agy_path ?? "");
    setTimeoutSecs(String(settings.agent.timeout_secs));
    setMaxBudgetUsd(String(settings.agent.max_budget_usd));
    setUseBare(settings.agent.use_bare);
    setExportDir(settings.export.dir ?? "");
    setExportFilename(settings.export.filename);
    setUseJina(settings.intake.use_jina);
  }, [settings]);

  async function handleRunnerChange(next: RunnerKind) {
    setSelectedRunner(next);
    await onSelectRunner(next);
  }

  async function handleSaveSettings() {
    const parsedTimeout = Math.max(10, Number(timeoutSecs) || 300);
    const parsedBudget = Math.max(0.05, Number(maxBudgetUsd) || 1.0);

    const payload: Settings = {
      agent: {
        runner: selectedRunner,
        claude_path: claudePath.trim() || null,
        agy_path: agyPath.trim() || null,
        model: model.trim() || null,
        timeout_secs: parsedTimeout,
        max_budget_usd: parsedBudget,
        use_bare: useBare,
      },
      intake: {
        use_jina: useJina,
      },
      export: {
        dir: exportDir.trim() || null,
        filename:
          exportFilename.trim() || "{full_name} - {company} - {role}.pdf",
      },
    };

    setIsSaving(true);
    try {
      const saved = await api.saveSettings(payload);
      onSettingsSaved(saved);
      void onRefreshUsage();
      onRecordActivity(
        "Saved settings",
        `Runner: ${saved.agent.runner}, timeout: ${saved.agent.timeout_secs}s`,
        "settings"
      );
      toast.success("Settings saved");
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to save settings"
      );
    } finally {
      setIsSaving(false);
    }
  }

  async function handleRefreshUsageClick() {
    setIsRefreshingUsage(true);
    try {
      await onRefreshUsage();
      toast.success("Usage statistics refreshed");
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to refresh usage stats"
      );
    } finally {
      setIsRefreshingUsage(false);
    }
  }

  async function handleRunDoctor() {
    setIsRunningDoctor(true);
    try {
      const report = await api.runDoctor();
      setDoctorReport(report);
      if (report.ok) {
        toast.success("Doctor checks passed");
      } else {
        toast.warning("Doctor found one or more issues");
      }
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to run doctor checks"
      );
    } finally {
      setIsRunningDoctor(false);
    }
  }

  const parsedBudgetCap = Math.max(0.05, Number(maxBudgetUsd) || 1.0);

  return (
    <div className="flex flex-col gap-5">
      {/* Header with Launch Setup Guide */}
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="flex flex-col gap-0.5">
          <h1 className="font-serif text-[23px] leading-tight font-semibold tracking-[-0.015em] text-foreground">
            Settings
          </h1>
          <p className="text-[13px] text-muted-foreground">
            Set up local AI runners, monitor usage &amp; budget caps, configure
            exports, and run diagnostics.
          </p>
        </div>
        <Button
          type="button"
          variant="secondary"
          size="sm"
          onClick={onOpenOnboarding}
        >
          <Compass className="size-4" />
          Launch Setup Guide
        </Button>
      </div>

      {/* Runner Setup & Availability Cards */}
      <Card>
        <CardHeader className="flex flex-row flex-wrap items-start justify-between gap-3">
          <div>
            <CardTitle>Runner Setup &amp; Availability</CardTitle>
            <CardDescription>
              Quire runs local CLI agents with zero cloud keys. Check binary
              availability and register Quire&apos;s MCP server in one click.
            </CardDescription>
          </div>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={isCheckingRunners}
            onClick={() => void onRecheckRunners()}
          >
            {isCheckingRunners ? (
              <Loader2 className="size-3.5 animate-spin" />
            ) : (
              <RefreshCw className="size-3.5" />
            )}
            Re-check All
          </Button>
        </CardHeader>
        <CardContent>
          <RunnerSetupCards
            runnersStatus={runnersStatus}
            activeRunner={selectedRunner}
            isChecking={isCheckingRunners}
            installingRunner={installingMcpRunner}
            onRecheck={onRecheckRunners}
            onInstallMcp={onInstallMcp}
            onSelectRunner={handleRunnerChange}
          />
        </CardContent>
      </Card>

      {/* Main 2-Pane Supporting Layout */}
      <div className="grid grid-cols-1 items-start gap-5 lg:grid-cols-[minmax(0,62%)_minmax(0,38%)]">
        {/* Left Pane: Usage & Limits + Configuration Form */}
        <div className="flex flex-col gap-5">
          {/* Usage & Limits Panel */}
          <Card>
            <CardHeader className="flex flex-row flex-wrap items-start justify-between gap-3">
              <div>
                <CardTitle className="flex items-center gap-2">
                  <Activity className="size-4 text-muted-foreground" />
                  Usage &amp; Limits
                </CardTitle>
                <CardDescription>
                  Local run counts, estimated spend, per-run budget cap, and
                  rate-limit alerts for both runners.
                </CardDescription>
              </div>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                disabled={isRefreshingUsage}
                onClick={() => void handleRefreshUsageClick()}
              >
                {isRefreshingUsage ? (
                  <Loader2 className="size-3.5 animate-spin" />
                ) : (
                  <RefreshCw className="size-3.5" />
                )}
                Refresh
              </Button>
            </CardHeader>
            <CardContent className="flex flex-col gap-3.5">
              <RunnerUsageRow
                label="Claude Code"
                usage={runnersUsage?.claude}
                budgetCap={parsedBudgetCap}
                isActive={selectedRunner === "claude"}
              />
              <RunnerUsageRow
                label="Antigravity (agy)"
                usage={runnersUsage?.agy}
                budgetCap={parsedBudgetCap}
                isActive={selectedRunner === "agy"}
              />
            </CardContent>
          </Card>

          {/* Configuration Form */}
          <Card>
            <CardHeader>
              <CardTitle>Agent &amp; Workspace Configuration</CardTitle>
              <CardDescription>
                Runner selection stays synced with the left-rail{" "}
                <code className="font-mono text-xs">Claude / agy</code>{" "}
                switcher.
              </CardDescription>
            </CardHeader>
            <CardContent className="flex flex-col gap-5">
              <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="set-runner">Active Agent Runner</Label>
                  <Select
                    value={selectedRunner}
                    onValueChange={(v) =>
                      void handleRunnerChange(v as RunnerKind)
                    }
                  >
                    <SelectTrigger id="set-runner">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="claude">
                        Claude (claude CLI)
                      </SelectItem>
                      <SelectItem value="agy">
                        agy (Antigravity CLI)
                      </SelectItem>
                    </SelectContent>
                  </Select>
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="set-model">Model Override (optional)</Label>
                  <Input
                    id="set-model"
                    placeholder="Default runner model"
                    value={model}
                    onChange={(e) => setModel(e.target.value)}
                  />
                </div>
              </div>

              <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="set-claude-path">Claude Binary Path</Label>
                  <Input
                    id="set-claude-path"
                    placeholder="Auto-discover on PATH"
                    value={claudePath}
                    onChange={(e) => setClaudePath(e.target.value)}
                  />
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="set-agy-path">agy Binary Path</Label>
                  <Input
                    id="set-agy-path"
                    placeholder="Auto-discover on PATH"
                    value={agyPath}
                    onChange={(e) => setAgyPath(e.target.value)}
                  />
                </div>
              </div>

              <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="set-timeout">Timeout (seconds)</Label>
                  <Input
                    id="set-timeout"
                    type="number"
                    min={10}
                    max={3600}
                    value={timeoutSecs}
                    onChange={(e) => setTimeoutSecs(e.target.value)}
                  />
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="set-budget">Per-Run Budget Cap (USD)</Label>
                  <Input
                    id="set-budget"
                    type="number"
                    step="0.1"
                    min={0.05}
                    value={maxBudgetUsd}
                    onChange={(e) => setMaxBudgetUsd(e.target.value)}
                  />
                </div>
              </div>

              <div className="flex items-center justify-between gap-4 rounded-md border border-border bg-secondary/60 px-4 py-3">
                <div>
                  <Label htmlFor="set-bare" className="text-xs font-semibold">
                    Use Bare Mode
                  </Label>
                  <p className="text-[11px] text-muted-foreground">
                    Pass <code className="font-mono">--bare</code> to the CLI
                    runner to skip user shell plugins.
                  </p>
                </div>
                <Switch
                  id="set-bare"
                  checked={useBare}
                  onCheckedChange={setUseBare}
                />
              </div>

              <Separator />

              <div className="flex flex-col gap-4">
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="set-export-dir">Export Directory</Label>
                  <Input
                    id="set-export-dir"
                    placeholder="Default: ~/Documents/Quire Exports"
                    value={exportDir}
                    onChange={(e) => setExportDir(e.target.value)}
                  />
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="set-export-filename">
                    Export Filename Pattern
                  </Label>
                  <Input
                    id="set-export-filename"
                    value={exportFilename}
                    onChange={(e) => setExportFilename(e.target.value)}
                  />
                  <p className="font-mono text-[10.5px] text-muted-foreground">
                    Placeholders: {"{full_name}"}, {"{company}"}, {"{role}"}
                  </p>
                </div>
              </div>

              <Separator />

              <div className="flex items-center justify-between gap-4 rounded-md border border-border bg-secondary/60 px-4 py-3">
                <div>
                  <Label htmlFor="set-jina" className="text-xs font-semibold">
                    Enable Jina Reader Fallback
                  </Label>
                  <p className="text-[11px] text-muted-foreground">
                    Use Jina Reader when direct job-posting URL extraction
                    returns sparse HTML.
                  </p>
                </div>
                <Switch
                  id="set-jina"
                  checked={useJina}
                  onCheckedChange={setUseJina}
                />
              </div>
            </CardContent>
            <CardFooter className="justify-end border-t border-border/70 pt-4">
              <Button
                disabled={isSaving}
                onClick={() => void handleSaveSettings()}
              >
                {isSaving ? (
                  <Loader2 className="size-4 animate-spin" />
                ) : (
                  <Check className="size-4" />
                )}
                Save Settings
              </Button>
            </CardFooter>
          </Card>
        </div>

        {/* Right Sticky Supporting Pane: Active Setup Summary & Doctor Checks */}
        <div className="flex flex-col gap-5 lg:sticky lg:top-4">
          <Card>
            <CardHeader>
              <CardTitle>Active Setup Summary</CardTitle>
              <CardDescription>
                Current runtime profile for agent runs and PDF export.
              </CardDescription>
            </CardHeader>
            <CardContent className="flex flex-col gap-2.5 text-xs">
              <div className="flex items-center justify-between">
                <span className="text-muted-foreground">Agent Driver</span>
                <Badge variant="accent">
                  {selectedRunner === "claude" ? "Claude" : "agy"}
                </Badge>
              </div>
              <div className="flex items-center justify-between">
                <span className="text-muted-foreground">Model</span>
                <span className="font-mono text-foreground">
                  {model.trim() || "runner default"}
                </span>
              </div>
              <div className="flex items-center justify-between">
                <span className="text-muted-foreground">Timeout / Budget</span>
                <span className="font-mono text-foreground">
                  {timeoutSecs || "300"}s · ${maxBudgetUsd || "1.0"}
                </span>
              </div>
              <div className="flex items-center justify-between">
                <span className="text-muted-foreground">Jina Intake</span>
                <span className="font-mono text-foreground">
                  {useJina ? "enabled" : "off"}
                </span>
              </div>
              <Separator className="my-1" />
              <div>
                <p className="text-muted-foreground">Filename Pattern</p>
                <p className="mt-0.5 truncate font-mono text-[11px] text-foreground">
                  {exportFilename}
                </p>
              </div>
            </CardContent>
            <CardFooter className="border-t border-border/70 pt-3.5">
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="w-full"
                onClick={onOpenOnboarding}
              >
                <Compass className="size-3.5" />
                Re-open First-Time Setup Guide
              </Button>
            </CardFooter>
          </Card>

          <Card>
            <CardHeader className="flex flex-row items-start justify-between gap-3">
              <div>
                <CardTitle>Doctor Checks</CardTitle>
                <CardDescription>
                  Verify SQLite vault, embedded Typst, and agent runner CLI.
                </CardDescription>
              </div>
              <Button
                variant="secondary"
                size="sm"
                disabled={isRunningDoctor}
                onClick={() => void handleRunDoctor()}
              >
                {isRunningDoctor ? (
                  <Loader2 className="size-3.5 animate-spin" />
                ) : (
                  <Stethoscope className="size-3.5" />
                )}
                Run Doctor
              </Button>
            </CardHeader>
            <CardContent className="flex flex-col gap-3">
              {!doctorReport ? (
                <p className="text-xs text-muted-foreground">
                  Click <strong className="text-foreground">Run Doctor</strong>{" "}
                  to inspect your local Quire installation.
                </p>
              ) : (
                <>
                  <div className="rounded-md border border-border bg-secondary/60 px-3 py-2 font-mono text-[10.5px] text-muted-foreground">
                    <p className="truncate">Data: {doctorReport.data_dir}</p>
                    <p className="truncate">
                      Config: {doctorReport.config_dir}
                    </p>
                  </div>

                  <div className="flex flex-col gap-2">
                    {doctorReport.checks.map((chk) => (
                      <div
                        key={chk.name}
                        className={cn(
                          "flex items-start gap-2.5 rounded-md border px-3 py-2 text-xs",
                          chk.ok
                            ? "border-[var(--success-border)] bg-[var(--success-bg)] text-[var(--success-text)]"
                            : "border-[var(--danger-border)] bg-[var(--danger-bg)] text-[var(--danger-text)]"
                        )}
                      >
                        {chk.ok ? (
                          <CheckCircle2 className="mt-0.5 size-4 shrink-0" />
                        ) : (
                          <XCircle className="mt-0.5 size-4 shrink-0" />
                        )}
                        <div className="min-w-0">
                          <p className="font-semibold">{chk.name}</p>
                          <p className="text-[11px] opacity-90">{chk.detail}</p>
                        </div>
                      </div>
                    ))}
                  </div>
                </>
              )}
            </CardContent>
          </Card>
        </div>
      </div>
    </div>
  );
}
