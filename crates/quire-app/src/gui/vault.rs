//! Vault editor screen (SPEC 12, GUI-1, DB-6, DB-7, DB-8, DB-9).

use dioxus::prelude::*;
use quire_core::models::{
    normalize_slug, validate_month, validate_month_range, EntryKind, Highlight, NewEntry,
    NewHighlight, NewProfileLink, Profile, ProfileInput, Skill, Tag,
};
use quire_core::repo::{
    add_profile_link, add_skill, create_entry, create_highlight, create_tag, delete_profile_link,
    delete_skill, get_profile, list_all_highlights, list_entries, list_profile_links, list_skills,
    list_tags, soft_delete_entry, soft_delete_highlight, update_highlight, update_profile,
};
use quire_core::sqlx::SqlitePool;
use quire_core::CoreError;

use crate::gui::GuiContext;

/// Vault sub-tabs for organizing the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultSection {
    Profile,
    Entries,
    Skills,
    Tags,
}

/// Validate profile form inputs.
pub fn validate_profile_form(full_name: &str, email: &str) -> Result<(), &'static str> {
    if full_name.trim().is_empty() {
        return Err("Full name cannot be empty.");
    }
    if email.trim().is_empty() {
        return Err("Email cannot be empty.");
    }
    Ok(())
}

/// Validate entry form inputs per DB-7 and DB-8.
pub fn validate_entry_form(
    kind: EntryKind,
    title: &str,
    organisation: Option<&str>,
    start_month: Option<&str>,
    end_month: Option<&str>,
) -> Result<(), String> {
    if title.trim().is_empty() {
        return Err("Title cannot be empty.".to_string());
    }

    let org_trimmed = organisation.map(str::trim).filter(|s| !s.is_empty());
    let start_trimmed = start_month.map(str::trim).filter(|s| !s.is_empty());
    let end_trimmed = end_month.map(str::trim).filter(|s| !s.is_empty());

    // DB-7: Experience requires organisation and start_month
    if kind == EntryKind::Experience {
        if org_trimmed.is_none() {
            return Err("Experience entry requires organisation (DB-7).".to_string());
        }
        if start_trimmed.is_none() {
            return Err("Experience entry requires start_month (DB-7).".to_string());
        }
    }

    // DB-7: Education requires organisation
    if kind == EntryKind::Education && org_trimmed.is_none() {
        return Err("Education entry requires organisation (DB-7).".to_string());
    }

    // Month format validation
    if let Some(s) = start_trimmed {
        validate_month(s).map_err(|e| e.to_string())?;
    }
    if let Some(e) = end_trimmed {
        validate_month(e).map_err(|err| err.to_string())?;
    }

    // DB-8: end_month >= start_month
    validate_month_range(start_trimmed, end_trimmed).map_err(|e| e.to_string())?;

    Ok(())
}

/// Validate highlight body.
pub fn validate_highlight_form(body: &str) -> Result<(), &'static str> {
    if body.trim().is_empty() {
        return Err("Highlight body cannot be empty.");
    }
    Ok(())
}

/// Trait for items that have a sort order.
pub trait HasSortOrder {
    fn sort_order(&self) -> i64;
    fn set_sort_order(&mut self, order: i64);
}

impl HasSortOrder for Highlight {
    fn sort_order(&self) -> i64 {
        self.sort_order
    }
    fn set_sort_order(&mut self, order: i64) {
        self.sort_order = order;
    }
}

/// Reorder an item in a list up or down, swapping their sort_order values (GUI-1).
pub fn reorder_items<T: HasSortOrder>(items: &mut [T], index: usize, up: bool) -> bool {
    if up {
        if index == 0 || index >= items.len() {
            return false;
        }
        let order_curr = items[index].sort_order();
        let order_prev = items[index - 1].sort_order();
        // If sort_orders are identical, assign distinct orders
        let (new_curr, new_prev) = if order_curr == order_prev {
            (order_prev, order_prev + 1)
        } else {
            (order_prev, order_curr)
        };
        items[index].set_sort_order(new_curr);
        items[index - 1].set_sort_order(new_prev);
        items.swap(index, index - 1);
        true
    } else {
        if index + 1 >= items.len() {
            return false;
        }
        let order_curr = items[index].sort_order();
        let order_next = items[index + 1].sort_order();
        let (new_curr, new_next) = if order_curr == order_next {
            (order_next + 1, order_next)
        } else {
            (order_next, order_curr)
        };
        items[index].set_sort_order(new_curr);
        items[index + 1].set_sort_order(new_next);
        items.swap(index, index + 1);
        true
    }
}

