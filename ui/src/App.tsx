import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  Briefcase,
  MessageSquare,
  PenLine,
  Settings as SettingsIcon,
  User,
} from "lucide-react";
import { toast } from "sonner";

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

export default function App() {
  const [activeTab, setActiveTab] = useState<TabId>("create");
  const [runner, setRunner] = useState<RunnerKind>("claude");
  const [settings, setSettings] = useState<Settings | null>(null);
  const [vault, setVault] = useState<VaultBundle | null>(null);
  const [applications, setApplications] = useState<Application[]>([]);
  const [templates, setTemplates] = useState<Template[]>([]);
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
    }

    void hydrate();
    return () => {
      cancelled = true;
    };
  }, [refreshAll]);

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
  }, [refreshAll]);

  async function handleSelectRunner(next: RunnerKind) {
    if (next === runner) return;
    const prev = runner;
    setRunner(next);
    try {
      const updated = await api.setActiveRunner(next);
      setSettings(updated);
      toast.success(
        `Switched active runner to ${next === "claude" ? "Claude" : "agy"}`
      );
    } catch (err) {
      setRunner(prev);
      toast.error(
        err instanceof Error ? err.message : "Failed to switch runner"
      );
    }
  }

  function handleOpenInCreate(applicationId: string, step: CreateStep) {
    setResumeTarget({ applicationId, step, nonce: Date.now() });
    setActiveTab("create");
  }

  return (
    <TooltipProvider delayDuration={150}>
      <div className="relative z-10 flex h-screen w-screen flex-col overflow-hidden bg-transparent">
        {/* Excalidraw-style Floating Top Icon-Only Rail + Driver Switcher Pill */}
        <header className="z-30 flex shrink-0 items-center justify-center gap-2.5 px-6 pt-3.5 pb-1">
          <nav
            aria-label="Primary navigation"
            className="inline-flex items-center gap-1.5 rounded-[16px] border border-border bg-card px-2 py-1.5 shadow-[0_6px_24px_rgba(48,47,44,0.08),0_1px_3px_rgba(48,47,44,0.04)] select-none"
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
                        "inline-flex h-[38px] w-10 items-center justify-center rounded-[11px] border transition-all duration-150 outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/40 cursor-pointer",
                        isActive
                          ? "border-primary bg-primary text-primary-foreground shadow-[0_4px_14px_rgba(48,47,44,0.22)] hover:bg-primary/90"
                          : "border-transparent bg-transparent text-foreground/70 hover:border-[var(--accent-border)] hover:bg-secondary hover:text-foreground"
                      )}
                    >
                      <Icon className="size-[18px]" strokeWidth={1.9} />
                    </button>
                  </TooltipTrigger>
                  <TooltipContent side="bottom" sideOffset={8}>
                    {item.label}
                  </TooltipContent>
                </Tooltip>
              );
            })}
          </nav>

          {/* Compact Claude | agy Driver Switcher Pill */}
          <div
            role="group"
            aria-label="Agent runner driver"
            className="inline-flex items-center gap-1 rounded-[16px] border border-border bg-card p-1.5 shadow-[0_6px_24px_rgba(48,47,44,0.08),0_1px_3px_rgba(48,47,44,0.04)] select-none"
          >
            {(
              [
                { id: "claude", label: "Claude" },
                { id: "agy", label: "agy" },
              ] as const
            ).map((option) => {
              const isActive = runner === option.id;
              return (
                <button
                  key={option.id}
                  type="button"
                  aria-pressed={isActive}
                  onClick={() => void handleSelectRunner(option.id)}
                  className={cn(
                    "inline-flex h-[38px] items-center justify-center rounded-[11px] border px-3.5 text-[12.5px] font-semibold tracking-[0.01em] transition-all duration-150 outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/40 cursor-pointer",
                    isActive
                      ? "border-primary bg-primary text-primary-foreground shadow-[0_4px_14px_rgba(48,47,44,0.22)] hover:bg-primary/90"
                      : "border-transparent bg-transparent text-foreground/70 hover:border-[var(--accent-border)] hover:bg-secondary hover:text-foreground"
                  )}
                >
                  {option.label}
                </button>
              );
            })}
          </div>
        </header>

        {/* Main Parchment Desk Canvas (Wide Supporting Pane max-width: 1440px) */}
        <main className="flex-1 overflow-y-auto px-6 pt-4 pb-10">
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
                onSelectRunner={handleSelectRunner}
                onSettingsSaved={(next) => {
                  setSettings(next);
                  setRunner(next.agent.runner);
                }}
                onRecordActivity={recordActivity}
              />
            )}
          </div>
        </main>

        <Toaster position="bottom-right" />
      </div>
    </TooltipProvider>
  );
}
