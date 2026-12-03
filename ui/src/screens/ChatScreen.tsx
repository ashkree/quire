import { useRef, useState } from "react";
import {
  ArrowUpRight,
  Loader2,
  MessageSquarePlus,
  Send,
  Sparkles,
  Square,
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
import { ScrollArea } from "@/components/ui/scroll-area";
import { Separator } from "@/components/ui/separator";
import { Textarea } from "@/components/ui/textarea";
import { api } from "@/lib/api";
import type { ActivityEvent } from "@/lib/cv-helpers";
import type {
  Application,
  ChatMessage,
  RunnerKind,
  VaultBundle,
} from "@/lib/types";
import { cn } from "@/lib/utils";

interface ChatScreenProps {
  vault: VaultBundle | null;
  applications: Application[];
  runner: RunnerKind;
  recentChanges: ActivityEvent[];
  onNavigate: (tab: "create" | "profile" | "applications" | "settings") => void;
  onRefreshAll: () => Promise<void>;
  onRecordActivity: (
    label: string,
    detail: string,
    target: "create" | "profile" | "applications" | "settings"
  ) => void;
}

const STARTER_PROMPTS = [
  "Summarize my strongest Rust & storage highlights for Oxide Computer.",
  "Which vault entries are missing measurable impact numbers?",
  "Draft a concise cold outreach note for a Principal Storage Engineer role.",
  "List my active applications and suggest what to follow up on next.",
];

export function ChatScreen({
  vault,
  applications,
  runner,
  recentChanges,
  onNavigate,
  onRefreshAll,
  onRecordActivity,
}: ChatScreenProps) {
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [draft, setDraft] = useState("");
  const [isThinking, setIsThinking] = useState(false);
  const activeRequestId = useRef(0);

  const runnerLabel = runner === "claude" ? "Claude" : "agy";

  async function handleSend(promptOverride?: string) {
    const content = (promptOverride ?? draft).trim();
    if (!content || isThinking) return;

    const userMsg: ChatMessage = {
      role: "user",
      content,
      timestamp: new Date().toISOString(),
    };
    const nextHistory = [...messages, userMsg];
    setMessages(nextHistory);
    if (!promptOverride) setDraft("");
    setIsThinking(true);

    const requestId = ++activeRequestId.current;
    try {
      const response = await api.runChatTurn(messages, content);
      if (activeRequestId.current !== requestId) {
        return; // Cancelled by user
      }
      const assistantMsg: ChatMessage = {
        role: "assistant",
        content: response.reply,
        timestamp: new Date().toISOString(),
      };
      setMessages((prev) => [...prev, assistantMsg]);
      await onRefreshAll();
      onRecordActivity(
        `Chat turn (${response.runner_name})`,
        content.slice(0, 56),
        "profile"
      );
    } catch (err) {
      if (activeRequestId.current !== requestId) return;
      toast.error(
        err instanceof Error ? err.message : "Assistant request failed"
      );
    } finally {
      if (activeRequestId.current === requestId) {
        setIsThinking(false);
      }
    }
  }

  function handleCancel() {
    activeRequestId.current += 1;
    setIsThinking(false);
    void api.cancelRun("chat").catch(() => {
      // Ignore if backend run already completed
    });
    toast.info("Cancelled pending assistant turn");
  }

  function handleNewChat() {
    if (isThinking) {
      void api.cancelRun("chat").catch(() => {
        // Ignore if backend run already completed
      });
    }
    activeRequestId.current += 1;
    setIsThinking(false);
    setMessages([]);
    setDraft("");
    toast.success("Started a new chat session");
  }

  const activeEntriesCount = (vault?.entries ?? []).filter(
    (e) => !e.archived_at
  ).length;
  const activeHighlightsCount = (vault?.highlights ?? []).filter(
    (h) => !h.archived_at
  ).length;

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-col gap-0.5">
          <h1 className="font-serif text-[23px] leading-tight font-semibold tracking-[-0.015em] text-foreground">
            Chat
          </h1>
          <p className="text-[13px] text-muted-foreground">
            Conversational career assistant with Quire MCP vault tools attached.
          </p>
        </div>

        <div className="flex items-center gap-2">
          <Badge variant="accent">
            <Sparkles className="size-3" />
            Driver: {runnerLabel}
          </Badge>
          <Button variant="outline" size="sm" onClick={handleNewChat}>
            <MessageSquarePlus className="size-3.5" />
            New Chat
          </Button>
        </div>
      </div>

      <div className="grid grid-cols-1 gap-5 lg:grid-cols-[minmax(0,64%)_minmax(0,36%)] items-start">
        {/* Left Pane: Multi-turn Chat Thread + Composer */}
        <Card className="flex flex-col">
          <CardHeader className="border-b border-border/70 pb-4">
            <div className="flex items-center justify-between gap-2">
              <div>
                <CardTitle>Assistant Thread</CardTitle>
                <CardDescription>
                  Ask questions, brainstorm vault updates, or draft outreach
                  angles.
                </CardDescription>
              </div>
              <Badge variant="secondary">
                {messages.length} message{messages.length === 1 ? "" : "s"}
              </Badge>
            </div>
          </CardHeader>

          <CardContent className="pt-4">
            <ScrollArea className="h-[440px] pr-3">
              {messages.length === 0 ? (
                <div className="flex h-full min-h-[380px] flex-col items-center justify-center gap-4 text-center">
                  <div className="max-w-md space-y-1">
                    <p className="font-serif text-lg font-semibold text-foreground">
                      What should we work on?
                    </p>
                    <p className="text-xs text-muted-foreground">
                      Start from a prompt below or ask {runnerLabel} anything
                      about your career vault and tracked applications.
                    </p>
                  </div>
                  <div className="grid w-full max-w-xl grid-cols-1 gap-2 sm:grid-cols-2">
                    {STARTER_PROMPTS.map((prompt) => (
                      <button
                        key={prompt}
                        type="button"
                        onClick={() => void handleSend(prompt)}
                        className="rounded-md border border-border bg-secondary/70 p-3 text-left text-xs text-foreground/85 transition-colors hover:border-[var(--accent-border)] hover:bg-secondary cursor-pointer"
                      >
                        {prompt}
                      </button>
                    ))}
                  </div>
                </div>
              ) : (
                <div className="flex flex-col gap-3.5">
                  {messages.map((msg, idx) => {
                    const isUser = msg.role === "user";
                    return (
                      <div
                        key={`${msg.timestamp}-${idx}`}
                        className={cn(
                          "flex flex-col gap-1",
                          isUser ? "items-end" : "items-start"
                        )}
                      >
                        <span className="font-mono text-[10px] uppercase tracking-wider text-muted-foreground">
                          {isUser ? "You" : runnerLabel}
                        </span>
                        <div
                          className={cn(
                            "max-w-[85%] rounded-lg px-4 py-3 text-xs leading-relaxed whitespace-pre-wrap",
                            isUser
                              ? "bg-primary text-primary-foreground"
                              : "border border-border bg-secondary/80 text-foreground"
                          )}
                        >
                          {msg.content}
                        </div>
                      </div>
                    );
                  })}

                  {isThinking && (
                    <div className="flex flex-col items-start gap-1">
                      <span className="font-mono text-[10px] uppercase tracking-wider text-muted-foreground">
                        {runnerLabel}
                      </span>
                      <div className="inline-flex items-center gap-2 rounded-lg border border-[var(--accent-border)] bg-[var(--accent-soft)]/50 px-4 py-2.5 text-xs text-[var(--accent-text)]">
                        <Loader2 className="size-3.5 animate-spin" />
                        Thinking…
                      </div>
                    </div>
                  )}
                </div>
              )}
            </ScrollArea>
          </CardContent>

          <CardFooter className="flex flex-col gap-2.5 border-t border-border/70 pt-4">
            <Textarea
              rows={3}
              placeholder={`Message ${runnerLabel}… (Press Cmd/Ctrl + Enter to send)`}
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
                  e.preventDefault();
                  void handleSend();
                }
              }}
            />
            <div className="flex w-full items-center justify-between gap-2">
              <span className="font-mono text-[11px] text-muted-foreground">
                MCP vault tools active · local-only session
              </span>
              <div className="flex items-center gap-2">
                {isThinking ? (
                  <Button
                    type="button"
                    variant="destructive"
                    size="sm"
                    onClick={handleCancel}
                  >
                    <Square className="size-3.5" />
                    Cancel
                  </Button>
                ) : (
                  <Button
                    type="button"
                    size="sm"
                    disabled={!draft.trim()}
                    onClick={() => void handleSend()}
                  >
                    <Send className="size-3.5" />
                    Send
                  </Button>
                )}
              </div>
            </div>
          </CardFooter>
        </Card>

        {/* Right Sticky Supporting Pane: Live Context & Recent MCP Changes */}
        <Card className="lg:sticky lg:top-4">
          <CardHeader>
            <CardTitle>Live Context &amp; Recent Changes</CardTitle>
            <CardDescription>
              Vault snapshot visible to the assistant during this session.
            </CardDescription>
          </CardHeader>
          <CardContent className="flex flex-col gap-4">
            <div className="grid grid-cols-2 gap-2.5">
              <div className="rounded-md border border-border bg-secondary/70 p-3">
                <p className="font-mono text-[10px] uppercase tracking-wider text-muted-foreground">
                  Profile
                </p>
                <p className="mt-1 font-serif text-base font-semibold text-foreground">
                  {activeEntriesCount} entries
                </p>
                <p className="text-[11px] text-muted-foreground">
                  {activeHighlightsCount} highlights · {vault?.skills.length ?? 0}{" "}
                  skills
                </p>
              </div>
              <div className="rounded-md border border-border bg-secondary/70 p-3">
                <p className="font-mono text-[10px] uppercase tracking-wider text-muted-foreground">
                  Applications
                </p>
                <p className="mt-1 font-serif text-base font-semibold text-foreground">
                  {applications.length} tracked
                </p>
                <p className="text-[11px] text-muted-foreground">
                  {applications.filter((a) => a.status === "interview").length}{" "}
                  interviewing
                </p>
              </div>
            </div>

            <div className="flex flex-wrap gap-1.5">
              <Button
                variant="outline"
                size="sm"
                onClick={() => onNavigate("profile")}
              >
                Open Profile
                <ArrowUpRight className="size-3" />
              </Button>
              <Button
                variant="outline"
                size="sm"
                onClick={() => onNavigate("applications")}
              >
                Applications
                <ArrowUpRight className="size-3" />
              </Button>
              <Button
                variant="outline"
                size="sm"
                onClick={() => onNavigate("create")}
              >
                Create Kit
                <ArrowUpRight className="size-3" />
              </Button>
            </div>

            <Separator />

            <div className="flex flex-col gap-2">
              <p className="font-mono text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                Recent Changes
              </p>
              {recentChanges.length === 0 ? (
                <p className="text-xs text-muted-foreground">
                  Changes made in Profile, Applications, or via MCP tools will
                  appear here.
                </p>
              ) : (
                <div className="flex flex-col gap-2">
                  {recentChanges.slice(0, 6).map((evt) => (
                    <button
                      key={evt.id}
                      type="button"
                      onClick={() => onNavigate(evt.target)}
                      className="flex items-start justify-between gap-2 rounded-md border border-border bg-secondary/50 px-3 py-2 text-left transition-colors hover:bg-secondary cursor-pointer"
                    >
                      <div className="min-w-0">
                        <p className="text-xs font-medium text-foreground">
                          {evt.label}
                        </p>
                        <p className="truncate text-[11px] text-muted-foreground">
                          {evt.detail}
                        </p>
                      </div>
                      <ArrowUpRight className="mt-0.5 size-3.5 shrink-0 text-muted-foreground" />
                    </button>
                  ))}
                </div>
              )}
            </div>
          </CardContent>
        </Card>
      </div>
    </div>
  );
}