#[component]
pub fn VaultScreen() -> Element {
    let mut section = use_signal(|| VaultSection::Profile);
    let banner_msg = use_signal(|| None::<(bool, String)>);

    rsx! {
        div { class: "vault-screen-view",
            // Sub-navigation bar
            div { class: "vault-subnav-bar",
                for sec in [VaultSection::Profile, VaultSection::Entries, VaultSection::Skills, VaultSection::Tags] {
                    button {
                        key: "{sec:?}",
                        class: if section() == sec { "subnav-btn active" } else { "subnav-btn" },
                        onclick: move |_| section.set(sec),
                        match sec {
                            VaultSection::Profile => "Profile & Links",
                            VaultSection::Entries => "Entries & Highlights",
                            VaultSection::Skills => "Skills",
                            VaultSection::Tags => "Tags",
                        }
                    }
                }
            }

            // Notification banner
            if let Some((is_err, msg)) = banner_msg.read().as_ref() {
                div {
                    class: if *is_err { "alert-banner alert-danger" } else { "alert-banner alert-success" },
                    span { "{msg}" }
                }
            }

            // Section Render
            match section() {
                VaultSection::Profile => rsx! { ProfileEditor { banner_msg: banner_msg } },
                VaultSection::Entries => rsx! { EntriesEditor { banner_msg: banner_msg } },
                VaultSection::Skills => rsx! { SkillsEditor { banner_msg: banner_msg } },
                VaultSection::Tags => rsx! { TagsEditor { banner_msg: banner_msg } },
            }
        }
    }
}

