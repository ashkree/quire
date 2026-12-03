import { useEffect, useState } from "react";
import {
  Check,
  CheckCircle2,
  Loader2,
  Stethoscope,
  XCircle,
} from "lucide-react";
import { toast } from "sonner";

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
import type { DoctorReport, RunnerKind, Settings } from "@/lib/types";
import { cn } from "@/lib/utils";

interface SettingsScreenProps {
  settings: Settings | null;
  runner: RunnerKind;
  onSelectRunner: (runner: RunnerKind) => Promise<void>;
  onSettingsSaved: (next: Settings) => void;
  onRecordActivity: (
    label: string,
    detail: string,
    target: "create" | "profile" | "applications" | "settings"
  ) => void;
}

export function SettingsScreen({
  settings,
  runner,
  onSelectRunner,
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
  const [doctorReport, setDoctorReport] = useState<DoctorReport | null>(null);
  const [isRunningDoctor, setIsRunningDoctor] = useState(false);

  // Keep synced with top-rail driver pill & reloaded settings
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

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-col gap-0.5">
        <h1 className="font-serif text-[23px] leading-tight font-semibold tracking-[-0.015em] text-foreground">
          Settings
        </h1>
        <p className="text-[13px] text-muted-foreground">
          Configure agent runners, timeouts, export conventions, and run local
          environment diagnostics.
        </p>
      </div>

      <div className="grid grid-cols-1 gap-5 lg:grid-cols-[minmax(0,62%)_minmax(0,38%)] items-start">
        {/* Left Pane: Configuration Form */}
        <Card>
          <CardHeader>
            <CardTitle>Agent &amp; Workspace Configuration</CardTitle>
            <CardDescription>
              Runner selection stays synced with the top-rail{" "}
              <code className="font-mono text-xs">Claude | agy</code> switcher.
            </CardDescription>
          </CardHeader>
          <CardContent className="flex flex-col gap-5">
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="set-runner">Active Agent Runner</Label>
                <Select
                  value={selectedRunner}
                  onValueChange={(v) => void handleRunnerChange(v as RunnerKind)}
                >
                  <SelectTrigger id="set-runner">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="claude">Claude (claude CLI)</SelectItem>
                    <SelectItem value="agy">agy (Antigravity CLI)</SelectItem>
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
                <Label htmlFor="set-budget">Max Budget (USD)</Label>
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
                  Use Jina Reader when direct job-posting URL extraction returns
                  sparse HTML.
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
                    <p className="truncate">Config: {doctorReport.config_dir}</p>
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
