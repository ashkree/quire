import { useEffect, useState } from "react";
import {
  Briefcase,
  MessageSquare,
  PenLine,
  Settings as SettingsIcon,
  User,
} from "lucide-react";
import { toast } from "sonner";

import { Badge } from "@/components/ui/badge";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Separator } from "@/components/ui/separator";
import { Toaster } from "@/components/ui/sonner";
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { api, isTauri } from "@/lib/api";
import type {
  Application,
  RunnerKind,
  VaultBundle,
} from "@/lib/types";
import { cn } from "@/lib/utils";

type TabId = "create" | "profile" | "chat" | "applications" | "settings";

interface NavItem {
  id: TabId;
  label: string;
  subtitle: string;
  icon: typeof PenLine;
}

const NAV_ITEMS: readonly NavItem[] = [
  {
    id: "create",
    label: "Create",
    subtitle: "Draft a tailored CV and outreach email for a target role.",
    icon: PenLine,
  },
  {
    id: "profile",
    label: "Profile",
    subtitle: "Maintain your career vault, highlights, skills, and tags.",
    icon: User,
  },
  {
    id: "chat",
    label: "Chat",
    subtitle: "Conversational career assistant with MCP vault tools.",
    icon: MessageSquare,
  },
  {
    id: "applications",
    label: "Applications",
    subtitle: "Track job applications, statuses, and saved CV artifacts.",
    icon: Briefcase,
  },
  {
    id: "settings",
    label: "Settings",
    subtitle: "Configure agent runners, intake extraction, and PDF export.",
    icon: SettingsIcon,
  },
] as const;

export default function App() {
  const [activeTab, setActiveTab] = useState<TabId>("create");
  const [runner, setRunner] = useState<RunnerKind>("claude");
  const [vault, setVault] = useState<VaultBundle | null>(null);
  const [applications, setApplications] = useState<Application[]>([]);

  useEffect(() => {
    let cancelled = false;

    async function hydrate() {
      try {
        const [settings, vaultData, apps] = await Promise.all([
          api.getSettings(),
          api.getVault(),
          api.listApplications(),
        ]);
        if (cancelled) return;
        setRunner(settings.agent.runner);
        setVault(vaultData);
        setApplications(apps);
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
  }, []);

  async function handleSelectRunner(next: RunnerKind) {
    if (next === runner) return;
    setRunner(next);
    try {
      await api.setActiveRunner(next);
      toast.success(
        `Switched active runner to ${next === "claude" ? "Claude" : "agy"}`
      );
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Failed to switch runner"
      );
    }
  }

  const currentNav =
    NAV_ITEMS.find((item) => item.id === activeTab) ?? NAV_ITEMS[0];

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

        {/* Main Parchment Desk Canvas */}
        <main className="flex-1 overflow-y-auto px-6 pt-4 pb-10">
          <div className="mx-auto flex w-full max-w-[1440px] flex-col gap-5">
            <div className="flex items-start justify-between gap-4">
              <div className="flex flex-col gap-1">
                <h1 className="font-serif text-[23px] leading-tight font-semibold tracking-[-0.015em] text-foreground">
                  {currentNav.label}
                </h1>
                <p className="text-[13px] text-muted-foreground">
                  {currentNav.subtitle}
                </p>
              </div>
              <div className="flex items-center gap-2 pt-1">
                <Badge variant="accent">
                  Runner: {runner === "claude" ? "Claude" : "agy"}
                </Badge>
                <Badge variant="secondary">
                  {isTauri() ? "Tauri IPC" : "Browser Mock"}
                </Badge>
              </div>
            </div>

            <TabPlaceholder
              tab={activeTab}
              vault={vault}
              applications={applications}
              runner={runner}
            />
          </div>
        </main>

        <Toaster position="bottom-right" />
      </div>
    </TooltipProvider>
  );
}

interface TabPlaceholderProps {
  tab: TabId;
  vault: VaultBundle | null;
  applications: Application[];
  runner: RunnerKind;
}

