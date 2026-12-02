//! Built-in Chat screen for conversational profile editing, application tracking,
//! and CV drafting via MCP tools (D-032, INV-1, INV-9, GUI-8).

use std::sync::Arc;

use dioxus::prelude::*;
use quire_agent::{run_chat_turn, ChatMessage, ChatRole};
use quire_core::models::now_rfc3339;
use quire_core::{QuirePaths, Settings};
use tokio_util::sync::CancellationToken;

use crate::gui::GuiContext;

/// Clickable starter prompts shown in the empty chat state.
pub const EXAMPLE_PROMPTS: &[(&str, &str)] = &[
    (
        "Add a role & highlights",
        "I worked at Acme Corp as a Senior Rust Engineer from 2022-04 to 2025-01 in Berlin. Add this role and a highlight: Reduced p99 API latency by 42% by replacing JSON with Protobuf.",
    ),
    (
        "Log a job application",
        "Log a new application for Stripe as Staff Backend Engineer (status: new) and show my current applications.",
    ),
    (
        "Generate a CV draft",
        "List my open applications and generate a tailored CV draft for the newest one using my default template.",
    ),
];

/// Human-readable badge label for the configured agent runner (`"claude"` or `"agy"`).
pub fn runner_display_label(runner: &str) -> &'static str {
    if runner.trim().eq_ignore_ascii_case("agy") {
        "Antigravity (agy)"
    } else {
        "Claude"
    }
}

/// Pure state transitions for a session-scoped chat conversation (D-032).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatSessionState {
    pub messages: Vec<ChatMessage>,
    pub is_running: bool,
    pub error_message: Option<String>,
}

impl ChatSessionState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn can_send(&self, draft: &str) -> bool {
        !self.is_running && !draft.trim().is_empty()
    }

    pub fn can_reset(&self) -> bool {
        !self.is_running && (!self.messages.is_empty() || self.error_message.is_some())
    }

    /// Begin a new turn: records the trimmed user message and returns the prior conversation
    /// history to send alongside the new message. Returns `None` if busy or input is blank.
    pub fn begin_turn(&mut self, draft: &str, timestamp: String) -> Option<Vec<ChatMessage>> {
        if !self.can_send(draft) {
            return None;
        }
        let prior_history = self.messages.clone();
        self.messages.push(ChatMessage {
            role: ChatRole::User,
            content: draft.trim().to_string(),
            timestamp,
        });
        self.is_running = true;
        self.error_message = None;
        Some(prior_history)
    }

    pub fn finish_turn_success(&mut self, reply: String, timestamp: String) {
        self.is_running = false;
        self.error_message = None;
        self.messages.push(ChatMessage {
            role: ChatRole::Assistant,
            content: reply,
            timestamp,
        });
    }

    pub fn finish_turn_error(&mut self, error: String) {
        self.is_running = false;
        self.error_message = Some(error);
    }

    pub fn dismiss_error(&mut self) {
        self.error_message = None;
    }

    pub fn reset(&mut self) {
        if !self.is_running {
            self.messages.clear();
            self.error_message = None;
        }
    }
}

/// Format an RFC 3339 timestamp down to `HH:MM` UTC for compact bubble display.
pub fn format_short_time(rfc3339: &str) -> String {
    if let Some((_, time_part)) = rfc3339.split_once('T') {
        if time_part.len() >= 5 {
            return format!("{} UTC", &time_part[..5]);
        }
    }
    rfc3339.to_string()
}