#[component]
fn ProfileEditor(mut banner_msg: Signal<Option<(bool, String)>>) -> Element {
    let pool = use_context::<SqlitePool>();
    let mut ctx = use_context::<GuiContext>();
    let refresh_count = (ctx.refresh_trigger)();

    let pool_p = pool.clone();
    let profile_res = use_resource(move || {
        let pool = pool_p.clone();
        let _ = refresh_count;
        async move {
            let p = get_profile(&pool).await?;
            let links = list_profile_links(&pool).await?;
            Ok::<_, CoreError>((p, links))
        }
    });

    let data_opt = profile_res.read();
    let (profile, links) = match &*data_opt {
        Some(Ok((p, l))) => (p.clone(), l.clone()),
        _ => (None, Vec::new()),
    };

    let p = profile.unwrap_or_else(|| Profile {
        id: 1,
        full_name: String::new(),
        email: String::new(),
        phone: None,
        location: None,
        headline: None,
        updated_at: String::new(),
    });

    let mut name_sig = use_signal(|| p.full_name.clone());
    let mut email_sig = use_signal(|| p.email.clone());
    let mut phone_sig = use_signal(|| p.phone.clone().unwrap_or_default());
    let mut loc_sig = use_signal(|| p.location.clone().unwrap_or_default());
    let mut headline_sig = use_signal(|| p.headline.clone().unwrap_or_default());

    // Link form signals
    let mut new_link_label = use_signal(String::new);
    let mut new_link_url = use_signal(String::new);

    rsx! {
        div { class: "profile-editor-layout",
            div { class: "card",
                h3 { class: "card-title", "Career Profile" }
                div { class: "form-row-2col",
                    div { class: "form-group",
                        label { "Full Name *" }
                        input {
                            r#type: "text",
                            class: "input-field",
                            value: "{name_sig.read()}",
                            oninput: move |e| name_sig.set(e.value()),
                        }
                    }
                    div { class: "form-group",
                        label { "Email *" }
                        input {
                            r#type: "email",
                            class: "input-field",
                            value: "{email_sig.read()}",
                            oninput: move |e| email_sig.set(e.value()),
                        }
                    }
                }
                div { class: "form-row-2col",
                    div { class: "form-group",
                        label { "Phone" }
                        input {
                            r#type: "text",
                            class: "input-field",
                            value: "{phone_sig.read()}",
                            oninput: move |e| phone_sig.set(e.value()),
                        }
                    }
                    div { class: "form-group",
                        label { "Location" }
                        input {
                            r#type: "text",
                            class: "input-field",
                            value: "{loc_sig.read()}",
                            oninput: move |e| loc_sig.set(e.value()),
                        }
                    }
                }
                div { class: "form-group",
                    label { "Headline" }
                    input {
                        r#type: "text",
                        class: "input-field",
                        value: "{headline_sig.read()}",
                        oninput: move |e| headline_sig.set(e.value()),
                    }
                }

                button {
                    class: "btn btn-primary",
                    onclick: {
                        let pool = pool.clone();
                        move |_| {
                            let name = name_sig.read().clone();
                            let email = email_sig.read().clone();
                            if let Err(e) = validate_profile_form(&name, &email) {
                                banner_msg.set(Some((true, e.to_string())));
                                return;
                            }

                            let input = ProfileInput {
                                full_name: name,
                                email,
                                phone: Some(phone_sig.read().clone()),
                                location: Some(loc_sig.read().clone()),
                                headline: Some(headline_sig.read().clone()),
                            };

                            let pool = pool.clone();
                            spawn(async move {
                                match update_profile(&pool, &input).await {
                                    Ok(_) => {
                                        banner_msg.set(Some((false, "Profile updated successfully!".to_string())));
                                        ctx.refresh_trigger += 1;
                                    }
                                    Err(err) => {
                                        banner_msg.set(Some((true, format!("Failed to update profile: {}", err))));
                                    }
                                }
                            });
                        }
                    },
                    "Save Profile"
                }
            }

            // Links Card
            div { class: "card",
                h3 { class: "card-title", "Profile Links" }
                if links.is_empty() {
                    p { class: "text-muted", "No profile links yet." }
                } else {
                    div { class: "links-list",
                        for link in &links {
                            {
                                let link_id = link.id.clone();
                                rsx! {
                                    div { key: "{link.id}", class: "link-row",
                                        div { class: "link-info",
                                            strong { "{link.label}" }
                                            span { class: "link-url", "{link.url}" }
                                        }
                                        button {
                                            class: "btn btn-danger btn-xs",
                                            onclick: {
                                                let pool = pool.clone();
                                                let id = link_id.clone();
                                                move |_| {
                                                    let pool = pool.clone();
                                                    let id = id.clone();
                                                    spawn(async move {
                                                        let _ = delete_profile_link(&pool, &id).await;
                                                        ctx.refresh_trigger += 1;
                                                    });
                                                }
                                            },
                                            "Remove"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                div { class: "add-link-form",
                    h4 { class: "subheading", "Add Link" }
                    div { class: "form-row-2col",
                        input {
                            r#type: "text",
                            class: "input-field",
                            placeholder: "Label (e.g. GitHub)",
                            value: "{new_link_label.read()}",
                            oninput: move |e| new_link_label.set(e.value()),
                        }
                        input {
                            r#type: "url",
                            class: "input-field",
                            placeholder: "URL (https://...)",
                            value: "{new_link_url.read()}",
                            oninput: move |e| new_link_url.set(e.value()),
                        }
                    }
                    button {
                        class: "btn btn-secondary btn-sm",
                        onclick: {
                            let pool = pool.clone();
                            move |_| {
                                let label = new_link_label.read().clone();
                                let url = new_link_url.read().clone();
                                if label.trim().is_empty() || url.trim().is_empty() {
                                    banner_msg.set(Some((true, "Label and URL cannot be empty.".to_string())));
                                    return;
                                }
                                let pool = pool.clone();
                                spawn(async move {
                                    let new_l = NewProfileLink {
                                        id: None,
                                        label,
                                        url,
                                        sort_order: Some(0),
                                    };
                                    if let Err(e) = add_profile_link(&pool, &new_l).await {
                                        banner_msg.set(Some((true, e.to_string())));
                                    } else {
                                        new_link_label.set(String::new());
                                        new_link_url.set(String::new());
                                        ctx.refresh_trigger += 1;
                                    }
                                });
                            }
                        },
                        "+ Add Link"
                    }
                }
            }
        }
    }
}

#[component]
fn EntriesEditor(mut banner_msg: Signal<Option<(bool, String)>>) -> Element {
    let pool = use_context::<SqlitePool>();
    let mut ctx = use_context::<GuiContext>();
    let refresh_count = (ctx.refresh_trigger)();

    let pool_e = pool.clone();
    let entries_res = use_resource(move || {
        let pool = pool_e.clone();
        let _ = refresh_count;
        async move {
            let entries = list_entries(&pool, false).await?;
            let highlights = list_all_highlights(&pool, false).await?;
            let tags = list_tags(&pool).await?;
            Ok::<_, CoreError>((entries, highlights, tags))
        }
    });

    let data_opt = entries_res.read();
    let (entries, highlights, _tags) = match &*data_opt {
        Some(Ok((e, h, t))) => (e.clone(), h.clone(), t.clone()),
        _ => (Vec::new(), Vec::new(), Vec::new()),
    };

    let mut show_add_entry = use_signal(|| false);
    let mut entry_kind_sig = use_signal(|| EntryKind::Experience);
    let mut title_sig = use_signal(String::new);
    let mut org_sig = use_signal(String::new);
    let mut loc_sig = use_signal(String::new);
    let mut start_sig = use_signal(String::new);
    let mut end_sig = use_signal(String::new);
    let mut desc_sig = use_signal(String::new);

    // Highlight form
    let mut selected_entry_id = use_signal(|| None::<String>);
    let mut new_hl_body = use_signal(String::new);

    rsx! {
        div { class: "entries-editor-view",
            div { class: "entries-header-row",
                h3 { class: "screen-title", "Entries & Highlights ({entries.len()})" }
                button {
                    class: "btn btn-primary",
                    onclick: move |_| show_add_entry.set(!show_add_entry()),
                    if show_add_entry() { "Cancel" } else { "+ Add Entry" }
                }
            }

            // Add Entry Form
            if show_add_entry() {
                div { class: "card add-entry-card",
                    h4 { class: "card-title", "New Entry" }
                    div { class: "form-row-2col",
                        div { class: "form-group",
                            label { "Kind *" }
                            select {
                                class: "input-field",
                                onchange: move |e| {
                                    entry_kind_sig.set(match e.value().as_str() {
                                        "project" => EntryKind::Project,
                                        "education" => EntryKind::Education,
                                        "certification" => EntryKind::Certification,
                                        _ => EntryKind::Experience,
                                    });
                                },
                                option { value: "experience", "Experience" }
                                option { value: "project", "Project" }
                                option { value: "education", "Education" }
                                option { value: "certification", "Certification" }
                            }
                        }
                        div { class: "form-group",
                            label { "Title / Role *" }
                            input {
                                r#type: "text",
                                class: "input-field",
                                placeholder: "e.g. Senior Software Engineer",
                                value: "{title_sig.read()}",
                                oninput: move |e| title_sig.set(e.value()),
                            }
                        }
                    }

                    div { class: "form-row-2col",
                        div { class: "form-group",
                            label {
                                if entry_kind_sig() == EntryKind::Experience || entry_kind_sig() == EntryKind::Education {
                                    "Organisation * (DB-7)"
                                } else {
                                    "Organisation"
                                }
                            }
                            input {
                                r#type: "text",
                                class: "input-field",
                                placeholder: "e.g. Acme Corp",
                                value: "{org_sig.read()}",
                                oninput: move |e| org_sig.set(e.value()),
                            }
                        }
                        div { class: "form-group",
                            label { "Location" }
                            input {
                                r#type: "text",
                                class: "input-field",
                                placeholder: "e.g. San Francisco, CA",
                                value: "{loc_sig.read()}",
                                oninput: move |e| loc_sig.set(e.value()),
                            }
                        }
                    }

                    div { class: "form-row-2col",
                        div { class: "form-group",
                            label {
                                if entry_kind_sig() == EntryKind::Experience {
                                    "Start Month * (YYYY-MM, DB-7)"
                                } else {
                                    "Start Month (YYYY-MM)"
                                }
                            }
                            input {
                                r#type: "text",
                                class: "input-field font-mono",
                                placeholder: "2023-01",
                                value: "{start_sig.read()}",
                                oninput: move |e| start_sig.set(e.value()),
                            }
                        }
                        div { class: "form-group",
                            label { "End Month (YYYY-MM, leave blank for current)" }
                            input {
                                r#type: "text",
                                class: "input-field font-mono",
                                placeholder: "2025-06",
                                value: "{end_sig.read()}",
                                oninput: move |e| end_sig.set(e.value()),
                            }
                        }
                    }

                    div { class: "form-group",
                        label { "Description" }
                        textarea {
                            class: "textarea-field",
                            rows: "3",
                            placeholder: "Optional summary of the entry...",
                            value: "{desc_sig.read()}",
                            oninput: move |e| desc_sig.set(e.value()),
                        }
                    }

                    button {
                        class: "btn btn-primary",
                        onclick: {
                            let pool = pool.clone();
                            move |_| {
                                let title = title_sig.read().clone();
                                let kind = entry_kind_sig();
                                let org = org_sig.read().clone();
                                let start = start_sig.read().clone();
                                let end = end_sig.read().clone();
                                let desc = desc_sig.read().clone();
                                let loc = loc_sig.read().clone();

                                if let Err(e) = validate_entry_form(
                                    kind,
                                    &title,
                                    Some(&org),
                                    Some(&start),
                                    Some(&end),
                                ) {
                                    banner_msg.set(Some((true, e)));
                                    return;
                                }

                                let new_entry = NewEntry {
                                    id: None,
                                    kind,
                                    title,
                                    organisation: if org.trim().is_empty() { None } else { Some(org) },
                                    location: if loc.trim().is_empty() { None } else { Some(loc) },
                                    url: None,
                                    description: if desc.trim().is_empty() { None } else { Some(desc) },
                                    start_month: if start.trim().is_empty() { None } else { Some(start) },
                                    end_month: if end.trim().is_empty() { None } else { Some(end) },
                                    sort_order: Some(0),
                                    archived_at: None,
                                };

                                let pool = pool.clone();
                                spawn(async move {
                                    match create_entry(&pool, &new_entry).await {
                                        Ok(_) => {
                                            banner_msg.set(Some((false, "Entry created successfully!".to_string())));
                                            show_add_entry.set(false);
                                            title_sig.set(String::new());
                                            org_sig.set(String::new());
                                            start_sig.set(String::new());
                                            end_sig.set(String::new());
                                            desc_sig.set(String::new());
                                            ctx.refresh_trigger += 1;
                                        }
                                        Err(err) => {
                                            banner_msg.set(Some((true, err.to_string())));
                                        }
                                    }
                                });
                            }
                        },
                        "Save Entry"
                    }
                }
            }

            // Entries List
            if entries.is_empty() {
                div { class: "empty-state-card",
                    h3 { "No Entries Recorded" }
                    p { "Add your experience, projects, education, or certifications above." }
                }
            } else {
                div { class: "entries-stack",
                    for entry in &entries {
                        {
                            let entry_id = entry.id.clone();
                            let entry_kind_str = entry.kind.as_str().to_string();
                            let mut entry_hls: Vec<Highlight> = highlights
                                .iter()
                                .filter(|h| h.entry_id == entry_id)
                                .cloned()
                                .collect();
                            entry_hls.sort_by_key(|h| h.sort_order);

                            rsx! {
                                div { key: "{entry.id}", class: "card entry-item-card",
                                    div { class: "entry-card-header",
                                        div { class: "entry-title-row",
                                            span { class: "badge badge-kind", "{entry_kind_str}" }
                                            strong { class: "entry-title", "{entry.title}" }
                                            if let Some(org) = &entry.organisation {
                                                span { class: "entry-org", "at {org}" }
                                            }
                                        }
                                        div { class: "entry-actions-row",
                                            button {
                                                class: "btn btn-danger btn-xs",
                                                title: "Archive entry (DB-6 soft delete)",
                                                onclick: {
                                                    let pool = pool.clone();
                                                    let id = entry_id.clone();
                                                    move |_| {
                                                        let pool = pool.clone();
                                                        let id = id.clone();
                                                        spawn(async move {
                                                            if let Err(e) = soft_delete_entry(&pool, &id).await {
                                                                banner_msg.set(Some((true, format!("Failed to archive: {}", e))));
                                                            } else {
                                                                ctx.refresh_trigger += 1;
                                                            }
                                                        });
                                                    }
                                                },
                                                "Archive (DB-6)"
                                            }
                                        }
                                    }

                                    // Entry Details
                                    div { class: "entry-meta-row",
                                        span { class: "font-mono font-xs text-muted",
                                            "{entry.start_month.as_deref().unwrap_or(\"\")} – {entry.end_month.as_deref().unwrap_or(\"Present\")}"
                                        }
                                        if let Some(loc) = &entry.location {
                                            span { class: "meta-dot", "•" }
                                            span { class: "text-muted font-xs", "{loc}" }
                                        }
                                    }

                                    if let Some(desc) = &entry.description {
                                        p { class: "entry-desc", "{desc}" }
                                    }

                                    // Highlights list (GUI-1)
                                    div { class: "highlights-subcontainer",
                                        h5 { class: "highlights-title", "Highlights ({entry_hls.len()})" }
                                        for (hl_idx, hl) in entry_hls.iter().enumerate() {
                                            {
                                                let hl_id = hl.id.clone();
                                                let is_first = hl_idx == 0;
                                                let is_last = hl_idx + 1 == entry_hls.len();
                                                rsx! {
                                                    div { key: "{hl.id}", class: "highlight-item-row",
                                                        span { class: "bullet-marker", "•" }
                                                        span { class: "hl-body", "{hl.body}" }
                                                        div { class: "hl-controls",
                                                            button {
                                                                class: "btn-icon",
                                                                disabled: is_first,
                                                                title: "Move up (reorder sort_order)",
                                                                onclick: {
                                                                    let pool = pool.clone();
                                                                    let mut hls_clone = entry_hls.clone();
                                                                    move |_| {
                                                                        if reorder_items(&mut hls_clone, hl_idx, true) {
                                                                            let pool = pool.clone();
                                                                            let hls_to_save = hls_clone.clone();
                                                                            spawn(async move {
                                                                                for h in &hls_to_save {
                                                                                    let _ = update_highlight(&pool, h).await;
                                                                                }
                                                                                ctx.refresh_trigger += 1;
                                                                            });
                                                                        }
                                                                    }
                                                                },
                                                                "▲"
                                                            }
                                                            button {
                                                                class: "btn-icon",
                                                                disabled: is_last,
                                                                title: "Move down (reorder sort_order)",
                                                                onclick: {
                                                                    let pool = pool.clone();
                                                                    let mut hls_clone = entry_hls.clone();
                                                                    move |_| {
                                                                        if reorder_items(&mut hls_clone, hl_idx, false) {
                                                                            let pool = pool.clone();
                                                                            let hls_to_save = hls_clone.clone();
                                                                            spawn(async move {
                                                                                for h in &hls_to_save {
                                                                                    let _ = update_highlight(&pool, h).await;
                                                                                }
                                                                                ctx.refresh_trigger += 1;
                                                                            });
                                                                        }
                                                                    }
                                                                },
                                                                "▼"
                                                            }
                                                            button {
                                                                class: "btn btn-danger btn-xs",
                                                                title: "Archive highlight",
                                                                onclick: {
                                                                    let pool = pool.clone();
                                                                    let id = hl_id.clone();
                                                                    move |_| {
                                                                        let pool = pool.clone();
                                                                        let id = id.clone();
                                                                        spawn(async move {
                                                                            let _ = soft_delete_highlight(&pool, &id).await;
                                                                            ctx.refresh_trigger += 1;
                                                                        });
                                                                    }
                                                                },
                                                                "Archive"
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }

                                        // Add Highlight form for this entry
                                        div { class: "add-hl-inline-form",
                                            input {
                                                r#type: "text",
                                                class: "input-field hl-input",
                                                placeholder: "New highlight bullet text...",
                                                value: if selected_entry_id() == Some(entry_id.clone()) { new_hl_body.read().clone() } else { String::new() },
                                                oninput: {
                                                    let eid = entry_id.clone();
                                                    move |e| {
                                                        selected_entry_id.set(Some(eid.clone()));
                                                        new_hl_body.set(e.value());
                                                    }
                                                },
                                            }
                                            button {
                                                class: "btn btn-secondary btn-sm",
                                                onclick: {
                                                    let pool = pool.clone();
                                                    let eid = entry_id.clone();
                                                    let next_order = entry_hls.len() as i64;
                                                    move |_| {
                                                        let body = new_hl_body.read().clone();
                                                        if let Err(e) = validate_highlight_form(&body) {
                                                            banner_msg.set(Some((true, e.to_string())));
                                                            return;
                                                        }

                                                        let new_h = NewHighlight {
                                                            id: None,
                                                            entry_id: eid.clone(),
                                                            body,
                                                            sort_order: Some(next_order),
                                                            archived_at: None,
                                                        };

                                                        let pool = pool.clone();
                                                        spawn(async move {
                                                            match create_highlight(&pool, &new_h).await {
                                                                Ok(_) => {
                                                                    new_hl_body.set(String::new());
                                                                    ctx.refresh_trigger += 1;
                                                                }
                                                                Err(err) => {
                                                                    banner_msg.set(Some((true, err.to_string())));
                                                                }
                                                            }
                                                        });
                                                    }
                                                },
                                                "+ Add Highlight"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn SkillsEditor(mut banner_msg: Signal<Option<(bool, String)>>) -> Element {
    let pool = use_context::<SqlitePool>();
    let mut ctx = use_context::<GuiContext>();
    let refresh_count = (ctx.refresh_trigger)();

    let pool_s = pool.clone();
    let skills_res = use_resource(move || {
        let pool = pool_s.clone();
        let _ = refresh_count;
        async move { list_skills(&pool).await }
    });

    let skills_data = skills_res.read();
    let skills_list: Vec<Skill> = match &*skills_data {
        Some(Ok(l)) => l.clone(),
        _ => Vec::new(),
    };

    let mut skill_name = use_signal(String::new);
    let mut skill_cat = use_signal(String::new);

    rsx! {
        div { class: "skills-editor-view",
            div { class: "card",
                h3 { class: "card-title", "Skills ({skills_list.len()})" }
                div { class: "form-row-2col",
                    input {
                        r#type: "text",
                        class: "input-field",
                        placeholder: "Skill Name * (e.g. Rust, PyTorch)",
                        value: "{skill_name.read()}",
                        oninput: move |e| skill_name.set(e.value()),
                    }
                    input {
                        r#type: "text",
                        class: "input-field",
                        placeholder: "Category (e.g. Languages, Tools)",
                        value: "{skill_cat.read()}",
                        oninput: move |e| skill_cat.set(e.value()),
                    }
                }
                button {
                    class: "btn btn-primary btn-sm",
                    onclick: {
                        let pool = pool.clone();
                        move |_| {
                            let name = skill_name.read().clone();
                            let cat = skill_cat.read().clone();
                            if name.trim().is_empty() {
                                banner_msg.set(Some((true, "Skill name cannot be empty.".to_string())));
                                return;
                            }
                            let pool = pool.clone();
                            spawn(async move {
                                let cat_opt = if cat.trim().is_empty() { None } else { Some(cat.as_str()) };
                                match add_skill(&pool, &name, cat_opt, 0).await {
                                    Ok(_) => {
                                        skill_name.set(String::new());
                                        skill_cat.set(String::new());
                                        ctx.refresh_trigger += 1;
                                    }
                                    Err(e) => {
                                        banner_msg.set(Some((true, e.to_string())));
                                    }
                                }
                            });
                        }
                    },
                    "+ Add Skill"
                }

                div { class: "skills-chips-container",
                    for skill in &skills_list {
                        {
                            let s_id = skill.id.clone();
                            rsx! {
                                div { key: "{skill.id}", class: "skill-chip",
                                    span { class: "skill-name", "{skill.name}" }
                                    if let Some(cat) = &skill.category {
                                        span { class: "skill-cat", "({cat})" }
                                    }
                                    button {
                                        class: "chip-delete-btn",
                                        title: "Delete skill",
                                        onclick: {
                                            let pool = pool.clone();
                                            let id = s_id.clone();
                                            move |_| {
                                                let pool = pool.clone();
                                                let id = id.clone();
                                                spawn(async move {
                                                    let _ = delete_skill(&pool, &id).await;
                                                    ctx.refresh_trigger += 1;
                                                });
                                            }
                                        },
                                        "✕"
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn TagsEditor(mut banner_msg: Signal<Option<(bool, String)>>) -> Element {
    let pool = use_context::<SqlitePool>();
    let mut ctx = use_context::<GuiContext>();
    let refresh_count = (ctx.refresh_trigger)();

    let pool_t = pool.clone();
    let tags_res = use_resource(move || {
        let pool = pool_t.clone();
        let _ = refresh_count;
        async move { list_tags(&pool).await }
    });

    let data_opt = tags_res.read();
    let tags_list: Vec<Tag> = match &*data_opt {
        Some(Ok(t)) => t.clone(),
        _ => Vec::new(),
    };

    let mut tag_label = use_signal(String::new);
    let effective_slug = normalize_slug(&tag_label.read()).unwrap_or_default();

    rsx! {
        div { class: "tags-editor-view",
            div { class: "card",
                h3 { class: "card-title", "Tags ({tags_list.len()})" }
                p { class: "card-subtitle",
                    "Tags categorize entries and highlights. Slugs are automatically normalized on write (DB-9)."
                }

                div { class: "form-row-2col",
                    div { class: "form-group",
                        label { "Label *" }
                        input {
                            r#type: "text",
                            class: "input-field",
                            placeholder: "e.g. Risk Management",
                            value: "{tag_label.read()}",
                            oninput: move |e| tag_label.set(e.value()),
                        }
                    }
                    div { class: "form-group",
                        label { "Slug (Auto-normalized, DB-9)" }
                        input {
                            r#type: "text",
                            class: "input-field font-mono",
                            placeholder: "risk-management",
                            value: "{effective_slug}",
                            readonly: true,
                        }
                    }
                }

                button {
                    class: "btn btn-primary btn-sm",
                    onclick: {
                        let pool = pool.clone();
                        let slug = effective_slug.clone();
                        move |_| {
                            let label = tag_label.read().clone();
                            if label.trim().is_empty() {
                                banner_msg.set(Some((true, "Tag label cannot be empty.".to_string())));
                                return;
                            }
                            let pool = pool.clone();
                            let s = slug.clone();
                            spawn(async move {
                                match create_tag(&pool, &s, &label).await {
                                    Ok(_) => {
                                        tag_label.set(String::new());
                                        ctx.refresh_trigger += 1;
                                    }
                                    Err(e) => {
                                        banner_msg.set(Some((true, e.to_string())));
                                    }
                                }
                            });
                        }
                    },
                    "+ Add Tag"
                }

                div { class: "tags-chips-container",
                    for tag in &tags_list {
                        div { key: "{tag.id}", class: "tag-chip",
                            span { class: "tag-label", "{tag.label}" }
                            span { class: "tag-slug font-mono font-xs text-muted", "({tag.slug})" }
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

    struct DummyHighlight {
        pub order: i64,
        pub body: &'static str,
    }

    impl HasSortOrder for DummyHighlight {
        fn sort_order(&self) -> i64 {
            self.order
        }
        fn set_sort_order(&mut self, order: i64) {
            self.order = order;
        }
    }

    #[test]
    fn test_reorder_items_up_and_down() {
        let mut list = vec![
            DummyHighlight {
                order: 0,
                body: "A",
            },
            DummyHighlight {
                order: 1,
                body: "B",
            },
            DummyHighlight {
                order: 2,
                body: "C",
            },
        ];

        // Move B up
        assert!(reorder_items(&mut list, 1, true));
        assert_eq!(list[0].body, "B");
        assert_eq!(list[1].body, "A");
        assert_eq!(list[0].order, 0);
        assert_eq!(list[1].order, 1);

        // Move B up at index 0 returns false
        assert!(!reorder_items(&mut list, 0, true));

        // Move B down
        assert!(reorder_items(&mut list, 0, false));
        assert_eq!(list[0].body, "A");
        assert_eq!(list[1].body, "B");

        // Move C down at last index returns false
        assert!(!reorder_items(&mut list, 2, false));
    }

    #[test]
    fn test_validate_profile_form() {
        assert!(validate_profile_form("Jane Doe", "jane@example.com").is_ok());
        assert!(validate_profile_form("", "jane@example.com").is_err());
        assert!(validate_profile_form("Jane Doe", "   ").is_err());
    }

    #[test]
    fn test_validate_entry_form_db7_and_db8() {
        // Experience requires org and start_month (DB-7)
        assert!(validate_entry_form(
            EntryKind::Experience,
            "Engineer",
            None,
            Some("2023-01"),
            None
        )
        .is_err());
        assert!(
            validate_entry_form(EntryKind::Experience, "Engineer", Some("Acme"), None, None)
                .is_err()
        );
        assert!(validate_entry_form(
            EntryKind::Experience,
            "Engineer",
            Some("Acme"),
            Some("2023-01"),
            None
        )
        .is_ok());

        // Education requires org (DB-7)
        assert!(validate_entry_form(EntryKind::Education, "B.S.", None, None, None).is_err());
        assert!(
            validate_entry_form(EntryKind::Education, "B.S.", Some("Berkeley"), None, None).is_ok()
        );

        // DB-8: end not before start
        assert!(validate_entry_form(
            EntryKind::Project,
            "Quire",
            None,
            Some("2025-06"),
            Some("2025-01")
        )
        .is_err());
        assert!(validate_entry_form(
            EntryKind::Project,
            "Quire",
            None,
            Some("2025-01"),
            Some("2025-06")
        )
        .is_ok());
    }

    #[test]
    fn test_validate_highlight_form() {
        assert!(validate_highlight_form("Built distributed consensus").is_ok());
        assert!(validate_highlight_form("   ").is_err());
    }
}
