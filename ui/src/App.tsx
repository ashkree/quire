import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  AlertTriangle,
  Briefcase,
  MessageSquare,
  PenLine,
  Settings as SettingsIcon,
  User,
} from "lucide-react";
import { toast } from "sonner";

import {
  ONBOARDING_DISMISSED_KEY,
  OnboardingWizard,
} from "@/components/OnboardingWizard";
import { getRunnerStateKind } from "@/components/RunnerSetupCards";
import { Separator } from "@/components/ui/separator";
import { Toaster } from "@/components/ui/sonner";
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { api, isTauri } from "@/lib/api";
import type { ActivityEvent } from "@/lib/cv-helpers";
import type {
  Application,
  RunnerKind,
  RunnersStatus,
  RunnersUsage,
  Settings,
  Template,
  VaultBundle,
} from "@/lib/types";
import { cn } from "@/lib/utils";
import { ApplicationsScreen } from "@/screens/ApplicationsScreen";
import { ChatScreen } from "@/screens/ChatScreen";
import {
  CreateScreen,
  type CreateResumeTarget,
  type CreateStep,
} from "@/screens/CreateScreen";
import { ProfileScreen } from "@/screens/ProfileScreen";
import { SettingsScreen } from "@/screens/SettingsScreen";

type TabId = "create" | "profile" | "chat" | "applications" | "settings";

interface NavItem {
  id: TabId;
  label: string;
  icon: typeof PenLine;
}

const NAV_ITEMS: readonly NavItem[] = [
  { id: "create", label: "Create", icon: PenLine },
  { id: "profile", label: "Profile", icon: User },
  { id: "chat", label: "Chat", icon: MessageSquare },
  { id: "applications", label: "Applications", icon: Briefcase },
  { id: "settings", label: "Settings", icon: SettingsIcon },
] as const;

const RUNNER_OPTIONS: ReadonlyArray<{
  id: RunnerKind;
  shortLabel: string;
  fullLabel: string;
}> = [
  { id: "claude", shortLabel: "Claude", fullLabel: "Claude Code" },
  { id: "agy", shortLabel: "agy", fullLabel: "Antigravity (agy)" },
] as const;