#[component]
pub fn ChatScreen() -> Element {
    let paths = use_context::<QuirePaths>();
    let ctx = use_context::<GuiContext>();

    // Keep chat state and cancel token in GuiContext so switching tabs mid-turn preserves the session and Cancel button.
    let mut chat_state = ctx.chat_state;
    let mut composer_text = use_signal(String::new);
    let mut cancel_token_sig = ctx.chat_cancel_token;

    let active_runner = (ctx.active_runner)();
    let runner_label = runner_display_label(&active_runner);

    let snapshot = chat_state.read().clone();
    let is_running = snapshot.is_running;
    let can_send = snapshot.can_send(&composer_text.read());
    let can_reset = snapshot.can_reset();

    rsx! {
        div { class: "chat-screen-view",
            // Header toolbar with runner badge and New Chat button
            div { class: "card chat-header-bar",
                div { class: "chat-header-left",
                    h3 { class: "card-title", "Chat" }
                    span { class: "badge badge-kind", "{runner_label}" }
                    span { class: "chat-mode-hint", "MCP profile & tracker writes enabled" }
                }
                div { class: "chat-header-actions",
                    button {
                        class: "btn btn-secondary btn-sm",
                        disabled: !can_reset,
                        onclick: move |_| {
                            chat_state.write().reset();
                            composer_text.set(String::new());
                        },
                        "New Chat"
                    }
                }
            }

            // Inline error banner
            if let Some(ref err_msg) = snapshot.error_message {
                div { class: "alert-banner alert-danger chat-error-banner",
                    div {
                        strong { "Chat turn failed: " }
                        span { "{err_msg}" }
                    }
                    button {
                        class: "btn btn-secondary btn-xs",
                        onclick: move |_| {
                            chat_state.write().dismiss_error();
                        },
                        "Dismiss"
                    }
                }
            }

            // Scrollable message pane
            div { class: "card chat-messages-pane",
                if snapshot.messages.is_empty() {
                    div { class: "chat-empty-state",
                        h3 { "Ask Quire to update your profile, log applications, or draft a CV" }
                        p {
                            "Changes are saved directly to your local SQLite vault and appear automatically in Profile, Applications, and Draft Review. Finalising a CV remains a manual step."
                        }
                        div { class: "chat-example-prompts",
                            for (title, prompt) in EXAMPLE_PROMPTS {
                                button {
                                    key: "{title}",
                                    class: "chat-example-chip",
                                    disabled: is_running,
                                    onclick: {
                                        let prompt_str = (*prompt).to_string();
                                        move |_| {
                                            composer_text.set(prompt_str.clone());
                                        }
                                    },
                                    span { class: "chat-example-title", "{title}" }
                                    span { class: "chat-example-body", "{prompt}" }
                                }
                            }
                        }
                    }
                } else {
                    div { class: "chat-messages-list",
                        for (idx, msg) in snapshot.messages.iter().enumerate() {
                            div {
                                key: "{idx}",
                                class: match msg.role {
                                    ChatRole::User => "chat-bubble-row user",
                                    ChatRole::Assistant => "chat-bubble-row assistant",
                                },
                                div {
                                    class: match msg.role {
                                        ChatRole::User => "chat-bubble user",
                                        ChatRole::Assistant => "chat-bubble assistant",
                                    },
                                    div { class: "chat-bubble-meta",
                                        span { class: "chat-bubble-role",
                                            match msg.role {
                                                ChatRole::User => "You",
                                                ChatRole::Assistant => "Quire Assistant",
                                            }
                                        }
                                        span { class: "chat-bubble-time", "{format_short_time(&msg.timestamp)}" }
                                    }
                                    div { class: "chat-bubble-content", "{msg.content}" }
                                }
                            }
                        }

                        if is_running {
                            div { class: "chat-bubble-row assistant",
                                div { class: "chat-bubble assistant chat-thinking-bubble",
                                    div { class: "spinner chat-inline-spinner" }
                                    span { "Running {runner_label} with Quire MCP tools..." }
                                }
                            }
                        }
                    }
                }
            }

            // Composer bar at the bottom
            div { class: "card chat-composer",
                textarea {
                    class: "input-field chat-composer-input",
                    rows: "3",
                    disabled: is_running,
                    placeholder: "Tell Quire about a role, project, skill, job application, or ask for a CV draft...",
                    value: "{composer_text.read()}",
                    oninput: move |evt| {
                        composer_text.set(evt.value());
                    },
                }
                div { class: "chat-composer-actions",
                    span { class: "form-hint",
                        "Session-scoped history. Click New Chat to start fresh."
                    }
                    div { class: "chat-composer-buttons",
                        if is_running {
                            button {
                                class: "btn btn-danger",
                                onclick: move |_| {
                                    if let Some(token) = cancel_token_sig.read().as_ref() {
                                        token.cancel();
                                    }
                                },
                                "Cancel"
                            }
                        } else {
                            button {
                                class: "btn btn-primary",
                                disabled: !can_send,
                                onclick: {
                                    let paths = paths.clone();
                                    move |_| {
                                        let draft = composer_text.read().clone();
                                        let Some(prior_history) = chat_state
                                            .write()
                                            .begin_turn(&draft, now_rfc3339())
                                        else {
                                            return;
                                        };
                                        composer_text.set(String::new());

                                        let token = Arc::new(CancellationToken::new());
                                        cancel_token_sig.set(Some(token.clone()));

                                        let paths = paths.clone();
                                        let user_msg = draft.trim().to_string();
                                        let chosen_runner = (ctx.active_runner)();
                                        // Use spawn_forever so the turn outlives ChatScreen unmount if the user switches tabs mid-turn.
                                        dioxus::core::spawn_forever(async move {
                                            let mut settings =
                                                Settings::load(&paths).unwrap_or_default();
                                            settings.agent.runner = chosen_runner;
                                            let result = run_chat_turn(
                                                &prior_history,
                                                &user_msg,
                                                &settings,
                                                &paths,
                                                (*token).clone(),
                                            )
                                            .await;

                                            cancel_token_sig.set(None);

                                            match result {
                                                Ok(resp) => {
                                                    chat_state.write().finish_turn_success(
                                                        resp.reply,
                                                        now_rfc3339(),
                                                    );
                                                }
                                                Err(err) => {
                                                    chat_state
                                                        .write()
                                                        .finish_turn_error(err.to_string());
                                                }
                                            }
                                        });
                                    }
                                },
                                "Send"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_runner_display_label() {
        assert_eq!(runner_display_label("claude"), "Claude");
        assert_eq!(runner_display_label("agy"), "Antigravity (agy)");
        assert_eq!(runner_display_label(" AGY "), "Antigravity (agy)");
        assert_eq!(runner_display_label("unknown"), "Claude");
    }

    #[test]
    fn test_format_short_time() {
        assert_eq!(format_short_time("2026-12-02T14:35:10Z"), "14:35 UTC");
        assert_eq!(format_short_time("plain"), "plain");
    }

    #[test]
    fn test_chat_session_state_lifecycle() {
        let mut state = ChatSessionState::new();
        assert!(!state.can_send(""));
        assert!(!state.can_send("   "));
        assert!(state.can_send("Hello"));
        assert!(!state.can_reset());

        // First turn
        let history = state
            .begin_turn("  Add Rust skill  ", "2026-12-02T10:00:00Z".to_string())
            .expect("must start turn");
        assert!(history.is_empty());
        assert!(state.is_running);
        assert!(!state.can_send("another"));
        assert!(!state.can_reset());
        assert_eq!(state.messages.len(), 1);
        assert_eq!(state.messages[0].role, ChatRole::User);
        assert_eq!(state.messages[0].content, "Add Rust skill");

        // Finish turn successfully
        state.finish_turn_success(
            "Added Rust to your skills.".to_string(),
            "2026-12-02T10:00:04Z".to_string(),
        );
        assert!(!state.is_running);
        assert!(state.error_message.is_none());
        assert!(state.can_reset());
        assert_eq!(state.messages.len(), 2);
        assert_eq!(state.messages[1].role, ChatRole::Assistant);

        // Second turn carries prior 2 messages as history
        let history2 = state
            .begin_turn("List my skills", "2026-12-02T10:01:00Z".to_string())
            .expect("must start second turn");
        assert_eq!(history2.len(), 2);
        assert_eq!(state.messages.len(), 3);

        // Failure sets error and stops running
        state.finish_turn_error("Agent run cancelled".to_string());
        assert!(!state.is_running);
        assert_eq!(state.error_message.as_deref(), Some("Agent run cancelled"));
        state.dismiss_error();
        assert!(state.error_message.is_none());

        // Reset clears messages
        state.reset();
        assert!(state.messages.is_empty());
        assert!(!state.can_reset());
    }
}
