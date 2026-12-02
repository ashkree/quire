//! Unified Create workspace combining Generate (Run), Draft Review, and Templates (D-033).

use dioxus::prelude::*;

use crate::gui::{review, run, templates, CreateMode, GuiContext};

/// Unified `Create` screen: segmented `Generate` | `Draft Review` workflow with
/// an integrated `Templates` editor view accessible from the header pill button.
#[component]
pub fn CreateScreen() -> Element {
    let mut ctx = use_context::<GuiContext>();
    let mode = (ctx.create_mode)();

    if mode == CreateMode::Templates {
        return rsx! {
            div { class: "create-screen-view",
                templates::TemplatesScreen {}
            }
        };
    }

    rsx! {
        div { class: "create-screen-view",
            div { class: "create-toolbar",
                div { class: "vault-subnav-bar create-subnav",
                    button {
                        class: if mode == CreateMode::Generate { "subnav-btn active" } else { "subnav-btn" },
                        onclick: move |_| ctx.create_mode.set(CreateMode::Generate),
                        "Generate"
                    }
                    button {
                        class: if mode == CreateMode::DraftReview { "subnav-btn active" } else { "subnav-btn" },
                        onclick: move |_| ctx.create_mode.set(CreateMode::DraftReview),
                        "Draft Review"
                    }
                }
            }

            match mode {
                CreateMode::Generate => rsx! {
                    run::RunScreen {}
                },
                CreateMode::DraftReview => rsx! {
                    review::DraftReviewScreen {}
                },
                CreateMode::Templates => rsx! {},
            }
        }
    }
}