function TabPlaceholder({
  tab,
  vault,
  applications,
  runner,
}: TabPlaceholderProps) {
  switch (tab) {
    case "create":
      return (
        <Card>
          <CardHeader>
            <CardTitle>Create Application Kit</CardTitle>
            <CardDescription>
              3-step guided workflow — extract job details, select verbatim
              vault highlights, and review your rendered PDF &amp; outreach
              email.
            </CardDescription>
          </CardHeader>
          <CardContent className="flex flex-col gap-4">
            <div className="grid gap-4 md:grid-cols-3">
              <div className="rounded-md border border-border bg-secondary/70 p-4">
                <p className="font-mono text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
                  Step 1
                </p>
                <p className="mt-1 font-serif text-base font-semibold">
                  Job Intake
                </p>
                <p className="mt-1 text-xs text-muted-foreground">
                  Paste a job description or rough note for structured
                  extraction via {runner === "claude" ? "Claude" : "agy"}.
                </p>
              </div>
              <div className="rounded-md border border-border bg-secondary/70 p-4">
                <p className="font-mono text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
                  Step 2
                </p>
                <p className="mt-1 font-serif text-base font-semibold">
                  Curate &amp; Tweak
                </p>
                <p className="mt-1 text-xs text-muted-foreground">
                  Review selected verbatim highlights and refine with natural
                  language instructions before rendering.
                </p>
              </div>
              <div className="rounded-md border border-border bg-secondary/70 p-4">
                <p className="font-mono text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
                  Step 3
                </p>
                <p className="mt-1 font-serif text-base font-semibold">
                  Draft Review &amp; Finalise
                </p>
                <p className="mt-1 text-xs text-muted-foreground">
                  Inspect the Typst-rendered PDF, copy the outreach email, and
                  finalise explicitly when ready.
                </p>
              </div>
            </div>
          </CardContent>
        </Card>
      );

    case "profile":
      return (
        <Card>
          <CardHeader>
            <CardTitle>
              {vault?.profile?.full_name ?? "Career Profile"}
            </CardTitle>
            <CardDescription>
              {vault?.profile?.headline ??
                "Manage your profile details, entries, verbatim highlights, skills, and tags."}
            </CardDescription>
          </CardHeader>
          <CardContent className="flex flex-col gap-4">
            <div className="flex flex-wrap gap-2">
              <Badge variant="secondary">
                {vault?.entries.length ?? 0} Entries
              </Badge>
              <Badge variant="secondary">
                {vault?.highlights.length ?? 0} Highlights
              </Badge>
              <Badge variant="secondary">
                {vault?.skills.length ?? 0} Skills
              </Badge>
              <Badge variant="secondary">{vault?.tags.length ?? 0} Tags</Badge>
            </div>
            <Separator />
            <p className="text-xs text-muted-foreground">
              Profile editor sub-tabs (Basic Info &amp; Links, Entries &amp;
              Highlights, Skills, Tags, Auto-Fill &amp; Import/Export) will be
              wired here in the next task.
            </p>
          </CardContent>
        </Card>
      );

    case "chat":
      return (
        <Card>
          <CardHeader>
            <CardTitle>Career Assistant Chat</CardTitle>
            <CardDescription>
              Session-scoped chat powered by{" "}
              {runner === "claude" ? "Claude" : "agy"} with Quire MCP vault
              tools attached.
            </CardDescription>
          </CardHeader>
          <CardContent>
            <p className="text-xs text-muted-foreground">
              Interactive chat composer, message timeline, and New Chat controls
              will be wired here in the next task.
            </p>
          </CardContent>
        </Card>
      );

    case "applications":
      return (
        <Card>
          <CardHeader>
            <CardTitle>Applications Tracker</CardTitle>
            <CardDescription>
              {applications.length} tracked job application
              {applications.length === 1 ? "" : "s"} in the active store.
            </CardDescription>
          </CardHeader>
          <CardContent className="flex flex-col gap-3">
            {applications.map((app) => (
              <div
                key={app.id}
                className="flex items-center justify-between gap-4 rounded-md border border-border bg-secondary/60 px-4 py-3"
              >
                <div className="min-w-0">
                  <p className="truncate font-serif text-sm font-semibold text-foreground">
                    {app.role}
                  </p>
                  <p className="truncate text-xs text-muted-foreground">
                    {app.company}
                  </p>
                </div>
                <Badge variant="outline">{app.status}</Badge>
              </div>
            ))}
          </CardContent>
        </Card>
      );

    case "settings":
      return (
        <Card>
          <CardHeader>
            <CardTitle>Settings &amp; Diagnostics</CardTitle>
            <CardDescription>
              Active driver: {runner === "claude" ? "Claude" : "agy"}. Configure
              CLI paths, timeouts, Jina intake, and PDF export templates.
            </CardDescription>
          </CardHeader>
          <CardContent>
            <p className="text-xs text-muted-foreground">
              Full settings form and doctor diagnostics panel will be wired here
              in the next task.
            </p>
          </CardContent>
        </Card>
      );
  }
}