export default function App() {
  const [activeTab, setActiveTab] = useState<TabId>("create");
  const [runner, setRunner] = useState<RunnerKind>("claude");
  const [settings, setSettings] = useState<Settings | null>(null);
  const [vault, setVault] = useState<VaultBundle | null>(null);
  const [applications, setApplications] = useState<Application[]>([]);
  const [templates, setTemplates] = useState<Template[]>([]);
  const [runnersStatus, setRunnersStatus] = useState<RunnersStatus | null>(null);
  const [runnersUsage, setRunnersUsage] = useState<RunnersUsage | null>(null);
  const [isCheckingRunners, setIsCheckingRunners] = useState(false);
  const [installingMcpRunner, setInstallingMcpRunner] =
    useState<RunnerKind | null>(null);
  const [onboardingOpen, setOnboardingOpen] = useState(false);
  const onboardingEvaluatedRef = useRef(false);

  const [resumeTarget, setResumeTarget] = useState<CreateResumeTarget | null>(
    null
  );
  const [recentChanges, setRecentChanges] = useState<ActivityEvent[]>([]);

  const recordActivity = useCallback(
    (
      label: string,
      detail: string,
      target: "create" | "profile" | "applications" | "settings"
    ) => {
      setRecentChanges((prev) => [
        {
          id: `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
          label,
          detail,
          target,
          timestamp: new Date().toISOString(),
        },
        ...prev.slice(0, 19),
      ]);
    },
    []
  );

  const refreshVault = useCallback(async () => {
    const vaultData = await api.getVault();
    setVault(vaultData);
  }, []);

  const refreshApplications = useCallback(async () => {
    const apps = await api.listApplications();
    setApplications(apps);
  }, []);

  const refreshTemplates = useCallback(async () => {
    const tpls = await api.listTemplates();
    setTemplates(tpls);
  }, []);

  const refreshRunnersStatus = useCallback(async () => {
    setIsCheckingRunners(true);
    try {
      const status = await api.checkRunnersStatus();
      setRunnersStatus(status);
    } finally {
      setIsCheckingRunners(false);
    }
  }, []);

  const refreshRunnersUsage = useCallback(async () => {
    const usage = await api.getRunnerUsageStats();
    setRunnersUsage(usage);
  }, []);

  const refreshAll = useCallback(async () => {
    const [settingsData, vaultData, apps, tpls] = await Promise.all([
      api.getSettings(),
      api.getVault(),
      api.listApplications(),
      api.listTemplates(),
    ]);
    setSettings(settingsData);
    setRunner(settingsData.agent.runner);
    setVault(vaultData);
    setApplications(apps);
    setTemplates(tpls);

    // Auto-show onboarding wizard once on first launch when profile & entries are empty
    if (!onboardingEvaluatedRef.current) {
      onboardingEvaluatedRef.current = true;
      const isProfileEmpty =
        !(vaultData.profile?.full_name.trim() ?? "") &&
        vaultData.entries.length === 0;
      let dismissed = false;
      try {
        dismissed = localStorage.getItem(ONBOARDING_DISMISSED_KEY) === "1";
      } catch {
        dismissed = false;
      }
      if (isProfileEmpty && !dismissed) {
        setOnboardingOpen(true);
      }
    }
  }, []);

  useEffect(() => {
    let cancelled = false;

    async function hydrate() {
      try {
        await refreshAll();
      } catch (err) {
        if (!cancelled) {
          toast.error(
            err instanceof Error ? err.message : "Failed to load Quire state"
          );
        }
      }
      // Check runner health & usage in parallel without blocking initial render
      void Promise.allSettled([refreshRunnersStatus(), refreshRunnersUsage()]);
    }

    void hydrate();
    return () => {
      cancelled = true;
    };
  }, [refreshAll, refreshRunnersStatus, refreshRunnersUsage]);

  // ARCH-2: Live DB sync listener when running inside Tauri desktop webview
  useEffect(() => {
    if (!isTauri()) return;
    let active = true;
    let unlisten: (() => void) | undefined;

    listen("db-changed", () => {
      if (!active) return;
      void refreshAll().catch(() => {
        // Ignore transient background refresh errors
      });
      void refreshRunnersUsage().catch(() => {
        // Ignore transient background refresh errors
      });
    })
      .then((fn) => {
        if (!active) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {
        // Ignore if event bridge is unavailable
      });

    return () => {
      active = false;
      if (unlisten) unlisten();
    };
  }, [refreshAll, refreshRunnersUsage]);

  async function handleSelectRunner(next: RunnerKind) {
    const health = runnersStatus?.[next];
    if (health && !health.available) {
      toast.warning(
        `${next === "claude" ? "Claude Code" : "Antigravity (agy)"} is not installed — opening Settings to set it up.`
      );
      setActiveTab("settings");
      return;
    }

    if (next === runner) return;
    const prev = runner;
    setRunner(next);
    try {
      const updated = await api.setActiveRunner(next);
      setSettings(updated);
      if (health?.rate_limited) {
        toast.warning(
          `Switched to ${next === "claude" ? "Claude" : "agy"} (currently rate-limited)`
        );
      } else {
        toast.success(
          `Switched active runner to ${next === "claude" ? "Claude" : "agy"}`
        );
      }
    } catch (err) {
      setRunner(prev);
      toast.error(
        err instanceof Error ? err.message : "Failed to switch runner"
      );
    }
  }

  async function handleInstallMcp(targetRunner: RunnerKind) {
    setInstallingMcpRunner(targetRunner);
    try {
      const result = await api.installMcpForRunner(targetRunner);
      toast.success(
        result.config_path
          ? `${result.summary} (${result.config_path})`
          : result.summary
      );
      recordActivity(
        "Registered MCP server",
        targetRunner === "claude" ? "Claude Code" : "Antigravity (agy)",
        "settings"
      );
      await refreshRunnersStatus();
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to register MCP server"
      );
    } finally {
      setInstallingMcpRunner(null);
    }
  }

  function handleOpenInCreate(applicationId: string, step: CreateStep) {
    setResumeTarget({ applicationId, step, nonce: Date.now() });
    setActiveTab("create");
  }

  function handleStartFirstApplication() {
    setResumeTarget(null);
    setActiveTab("create");
  }

  return (
    <TooltipProvider delayDuration={150}>
      <div className="relative z-10 flex h-screen w-screen flex-row overflow-hidden bg-transparent">
        {/* Left-Edge Floating Icon-Only Rail + Vertical Driver Switcher Pill */}
        <aside className="z-30 flex shrink-0 flex-col items-center justify-center gap-3 py-4 pl-4 select-none">
          <div className="flex flex-col items-center gap-1.5 rounded-[20px] border border-border bg-card p-2 shadow-[0_6px_24px_rgba(48,47,44,0.08),0_1px_3px_rgba(48,47,44,0.04)]">
            <nav
              aria-label="Primary navigation"
              className="flex flex-col items-center gap-1.5"
            >
              {NAV_ITEMS.map((item) => {
                const Icon = item.icon;
                const isActive = activeTab === item.id;
                return (
                  <Tooltip key={item.id}>
                    <TooltipTrigger asChild>
                      <button
                        type="button"
                        aria-label={item.label}
                        aria-current={isActive ? "page" : undefined}
                        onClick={() => setActiveTab(item.id)}
                        className={cn(
                          "inline-flex size-10 items-center justify-center rounded-[12px] border transition-all duration-150 outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/40 cursor-pointer",
                          isActive
                            ? "border-primary bg-primary text-primary-foreground shadow-[0_4px_14px_rgba(48,47,44,0.22)] hover:bg-primary/90"
                            : "border-transparent bg-transparent text-foreground/70 hover:border-[var(--accent-border)] hover:bg-secondary hover:text-foreground"
                        )}
                      >
                        <Icon className="size-[18px]" strokeWidth={1.9} />
                      </button>
                    </TooltipTrigger>
                    <TooltipContent side="right" sideOffset={10}>
                      {item.label}
                    </TooltipContent>
                  </Tooltip>
                );
              })}
            </nav>

            <Separator className="my-1 w-7 bg-border/80" />

            {/* Compact Vertical Claude / agy Driver Switcher with Availability Dots */}
            <div
              role="group"
              aria-label="Agent runner driver"
              className="flex flex-col items-center gap-1.5"
            >
              {RUNNER_OPTIONS.map((option) => {
                const isActive = runner === option.id;
                const health = runnersStatus?.[option.id];
                const stateKind = getRunnerStateKind(health);
                const isUnavailable = stateKind === "unavailable";
                const isRateLimited = stateKind === "rate_limited";

                const dotColor =
                  stateKind === "ready"
                    ? "bg-[var(--success)]"
                    : stateKind === "rate_limited"
                      ? "bg-[var(--warning)]"
                      : stateKind === "unavailable"
                        ? "bg-[var(--destructive)]"
                        : "bg-muted-foreground/50";

                const tooltipText =
                  stateKind === "unavailable"
                    ? `${option.shortLabel} not found — open Settings to set up`
                    : stateKind === "rate_limited"
                      ? `${option.fullLabel}: Rate-limited / quota reached`
                      : stateKind === "ready"
                        ? `${option.fullLabel} — Ready${health?.version ? ` (${health.version})` : ""}`
                        : `${option.fullLabel} — Checking availability…`;

                return (
                  <Tooltip key={option.id}>
                    <TooltipTrigger asChild>
                      <button
                        type="button"
                        aria-pressed={isActive}
                        aria-label={`${option.fullLabel} (${stateKind})`}
                        onClick={() => void handleSelectRunner(option.id)}
                        className={cn(
                          "relative inline-flex h-9 w-[52px] items-center justify-center gap-1 rounded-[11px] border px-1.5 text-[11px] font-semibold tracking-[0.01em] transition-all duration-150 outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/40 cursor-pointer",
                          isActive && !isUnavailable
                            ? "border-primary bg-primary text-primary-foreground shadow-[0_4px_14px_rgba(48,47,44,0.22)] hover:bg-primary/90"
                            : isUnavailable
                              ? "border-dashed border-border bg-secondary/50 text-muted-foreground opacity-65 hover:opacity-90 hover:border-[var(--danger-border)]"
                              : "border-transparent bg-transparent text-foreground/75 hover:border-[var(--accent-border)] hover:bg-secondary hover:text-foreground"
                        )}
                      >
                        <span
                          aria-hidden="true"
                          className={cn(
                            "size-1.5 shrink-0 rounded-full",
                            dotColor
                          )}
                        />
                        <span className="truncate">{option.shortLabel}</span>
                        {(isUnavailable || isRateLimited) && (
                          <AlertTriangle
                            aria-hidden="true"
                            className={cn(
                              "absolute -top-1 -right-1 size-3 rounded-full bg-card p-[1px]",
                              isUnavailable
                                ? "text-[var(--destructive)]"
                                : "text-[var(--warning)]"
                            )}
                          />
                        )}
                      </button>
                    </TooltipTrigger>
                    <TooltipContent side="right" sideOffset={10}>
                      {tooltipText}
                    </TooltipContent>
                  </Tooltip>
                );
              })}
            </div>
          </div>
        </aside>

        {/* Main Parchment Desk Canvas (Wide Supporting Pane max-width: 1440px) */}
        <main className="min-w-0 flex-1 overflow-y-auto px-6 py-5 pb-10">
          <div className="mx-auto flex w-full max-w-[1440px] flex-col gap-5">
            <div className={activeTab === "create" ? "block" : "hidden"}>
              <CreateScreen
                vault={vault}
                applications={applications}
                templates={templates}
                settings={settings}
                runner={runner}
                resumeTarget={resumeTarget}
                onResumeConsumed={() => setResumeTarget(null)}
                onVaultRefresh={refreshVault}
                onApplicationsRefresh={refreshApplications}
                onTemplatesRefresh={refreshTemplates}
                onRecordActivity={recordActivity}
              />
            </div>

            {activeTab === "profile" && (
              <ProfileScreen
                vault={vault}
                onVaultRefresh={refreshVault}
                onRecordActivity={recordActivity}
              />
            )}

            <div className={activeTab === "chat" ? "block" : "hidden"}>
              <ChatScreen
                vault={vault}
                applications={applications}
                runner={runner}
                recentChanges={recentChanges}
                onNavigate={(tab) => setActiveTab(tab)}
                onRefreshAll={refreshAll}
                onRecordActivity={recordActivity}
              />
            </div>

            {activeTab === "applications" && (
              <ApplicationsScreen
                applications={applications}
                onApplicationsRefresh={refreshApplications}
                onOpenInCreate={handleOpenInCreate}
                onRecordActivity={recordActivity}
              />
            )}

            {activeTab === "settings" && (
              <SettingsScreen
                settings={settings}
                runner={runner}
                runnersStatus={runnersStatus}
                runnersUsage={runnersUsage}
                isCheckingRunners={isCheckingRunners}
                installingMcpRunner={installingMcpRunner}
                onSelectRunner={handleSelectRunner}
                onRecheckRunners={refreshRunnersStatus}
                onRefreshUsage={refreshRunnersUsage}
                onInstallMcp={handleInstallMcp}
                onOpenOnboarding={() => setOnboardingOpen(true)}
                onSettingsSaved={(next) => {
                  setSettings(next);
                  setRunner(next.agent.runner);
                }}
                onRecordActivity={recordActivity}
              />
            )}
          </div>
        </main>

        <OnboardingWizard
          open={onboardingOpen}
          onOpenChange={setOnboardingOpen}
          vault={vault}
          runner={runner}
          runnersStatus={runnersStatus}
          isCheckingRunners={isCheckingRunners}
          installingMcpRunner={installingMcpRunner}
          onSelectRunner={handleSelectRunner}
          onRecheckRunners={refreshRunnersStatus}
          onInstallMcp={handleInstallMcp}
          onVaultRefresh={refreshVault}
          onStartFirstApplication={handleStartFirstApplication}
          onRecordActivity={recordActivity}
        />

        <Toaster position="bottom-right" />
      </div>
    </TooltipProvider>
  );
}
