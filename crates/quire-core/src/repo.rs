//! Repository CRUD operations for Quire vault tables (SPEC 5.1, 5.2, 5.4).

use sqlx::SqlitePool;

use crate::error::CoreError;
use crate::models::{
    new_id, normalize_slug, now_rfc3339, validate_month_range, Artifact, Entry, EntryKind,
    EntryTag, Highlight, HighlightTag, NewEntry, NewHighlight, NewProfileLink, NewTag, Profile,
    ProfileInput, ProfileLink, Skill, Tag, Template,
};

// ---------------------------------------------------------------------------
// Profile Repository
// ---------------------------------------------------------------------------

/// Retrieve the single user profile (SPEC 5.2).
pub async fn get_profile(pool: &SqlitePool) -> Result<Option<Profile>, CoreError> {
    sqlx::query_as::<_, Profile>(
        "SELECT id, full_name, email, phone, location, headline, updated_at \
         FROM profile WHERE id = 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(CoreError::Database)
}

/// Create or update the user profile, setting `updated_at` (DB-2).
pub async fn update_profile(pool: &SqlitePool, input: &ProfileInput) -> Result<Profile, CoreError> {
    if input.full_name.trim().is_empty() {
        return Err(CoreError::Validation(
            "profile full_name cannot be empty".into(),
        ));
    }
    if input.email.trim().is_empty() {
        return Err(CoreError::Validation(
            "profile email cannot be empty".into(),
        ));
    }

    let updated_at = now_rfc3339();

    sqlx::query(
        "INSERT INTO profile (id, full_name, email, phone, location, headline, updated_at) \
         VALUES (1, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(id) DO UPDATE SET \
             full_name = excluded.full_name, \
             email = excluded.email, \
             phone = excluded.phone, \
             location = excluded.location, \
             headline = excluded.headline, \
             updated_at = excluded.updated_at",
    )
    .bind(input.full_name.trim())
    .bind(input.email.trim())
    .bind(input.phone.as_deref().map(str::trim))
    .bind(input.location.as_deref().map(str::trim))
    .bind(input.headline.as_deref().map(str::trim))
    .bind(&updated_at)
    .execute(pool)
    .await
    .map_err(CoreError::Database)?;

    get_profile(pool)
        .await?
        .ok_or_else(|| CoreError::NotFound("profile not found after update".into()))
}

// ---------------------------------------------------------------------------
// Profile Links Repository
// ---------------------------------------------------------------------------

/// Add a new profile link.
pub async fn add_profile_link(
    pool: &SqlitePool,
    link: &NewProfileLink,
) -> Result<ProfileLink, CoreError> {
    if link.label.trim().is_empty() {
        return Err(CoreError::Validation(
            "profile link label cannot be empty".into(),
        ));
    }
    if link.url.trim().is_empty() {
        return Err(CoreError::Validation(
            "profile link url cannot be empty".into(),
        ));
    }

    let id = link.id.clone().unwrap_or_else(new_id);
    let sort_order = link.sort_order.unwrap_or(0);

    sqlx::query(
        "INSERT INTO profile_links (id, label, url, sort_order) \
         VALUES (?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(link.label.trim())
    .bind(link.url.trim())
    .bind(sort_order)
    .execute(pool)
    .await
    .map_err(CoreError::Database)?;

    Ok(ProfileLink {
        id,
        label: link.label.trim().to_string(),
        url: link.url.trim().to_string(),
        sort_order,
    })
}

/// List all profile links sorted by `sort_order` then `label`.
pub async fn list_profile_links(pool: &SqlitePool) -> Result<Vec<ProfileLink>, CoreError> {
    sqlx::query_as::<_, ProfileLink>(
        "SELECT id, label, url, sort_order FROM profile_links ORDER BY sort_order ASC, label ASC",
    )
    .fetch_all(pool)
    .await
    .map_err(CoreError::Database)
}

/// Retrieve a single profile link by ID.
pub async fn get_profile_link(
    pool: &SqlitePool,
    id: &str,
) -> Result<Option<ProfileLink>, CoreError> {
    sqlx::query_as::<_, ProfileLink>(
        "SELECT id, label, url, sort_order FROM profile_links WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(CoreError::Database)
}

/// Update an existing profile link.
pub async fn update_profile_link(
    pool: &SqlitePool,
    link: &ProfileLink,
) -> Result<ProfileLink, CoreError> {
    if link.label.trim().is_empty() {
        return Err(CoreError::Validation(
            "profile link label cannot be empty".into(),
        ));
    }
    if link.url.trim().is_empty() {
        return Err(CoreError::Validation(
            "profile link url cannot be empty".into(),
        ));
    }

    let result =
        sqlx::query("UPDATE profile_links SET label = ?, url = ?, sort_order = ? WHERE id = ?")
            .bind(link.label.trim())
            .bind(link.url.trim())
            .bind(link.sort_order)
            .bind(&link.id)
            .execute(pool)
            .await
            .map_err(CoreError::Database)?;

    if result.rows_affected() == 0 {
        return Err(CoreError::NotFound(format!(
            "profile link with id '{}' not found",
            link.id
        )));
    }

    Ok(link.clone())
}

/// Delete a profile link by ID.
pub async fn delete_profile_link(pool: &SqlitePool, id: &str) -> Result<(), CoreError> {
    let result = sqlx::query("DELETE FROM profile_links WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(CoreError::Database)?;

    if result.rows_affected() == 0 {
        return Err(CoreError::NotFound(format!(
            "profile link with id '{id}' not found"
        )));
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Tag Repository
// ---------------------------------------------------------------------------

/// Create a tag with DB-9 slug normalisation.
pub async fn create_tag(pool: &SqlitePool, slug: &str, label: &str) -> Result<Tag, CoreError> {
    let normalized = normalize_slug(slug)?;
    if label.trim().is_empty() {
        return Err(CoreError::Validation("tag label cannot be empty".into()));
    }

    let id = new_id();

    sqlx::query("INSERT INTO tags (id, slug, label) VALUES (?, ?, ?)")
        .bind(&id)
        .bind(&normalized)
        .bind(label.trim())
        .execute(pool)
        .await
        .map_err(CoreError::Database)?;

    Ok(Tag {
        id,
        slug: normalized,
        label: label.trim().to_string(),
    })
}

/// Create a tag from `NewTag` struct.
pub async fn create_tag_from_model(pool: &SqlitePool, tag: &NewTag) -> Result<Tag, CoreError> {
    let normalized = normalize_slug(&tag.slug)?;
    if tag.label.trim().is_empty() {
        return Err(CoreError::Validation("tag label cannot be empty".into()));
    }

    let id = tag.id.clone().unwrap_or_else(new_id);

    sqlx::query("INSERT INTO tags (id, slug, label) VALUES (?, ?, ?)")
        .bind(&id)
        .bind(&normalized)
        .bind(tag.label.trim())
        .execute(pool)
        .await
        .map_err(CoreError::Database)?;

    Ok(Tag {
        id,
        slug: normalized,
        label: tag.label.trim().to_string(),
    })
}

/// Retrieve a tag by ID.
pub async fn get_tag(pool: &SqlitePool, id: &str) -> Result<Option<Tag>, CoreError> {
    sqlx::query_as::<_, Tag>("SELECT id, slug, label FROM tags WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(CoreError::Database)
}

/// Retrieve a tag by slug.
pub async fn get_tag_by_slug(pool: &SqlitePool, slug: &str) -> Result<Option<Tag>, CoreError> {
    let normalized = normalize_slug(slug)?;
    sqlx::query_as::<_, Tag>("SELECT id, slug, label FROM tags WHERE slug = ?")
        .bind(&normalized)
        .fetch_optional(pool)
        .await
        .map_err(CoreError::Database)
}

/// List all tags sorted alphabetically by slug.
pub async fn list_tags(pool: &SqlitePool) -> Result<Vec<Tag>, CoreError> {
    sqlx::query_as::<_, Tag>("SELECT id, slug, label FROM tags ORDER BY slug ASC")
        .fetch_all(pool)
        .await
        .map_err(CoreError::Database)
}

/// Upsert a tag by normalised slug (DB-9), updating its label if the slug already exists.
pub async fn upsert_tag(
    pool: &SqlitePool,
    slug_or_name: &str,
    label: Option<&str>,
) -> Result<Tag, CoreError> {
    let normalized = normalize_slug(slug_or_name)?;
    let effective_label = label
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| slug_or_name.trim());
    if effective_label.is_empty() {
        return Err(CoreError::Validation("tag label cannot be empty".into()));
    }

    let id = new_id();
    sqlx::query(
        "INSERT INTO tags (id, slug, label) VALUES (?, ?, ?) \
         ON CONFLICT(slug) DO UPDATE SET label = excluded.label",
    )
    .bind(&id)
    .bind(&normalized)
    .bind(effective_label)
    .execute(pool)
    .await
    .map_err(CoreError::Database)?;

    get_tag_by_slug(pool, &normalized)
        .await?
        .ok_or_else(|| CoreError::NotFound(format!("tag with slug '{normalized}' not found")))
}

/// Delete a tag by ID.
pub async fn delete_tag(pool: &SqlitePool, id: &str) -> Result<(), CoreError> {
    let result = sqlx::query("DELETE FROM tags WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(CoreError::Database)?;

    if result.rows_affected() == 0 {
        return Err(CoreError::NotFound(format!("tag with id '{id}' not found")));
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Skill Repository
// ---------------------------------------------------------------------------

/// Add a skill to the vault.
pub async fn add_skill(
    pool: &SqlitePool,
    name: &str,
    category: Option<&str>,
    sort_order: i64,
) -> Result<Skill, CoreError> {
    if name.trim().is_empty() {
        return Err(CoreError::Validation("skill name cannot be empty".into()));
    }

    let id = new_id();
    let name_trimmed = name.trim().to_string();
    let cat_trimmed = category
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    sqlx::query("INSERT INTO skills (id, name, category, sort_order) VALUES (?, ?, ?, ?)")
        .bind(&id)
        .bind(&name_trimmed)
        .bind(&cat_trimmed)
        .bind(sort_order)
        .execute(pool)
        .await
        .map_err(CoreError::Database)?;

    Ok(Skill {
        id,
        name: name_trimmed,
        category: cat_trimmed,
        sort_order,
    })
}

/// Retrieve a skill by ID.
pub async fn get_skill(pool: &SqlitePool, id: &str) -> Result<Option<Skill>, CoreError> {
    sqlx::query_as::<_, Skill>("SELECT id, name, category, sort_order FROM skills WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(CoreError::Database)
}

/// List all skills sorted by `sort_order` then `name`.
pub async fn list_skills(pool: &SqlitePool) -> Result<Vec<Skill>, CoreError> {
    sqlx::query_as::<_, Skill>(
        "SELECT id, name, category, sort_order FROM skills ORDER BY sort_order ASC, name ASC",
    )
    .fetch_all(pool)
    .await
    .map_err(CoreError::Database)
}

/// Update an existing skill's name, category, and sort_order.
pub async fn update_skill(pool: &SqlitePool, skill: &Skill) -> Result<Skill, CoreError> {
    let name_trimmed = skill.name.trim();
    if name_trimmed.is_empty() {
        return Err(CoreError::Validation("skill name cannot be empty".into()));
    }
    let cat_trimmed = skill
        .category
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let result =
        sqlx::query("UPDATE skills SET name = ?, category = ?, sort_order = ? WHERE id = ?")
            .bind(name_trimmed)
            .bind(&cat_trimmed)
            .bind(skill.sort_order)
            .bind(&skill.id)
            .execute(pool)
            .await
            .map_err(CoreError::Database)?;

    if result.rows_affected() == 0 {
        return Err(CoreError::NotFound(format!(
            "skill with id '{}' not found",
            skill.id
        )));
    }

    Ok(Skill {
        id: skill.id.clone(),
        name: name_trimmed.to_string(),
        category: cat_trimmed,
        sort_order: skill.sort_order,
    })
}

/// Delete a skill by ID.
pub async fn delete_skill(pool: &SqlitePool, id: &str) -> Result<(), CoreError> {
    let result = sqlx::query("DELETE FROM skills WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(CoreError::Database)?;

    if result.rows_affected() == 0 {
        return Err(CoreError::NotFound(format!(
            "skill with id '{id}' not found"
        )));
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Entry Repository
// ---------------------------------------------------------------------------

/// Validate entry fields against DB-7 and DB-8.
fn validate_entry_fields(
    kind: EntryKind,
    title: &str,
    organisation: Option<&str>,
    start_month: Option<&str>,
    end_month: Option<&str>,
) -> Result<(), CoreError> {
    if title.trim().is_empty() {
        return Err(CoreError::Validation("entry title cannot be empty".into()));
    }

    // DB-7: Experience requires non-empty organisation and start_month
    // DB-7: Education requires non-empty organisation
    match kind {
        EntryKind::Experience => {
            match organisation {
                Some(org) if !org.trim().is_empty() => {}
                _ => {
                    return Err(CoreError::Validation(
                        "experience entry requires non-empty organisation (DB-7)".into(),
                    ))
                }
            }
            match start_month {
                Some(m) if !m.trim().is_empty() => {}
                _ => {
                    return Err(CoreError::Validation(
                        "experience entry requires non-empty start_month (DB-7)".into(),
                    ))
                }
            }
        }
        EntryKind::Education => match organisation {
            Some(org) if !org.trim().is_empty() => {}
            _ => {
                return Err(CoreError::Validation(
                    "education entry requires non-empty organisation (DB-7)".into(),
                ))
            }
        },
        EntryKind::Project | EntryKind::Certification => {}
    }

    // DB-8: Month format and start <= end validation
    validate_month_range(
        start_month.filter(|s| !s.trim().is_empty()),
        end_month.filter(|s| !s.trim().is_empty()),
    )?;

    Ok(())
}

/// Create a new entry in the vault, validating DB-7/8 and setting `updated_at` (DB-2).
pub async fn create_entry(pool: &SqlitePool, entry: &NewEntry) -> Result<Entry, CoreError> {
    let org = entry
        .organisation
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let loc = entry
        .location
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let url = entry
        .url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let desc = entry
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let start = entry
        .start_month
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let end = entry
        .end_month
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    validate_entry_fields(entry.kind, &entry.title, org, start, end)?;

    let id = entry.id.clone().unwrap_or_else(new_id);
    let sort_order = entry.sort_order.unwrap_or(0);
    let updated_at = now_rfc3339();

    sqlx::query(
        "INSERT INTO entries (id, kind, title, organisation, location, url, description, \
         start_month, end_month, sort_order, archived_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(entry.kind.as_str())
    .bind(entry.title.trim())
    .bind(org)
    .bind(loc)
    .bind(url)
    .bind(desc)
    .bind(start)
    .bind(end)
    .bind(sort_order)
    .bind(&entry.archived_at)
    .bind(&updated_at)
    .execute(pool)
    .await
    .map_err(CoreError::Database)?;

    Ok(Entry {
        id,
        kind: entry.kind,
        title: entry.title.trim().to_string(),
        organisation: org.map(str::to_string),
        location: loc.map(str::to_string),
        url: url.map(str::to_string),
        description: desc.map(str::to_string),
        start_month: start.map(str::to_string),
        end_month: end.map(str::to_string),
        sort_order,
        archived_at: entry.archived_at.clone(),
        updated_at,
    })
}

/// Retrieve an entry by ID.
pub async fn get_entry(pool: &SqlitePool, id: &str) -> Result<Option<Entry>, CoreError> {
    sqlx::query_as::<_, Entry>(
        "SELECT id, kind, title, organisation, location, url, description, \
         start_month, end_month, sort_order, archived_at, updated_at \
         FROM entries WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(CoreError::Database)
}

/// List entries, optionally including soft-deleted (archived) entries.
pub async fn list_entries(
    pool: &SqlitePool,
    include_archived: bool,
) -> Result<Vec<Entry>, CoreError> {
    if include_archived {
        sqlx::query_as::<_, Entry>(
            "SELECT id, kind, title, organisation, location, url, description, \
             start_month, end_month, sort_order, archived_at, updated_at \
             FROM entries ORDER BY sort_order ASC, id ASC",
        )
        .fetch_all(pool)
        .await
        .map_err(CoreError::Database)
    } else {
        sqlx::query_as::<_, Entry>(
            "SELECT id, kind, title, organisation, location, url, description, \
             start_month, end_month, sort_order, archived_at, updated_at \
             FROM entries WHERE archived_at IS NULL ORDER BY sort_order ASC, id ASC",
        )
        .fetch_all(pool)
        .await
        .map_err(CoreError::Database)
    }
}

/// Update an entry, validating DB-7/8 and updating `updated_at` (DB-2).
pub async fn update_entry(pool: &SqlitePool, entry: &Entry) -> Result<Entry, CoreError> {
    let org = entry
        .organisation
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let loc = entry
        .location
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let url = entry
        .url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let desc = entry
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let start = entry
        .start_month
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let end = entry
        .end_month
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    validate_entry_fields(entry.kind, &entry.title, org, start, end)?;

    let updated_at = now_rfc3339();

    let result = sqlx::query(
        "UPDATE entries \
         SET kind = ?, title = ?, organisation = ?, location = ?, url = ?, description = ?, \
             start_month = ?, end_month = ?, sort_order = ?, archived_at = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(entry.kind.as_str())
    .bind(entry.title.trim())
    .bind(org)
    .bind(loc)
    .bind(url)
    .bind(desc)
    .bind(start)
    .bind(end)
    .bind(entry.sort_order)
    .bind(&entry.archived_at)
    .bind(&updated_at)
    .bind(&entry.id)
    .execute(pool)
    .await
    .map_err(CoreError::Database)?;

    if result.rows_affected() == 0 {
        return Err(CoreError::NotFound(format!(
            "entry with id '{}' not found",
            entry.id
        )));
    }

    let mut updated = entry.clone();
    updated.updated_at = updated_at;
    Ok(updated)
}

/// Soft-delete an entry by setting `archived_at` and `updated_at` (DB-6, DB-2).
pub async fn soft_delete_entry(pool: &SqlitePool, id: &str) -> Result<(), CoreError> {
    let now = now_rfc3339();
    let result = sqlx::query("UPDATE entries SET archived_at = ?, updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await
        .map_err(CoreError::Database)?;

    if result.rows_affected() == 0 {
        return Err(CoreError::NotFound(format!(
            "entry with id '{id}' not found"
        )));
    }

    Ok(())
}

/// Hard-delete an entry after ensuring no artifact's `selection_json` references it or its highlights (DB-6).
pub async fn hard_delete_entry(pool: &SqlitePool, id: &str) -> Result<(), CoreError> {
    check_db6_entry_referenced(pool, id).await?;

    let result = sqlx::query("DELETE FROM entries WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(CoreError::Database)?;

    if result.rows_affected() == 0 {
        return Err(CoreError::NotFound(format!(
            "entry with id '{id}' not found"
        )));
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Highlight Repository
// ---------------------------------------------------------------------------

/// Create a new highlight belonging to an entry, setting `updated_at` (DB-2).
pub async fn create_highlight(
    pool: &SqlitePool,
    hl: &NewHighlight,
) -> Result<Highlight, CoreError> {
    if hl.body.trim().is_empty() {
        return Err(CoreError::Validation(
            "highlight body cannot be empty".into(),
        ));
    }

    let id = hl.id.clone().unwrap_or_else(new_id);
    let sort_order = hl.sort_order.unwrap_or(0);
    let updated_at = now_rfc3339();

    sqlx::query(
        "INSERT INTO highlights (id, entry_id, body, sort_order, archived_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&hl.entry_id)
    .bind(hl.body.trim())
    .bind(sort_order)
    .bind(&hl.archived_at)
    .bind(&updated_at)
    .execute(pool)
    .await
    .map_err(CoreError::Database)?;

    Ok(Highlight {
        id,
        entry_id: hl.entry_id.clone(),
        body: hl.body.trim().to_string(),
        sort_order,
        archived_at: hl.archived_at.clone(),
        updated_at,
    })
}

/// Retrieve a highlight by ID.
pub async fn get_highlight(pool: &SqlitePool, id: &str) -> Result<Option<Highlight>, CoreError> {
    sqlx::query_as::<_, Highlight>(
        "SELECT id, entry_id, body, sort_order, archived_at, updated_at \
         FROM highlights WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(CoreError::Database)
}

/// List highlights for an entry.
pub async fn list_highlights_for_entry(
    pool: &SqlitePool,
    entry_id: &str,
    include_archived: bool,
) -> Result<Vec<Highlight>, CoreError> {
    if include_archived {
        sqlx::query_as::<_, Highlight>(
            "SELECT id, entry_id, body, sort_order, archived_at, updated_at \
             FROM highlights WHERE entry_id = ? ORDER BY sort_order ASC, id ASC",
        )
        .bind(entry_id)
        .fetch_all(pool)
        .await
        .map_err(CoreError::Database)
    } else {
        sqlx::query_as::<_, Highlight>(
            "SELECT id, entry_id, body, sort_order, archived_at, updated_at \
             FROM highlights WHERE entry_id = ? AND archived_at IS NULL ORDER BY sort_order ASC, id ASC",
        )
        .bind(entry_id)
        .fetch_all(pool)
        .await
        .map_err(CoreError::Database)
    }
}

/// List all highlights across the vault.
pub async fn list_all_highlights(
    pool: &SqlitePool,
    include_archived: bool,
) -> Result<Vec<Highlight>, CoreError> {
    if include_archived {
        sqlx::query_as::<_, Highlight>(
            "SELECT id, entry_id, body, sort_order, archived_at, updated_at \
             FROM highlights ORDER BY sort_order ASC, id ASC",
        )
        .fetch_all(pool)
        .await
        .map_err(CoreError::Database)
    } else {
        sqlx::query_as::<_, Highlight>(
            "SELECT id, entry_id, body, sort_order, archived_at, updated_at \
             FROM highlights WHERE archived_at IS NULL ORDER BY sort_order ASC, id ASC",
        )
        .fetch_all(pool)
        .await
        .map_err(CoreError::Database)
    }
}

/// Update an existing highlight, setting `updated_at` (DB-2).
pub async fn update_highlight(pool: &SqlitePool, hl: &Highlight) -> Result<Highlight, CoreError> {
    if hl.body.trim().is_empty() {
        return Err(CoreError::Validation(
            "highlight body cannot be empty".into(),
        ));
    }

    let updated_at = now_rfc3339();

    let result = sqlx::query(
        "UPDATE highlights \
         SET body = ?, sort_order = ?, archived_at = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(hl.body.trim())
    .bind(hl.sort_order)
    .bind(&hl.archived_at)
    .bind(&updated_at)
    .bind(&hl.id)
    .execute(pool)
    .await
    .map_err(CoreError::Database)?;

    if result.rows_affected() == 0 {
        return Err(CoreError::NotFound(format!(
            "highlight with id '{}' not found",
            hl.id
        )));
    }

    let mut updated = hl.clone();
    updated.updated_at = updated_at;
    Ok(updated)
}

/// Soft-delete a highlight by setting `archived_at` and `updated_at` (DB-6, DB-2).
pub async fn soft_delete_highlight(pool: &SqlitePool, id: &str) -> Result<(), CoreError> {
    let now = now_rfc3339();
    let result = sqlx::query("UPDATE highlights SET archived_at = ?, updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await
        .map_err(CoreError::Database)?;

    if result.rows_affected() == 0 {
        return Err(CoreError::NotFound(format!(
            "highlight with id '{id}' not found"
        )));
    }

    Ok(())
}

/// Hard-delete a highlight after ensuring no artifact's `selection_json` references it (DB-6).
pub async fn hard_delete_highlight(pool: &SqlitePool, id: &str) -> Result<(), CoreError> {
    check_db6_highlight_referenced(pool, id).await?;

    let result = sqlx::query("DELETE FROM highlights WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(CoreError::Database)?;

    if result.rows_affected() == 0 {
        return Err(CoreError::NotFound(format!(
            "highlight with id '{id}' not found"
        )));
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Tag Associations Repository (EntryTag & HighlightTag)
// ---------------------------------------------------------------------------

/// Associate a tag with an entry (weight between 1 and 10).
pub async fn add_entry_tag(
    pool: &SqlitePool,
    entry_id: &str,
    tag_id: &str,
    weight: i64,
    rationale: Option<&str>,
) -> Result<EntryTag, CoreError> {
    if !(1..=10).contains(&weight) {
        return Err(CoreError::Validation(format!(
            "entry tag weight must be between 1 and 10, got {weight}"
        )));
    }

    let rationale_trimmed = rationale
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    sqlx::query(
        "INSERT INTO entry_tags (entry_id, tag_id, weight, rationale) \
         VALUES (?, ?, ?, ?) \
         ON CONFLICT(entry_id, tag_id) DO UPDATE SET \
             weight = excluded.weight, \
             rationale = excluded.rationale",
    )
    .bind(entry_id)
    .bind(tag_id)
    .bind(weight)
    .bind(&rationale_trimmed)
    .execute(pool)
    .await
    .map_err(CoreError::Database)?;

    Ok(EntryTag {
        entry_id: entry_id.to_string(),
        tag_id: tag_id.to_string(),
        weight,
        rationale: rationale_trimmed,
    })
}

/// List all tags associated with an entry.
pub async fn list_entry_tags(
    pool: &SqlitePool,
    entry_id: &str,
) -> Result<Vec<EntryTag>, CoreError> {
    sqlx::query_as::<_, EntryTag>(
        "SELECT entry_id, tag_id, weight, rationale FROM entry_tags \
         WHERE entry_id = ? ORDER BY weight DESC, tag_id ASC",
    )
    .bind(entry_id)
    .fetch_all(pool)
    .await
    .map_err(CoreError::Database)
}

/// Replace all tag associations for an entry atomically in a transaction.
///
/// Each item in `tags` is `(tag_id, weight, rationale)` with `weight` in `1..=10`.
pub async fn replace_entry_tags(
    pool: &SqlitePool,
    entry_id: &str,
    tags: &[(String, i64, Option<String>)],
) -> Result<Vec<EntryTag>, CoreError> {
    if get_entry(pool, entry_id).await?.is_none() {
        return Err(CoreError::NotFound(format!(
            "entry with id '{entry_id}' not found"
        )));
    }

    for (_, weight, _) in tags {
        if !(1..=10).contains(weight) {
            return Err(CoreError::Validation(format!(
                "entry tag weight must be between 1 and 10, got {weight}"
            )));
        }
    }

    let mut tx = pool.begin().await.map_err(CoreError::Database)?;

    sqlx::query("DELETE FROM entry_tags WHERE entry_id = ?")
        .bind(entry_id)
        .execute(&mut *tx)
        .await
        .map_err(CoreError::Database)?;

    for (tag_id, weight, rationale) in tags {
        let rationale_trimmed = rationale
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        sqlx::query(
            "INSERT INTO entry_tags (entry_id, tag_id, weight, rationale) \
             VALUES (?, ?, ?, ?) \
             ON CONFLICT(entry_id, tag_id) DO UPDATE SET \
                 weight = excluded.weight, \
                 rationale = excluded.rationale",
        )
        .bind(entry_id)
        .bind(tag_id)
        .bind(*weight)
        .bind(&rationale_trimmed)
        .execute(&mut *tx)
        .await
        .map_err(CoreError::Database)?;
    }

    tx.commit().await.map_err(CoreError::Database)?;

    list_entry_tags(pool, entry_id).await
}

/// Disassociate a tag from an entry.
pub async fn delete_entry_tag(
    pool: &SqlitePool,
    entry_id: &str,
    tag_id: &str,
) -> Result<(), CoreError> {
    let result = sqlx::query("DELETE FROM entry_tags WHERE entry_id = ? AND tag_id = ?")
        .bind(entry_id)
        .bind(tag_id)
        .execute(pool)
        .await
        .map_err(CoreError::Database)?;

    if result.rows_affected() == 0 {
        return Err(CoreError::NotFound(format!(
            "entry_tag with entry_id '{entry_id}' and tag_id '{tag_id}' not found"
        )));
    }

    Ok(())
}

/// Associate a tag with a highlight (weight between 1 and 10).
pub async fn add_highlight_tag(
    pool: &SqlitePool,
    highlight_id: &str,
    tag_id: &str,
    weight: i64,
) -> Result<HighlightTag, CoreError> {
    if !(1..=10).contains(&weight) {
        return Err(CoreError::Validation(format!(
            "highlight tag weight must be between 1 and 10, got {weight}"
        )));
    }

    sqlx::query(
        "INSERT INTO highlight_tags (highlight_id, tag_id, weight) \
         VALUES (?, ?, ?) \
         ON CONFLICT(highlight_id, tag_id) DO UPDATE SET weight = excluded.weight",
    )
    .bind(highlight_id)
    .bind(tag_id)
    .bind(weight)
    .execute(pool)
    .await
    .map_err(CoreError::Database)?;

    Ok(HighlightTag {
        highlight_id: highlight_id.to_string(),
        tag_id: tag_id.to_string(),
        weight,
    })
}

/// List all tags associated with a highlight.
pub async fn list_highlight_tags(
    pool: &SqlitePool,
    highlight_id: &str,
) -> Result<Vec<HighlightTag>, CoreError> {
    sqlx::query_as::<_, HighlightTag>(
        "SELECT highlight_id, tag_id, weight FROM highlight_tags \
         WHERE highlight_id = ? ORDER BY weight DESC, tag_id ASC",
    )
    .bind(highlight_id)
    .fetch_all(pool)
    .await
    .map_err(CoreError::Database)
}

/// Replace all tag associations for a highlight atomically in a transaction.
///
/// Each item in `tags` is `(tag_id, weight)` with `weight` in `1..=10`.
pub async fn replace_highlight_tags(
    pool: &SqlitePool,
    highlight_id: &str,
    tags: &[(String, i64)],
) -> Result<Vec<HighlightTag>, CoreError> {
    if get_highlight(pool, highlight_id).await?.is_none() {
        return Err(CoreError::NotFound(format!(
            "highlight with id '{highlight_id}' not found"
        )));
    }

    for (_, weight) in tags {
        if !(1..=10).contains(weight) {
            return Err(CoreError::Validation(format!(
                "highlight tag weight must be between 1 and 10, got {weight}"
            )));
        }
    }

    let mut tx = pool.begin().await.map_err(CoreError::Database)?;

    sqlx::query("DELETE FROM highlight_tags WHERE highlight_id = ?")
        .bind(highlight_id)
        .execute(&mut *tx)
        .await
        .map_err(CoreError::Database)?;

    for (tag_id, weight) in tags {
        sqlx::query(
            "INSERT INTO highlight_tags (highlight_id, tag_id, weight) \
             VALUES (?, ?, ?) \
             ON CONFLICT(highlight_id, tag_id) DO UPDATE SET weight = excluded.weight",
        )
        .bind(highlight_id)
        .bind(tag_id)
        .bind(*weight)
        .execute(&mut *tx)
        .await
        .map_err(CoreError::Database)?;
    }

    tx.commit().await.map_err(CoreError::Database)?;

    list_highlight_tags(pool, highlight_id).await
}

/// Disassociate a tag from a highlight.
pub async fn delete_highlight_tag(
    pool: &SqlitePool,
    highlight_id: &str,
    tag_id: &str,
) -> Result<(), CoreError> {
    let result = sqlx::query("DELETE FROM highlight_tags WHERE highlight_id = ? AND tag_id = ?")
        .bind(highlight_id)
        .bind(tag_id)
        .execute(pool)
        .await
        .map_err(CoreError::Database)?;

    if result.rows_affected() == 0 {
        return Err(CoreError::NotFound(format!(
            "highlight_tag with highlight_id '{highlight_id}' and tag_id '{tag_id}' not found"
        )));
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Template Repository (DB-5, DB-11)
// ---------------------------------------------------------------------------

/// Retrieve the default template if one exists (DB-5, DB-11).
pub async fn get_default_template(pool: &SqlitePool) -> Result<Option<Template>, CoreError> {
    sqlx::query_as::<_, Template>(
        "SELECT id, name, typst_source, page_target, is_default, updated_at \
         FROM templates WHERE is_default = 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(CoreError::Database)
}

/// Retrieve a template by ID.
pub async fn get_template(pool: &SqlitePool, id: &str) -> Result<Option<Template>, CoreError> {
    sqlx::query_as::<_, Template>(
        "SELECT id, name, typst_source, page_target, is_default, updated_at \
         FROM templates WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(CoreError::Database)
}

/// List all templates ordered by name ascending.
pub async fn list_templates(pool: &SqlitePool) -> Result<Vec<Template>, CoreError> {
    sqlx::query_as::<_, Template>(
        "SELECT id, name, typst_source, page_target, is_default, updated_at \
         FROM templates ORDER BY name ASC",
    )
    .fetch_all(pool)
    .await
    .map_err(CoreError::Database)
}

/// Retrieve a template by name.
pub async fn get_template_by_name(
    pool: &SqlitePool,
    name: &str,
) -> Result<Option<Template>, CoreError> {
    sqlx::query_as::<_, Template>(
        "SELECT id, name, typst_source, page_target, is_default, updated_at \
         FROM templates WHERE name = ?",
    )
    .bind(name)
    .fetch_optional(pool)
    .await
    .map_err(CoreError::Database)
}

/// Update an existing template's page_target and typst_source (DB-5, DB-11).
pub async fn update_template(
    pool: &SqlitePool,
    id: &str,
    page_target: i64,
    typst_source: &str,
) -> Result<Template, CoreError> {
    if !(1..=4).contains(&page_target) {
        return Err(CoreError::Validation(format!(
            "page_target must be between 1 and 4, got {page_target}"
        )));
    }
    let now = now_rfc3339();
    let result = sqlx::query(
        "UPDATE templates SET page_target = ?, typst_source = ?, updated_at = ? WHERE id = ?",
    )
    .bind(page_target)
    .bind(typst_source)
    .bind(&now)
    .bind(id)
    .execute(pool)
    .await
    .map_err(CoreError::Database)?;

    if result.rows_affected() == 0 {
        return Err(CoreError::NotFound(format!("template '{id}' not found")));
    }

    get_template(pool, id)
        .await?
        .ok_or_else(|| CoreError::NotFound(format!("template '{id}' not found")))
}

/// Set a template as default, unsetting any existing default (DB-5).
pub async fn set_default_template(pool: &SqlitePool, id: &str) -> Result<(), CoreError> {
    let mut tx = pool.begin().await.map_err(CoreError::Database)?;
    let now = now_rfc3339();

    sqlx::query("UPDATE templates SET is_default = 0 WHERE is_default = 1")
        .execute(&mut *tx)
        .await
        .map_err(CoreError::Database)?;

    let res = sqlx::query("UPDATE templates SET is_default = 1, updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(CoreError::Database)?;

    if res.rows_affected() == 0 {
        return Err(CoreError::NotFound(format!("template '{id}' not found")));
    }

    tx.commit().await.map_err(CoreError::Database)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Application Repository (SPEC 11)
// ---------------------------------------------------------------------------

/// Retrieve an application by ID.
pub async fn get_application(
    pool: &SqlitePool,
    id: &str,
) -> Result<Option<crate::models::Application>, CoreError> {
    sqlx::query_as::<_, crate::models::Application>(
        "SELECT id, company, role, source_url, jd_text, jd_fetched_at, status, created_at, updated_at \
         FROM applications WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(CoreError::Database)
}

pub async fn create_application(
    pool: &SqlitePool,
    company: &str,
    role: &str,
    jd_text: &str,
    source_url: Option<&str>,
) -> Result<crate::models::Application, CoreError> {
    let id = crate::models::new_id();
    let now = crate::models::now_rfc3339();
    sqlx::query(
        "INSERT INTO applications (id, company, role, source_url, jd_text, jd_fetched_at, status, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, NULL, 'new', ?, ?)",
    )
    .bind(&id)
    .bind(company)
    .bind(role)
    .bind(source_url)
    .bind(jd_text)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .map_err(CoreError::Database)?;

    get_application(pool, &id)
        .await?
        .ok_or_else(|| CoreError::NotFound(format!("application '{id}'")))
}

/// Update an application's status in the database (SPEC 5.2, SPEC 12, GUI-2, DB-2).
pub async fn update_application_status(
    pool: &SqlitePool,
    app_id: &str,
    new_status: &str,
) -> Result<crate::models::Application, CoreError> {
    if !crate::models::is_valid_status(new_status) {
        return Err(CoreError::Validation(format!(
            "invalid application status '{new_status}', expected one of: {}",
            crate::models::VALID_STATUSES.join(", ")
        )));
    }

    let now = now_rfc3339();
    let result = sqlx::query("UPDATE applications SET status = ?, updated_at = ? WHERE id = ?")
        .bind(new_status)
        .bind(&now)
        .bind(app_id)
        .execute(pool)
        .await
        .map_err(CoreError::Database)?;

    if result.rows_affected() == 0 {
        return Err(CoreError::NotFound(format!(
            "application with id '{app_id}' not found"
        )));
    }

    get_application(pool, app_id)
        .await?
        .ok_or_else(|| CoreError::NotFound(format!("application with id '{app_id}' not found")))
}

pub async fn get_artifact(
    pool: &SqlitePool,
    id: &str,
) -> Result<Option<crate::models::Artifact>, CoreError> {
    sqlx::query_as::<_, crate::models::Artifact>(
        "SELECT id, application_id, version, state, selection_json, resolved_json, \
         template_id, template_source, template_sha256, typst_version, quire_version, \
         pdf_bytes, pdf_sha256, page_count, warnings_json, email_subject, email_body, \
         created_by, run_id, created_at, finalised_at \
         FROM artifacts WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(CoreError::Database)
}

/// List all artifacts for an application ordered by version DESC.
pub async fn list_artifacts_for_application(
    pool: &SqlitePool,
    application_id: &str,
) -> Result<Vec<Artifact>, CoreError> {
    sqlx::query_as::<_, Artifact>(
        "SELECT id, application_id, version, state, selection_json, resolved_json, \
         template_id, template_source, template_sha256, typst_version, quire_version, \
         pdf_bytes, pdf_sha256, page_count, warnings_json, email_subject, email_body, \
         created_by, run_id, created_at, finalised_at \
         FROM artifacts WHERE application_id = ? ORDER BY version DESC",
    )
    .bind(application_id)
    .fetch_all(pool)
    .await
    .map_err(CoreError::Database)
}

pub async fn insert_agent_run(
    pool: &SqlitePool,
    id: &str,
    application_id: &str,
    runner: &str,
    model: Option<&str>,
    started_at: &str,
) -> Result<crate::models::AgentRun, CoreError> {
    sqlx::query(
        "INSERT INTO agent_runs (id, application_id, runner, model, state, started_at, ended_at, cost_usd, error, stderr_tail) \
         VALUES (?, ?, ?, ?, 'running', ?, NULL, NULL, NULL, NULL)",
    )
    .bind(id)
    .bind(application_id)
    .bind(runner)
    .bind(model)
    .bind(started_at)
    .execute(pool)
    .await
    .map_err(CoreError::Database)?;

    get_agent_run(pool, id)
        .await?
        .ok_or_else(|| CoreError::NotFound(format!("agent_run '{id}'")))
}

pub async fn update_agent_run(
    pool: &SqlitePool,
    id: &str,
    state: crate::models::AgentRunState,
    ended_at: &str,
    cost_usd: Option<f64>,
    error: Option<&str>,
    stderr_tail: Option<&str>,
) -> Result<(), CoreError> {
    sqlx::query(
        "UPDATE agent_runs \
         SET state = ?, ended_at = ?, cost_usd = ?, error = ?, stderr_tail = ? \
         WHERE id = ?",
    )
    .bind(state.as_str())
    .bind(ended_at)
    .bind(cost_usd)
    .bind(error)
    .bind(stderr_tail)
    .bind(id)
    .execute(pool)
    .await
    .map_err(CoreError::Database)?;

    Ok(())
}

pub async fn get_agent_run(
    pool: &SqlitePool,
    id: &str,
) -> Result<Option<crate::models::AgentRun>, CoreError> {
    sqlx::query_as::<_, crate::models::AgentRun>(
        "SELECT id, application_id, runner, model, state, started_at, ended_at, cost_usd, error, stderr_tail \
         FROM agent_runs WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(CoreError::Database)
}

// ---------------------------------------------------------------------------
// DB-6 Helpers: Reference Checks against artifacts.selection_json
// ---------------------------------------------------------------------------

/// Check whether an entry or any of its highlights is referenced by any artifact selection JSON (DB-6).
async fn check_db6_entry_referenced(pool: &SqlitePool, entry_id: &str) -> Result<(), CoreError> {
    let highlight_ids: Vec<String> =
        sqlx::query_scalar("SELECT id FROM highlights WHERE entry_id = ?")
            .bind(entry_id)
            .fetch_all(pool)
            .await
            .map_err(CoreError::Database)?;

    let selections: Vec<String> = sqlx::query_scalar("SELECT selection_json FROM artifacts")
        .fetch_all(pool)
        .await
        .map_err(CoreError::Database)?;

    for sel_json in selections {
        if is_entry_or_highlight_referenced(&sel_json, entry_id, &highlight_ids) {
            return Err(CoreError::ReferencedByArtifact(format!(
                "entry '{entry_id}' or its highlights are referenced by an artifact selection (DB-6)"
            )));
        }
    }

    Ok(())
}

/// Check whether a highlight is referenced by any artifact selection JSON (DB-6).
async fn check_db6_highlight_referenced(
    pool: &SqlitePool,
    highlight_id: &str,
) -> Result<(), CoreError> {
    let selections: Vec<String> = sqlx::query_scalar("SELECT selection_json FROM artifacts")
        .fetch_all(pool)
        .await
        .map_err(CoreError::Database)?;

    for sel_json in selections {
        if is_highlight_referenced(&sel_json, highlight_id) {
            return Err(CoreError::ReferencedByArtifact(format!(
                "highlight '{highlight_id}' is referenced by an artifact selection (DB-6)"
            )));
        }
    }

    Ok(())
}

fn is_entry_or_highlight_referenced(
    selection_json: &str,
    entry_id: &str,
    highlight_ids: &[String],
) -> bool {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(selection_json) {
        if let Some(entries) = val.get("entries").and_then(|e| e.as_array()) {
            for entry in entries {
                if let Some(eid) = entry.get("entry_id").and_then(|id| id.as_str()) {
                    if eid == entry_id {
                        return true;
                    }
                }
                if let Some(hids) = entry.get("highlight_ids").and_then(|h| h.as_array()) {
                    for hid in hids {
                        if let Some(s) = hid.as_str() {
                            if highlight_ids.iter().any(|h| h == s) {
                                return true;
                            }
                        }
                    }
                }
            }
        }
    }
    false
}

fn is_highlight_referenced(selection_json: &str, highlight_id: &str) -> bool {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(selection_json) {
        if let Some(entries) = val.get("entries").and_then(|e| e.as_array()) {
            for entry in entries {
                if let Some(hids) = entry.get("highlight_ids").and_then(|h| h.as_array()) {
                    for hid in hids {
                        if let Some(s) = hid.as_str() {
                            if s == highlight_id {
                                return true;
                            }
                        }
                    }
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_pool;
    use crate::paths::QuirePaths;

    async fn setup_test_db() -> (tempfile::TempDir, SqlitePool) {
        let temp_dir = tempfile::tempdir().expect("tempdir creation must succeed");
        let paths = QuirePaths::from_base_dir(temp_dir.path());
        let pool = init_pool(&paths).await.expect("init_pool must succeed");
        (temp_dir, pool)
    }

    async fn insert_test_app(pool: &SqlitePool, app_id: &str) {
        sqlx::query(
            "INSERT INTO applications (id, company, role, jd_text, created_at, updated_at) \
             VALUES (?, 'Acme Corp', 'Rust Engineer', 'Great JD', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        )
        .bind(app_id)
        .execute(pool)
        .await
        .expect("application insert must succeed");
    }

    async fn insert_test_artifact(
        pool: &SqlitePool,
        art_id: &str,
        app_id: &str,
        selection_json: &str,
    ) {
        sqlx::query(
            "INSERT INTO artifacts (id, application_id, version, state, selection_json, resolved_json, \
             template_source, template_sha256, typst_version, quire_version, pdf_bytes, pdf_sha256, \
             page_count, created_by, created_at) \
             VALUES (?, ?, 1, 'draft', ?, '{}', 'src', 'hash', '0.15.1', '0.1.0', X'', 'hash', 1, 'agent', '2026-01-01T00:00:00Z')",
        )
        .bind(art_id)
        .bind(app_id)
        .bind(selection_json)
        .execute(pool)
        .await
        .expect("artifact insert must succeed");
    }

    // -----------------------------------------------------------------------
    // DB-1 Tests: UUIDv7 IDs, RFC 3339 Timestamps, YYYY-MM Months
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_db1_uuid_v7_and_rfc3339_passing() {
        let (_dir, pool) = setup_test_db().await;

        let entry = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Project,
                title: "Quire Core Engine".into(),
                organisation: None,
                location: None,
                url: None,
                description: Some("Built local resume tailoring engine".into()),
                start_month: Some("2026-01".into()),
                end_month: Some("2026-11".into()),
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .expect("entry creation must succeed");

        // Verify UUIDv7 generated id
        let parsed_uuid =
            uuid::Uuid::parse_str(&entry.id).expect("generated ID must be a valid UUID");
        assert_eq!(
            parsed_uuid.get_version_num(),
            7,
            "generated ID must be UUIDv7 (DB-1)"
        );

        // Verify RFC 3339 UTC timestamp
        assert_eq!(
            entry.updated_at.len(),
            20,
            "timestamp must match YYYY-MM-DDTHH:MM:SSZ format"
        );
        assert!(entry.updated_at.ends_with('Z'));
        assert_eq!(&entry.updated_at[10..11], "T");
    }

    #[tokio::test]
    async fn test_db1_invalid_month_format_failing() {
        let (_dir, pool) = setup_test_db().await;

        // Invalid month: 13
        let err1 = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Project,
                title: "Invalid Month Entry".into(),
                organisation: None,
                location: None,
                url: None,
                description: None,
                start_month: Some("2026-13".into()),
                end_month: None,
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err1, CoreError::Validation(_)));

        // Invalid month: not YYYY-MM
        let err2 = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Project,
                title: "Invalid Month Format".into(),
                organisation: None,
                location: None,
                url: None,
                description: None,
                start_month: Some("2026/01".into()),
                end_month: None,
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err2, CoreError::Validation(_)));
    }

    // -----------------------------------------------------------------------
    // DB-2 Tests: updated_at set on every write by application code
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_db2_updated_at_set_on_writes_passing() {
        let (_dir, pool) = setup_test_db().await;

        let entry = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Project,
                title: "Initial Title".into(),
                organisation: None,
                location: None,
                url: None,
                description: None,
                start_month: None,
                end_month: None,
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap();

        assert!(
            !entry.updated_at.is_empty(),
            "DB-2: updated_at must be populated on create"
        );

        // Updating entry updates updated_at
        let mut modified = entry.clone();
        modified.title = "Updated Title".into();
        let updated = update_entry(&pool, &modified).await.unwrap();

        assert_eq!(updated.title, "Updated Title");
        assert!(
            !updated.updated_at.is_empty(),
            "DB-2: updated_at must be set on update"
        );

        // Soft delete sets updated_at and archived_at
        soft_delete_entry(&pool, &entry.id).await.unwrap();
        let soft_deleted = get_entry(&pool, &entry.id).await.unwrap().unwrap();
        assert!(soft_deleted.archived_at.is_some());
        assert!(!soft_deleted.updated_at.is_empty());
    }

    #[tokio::test]
    async fn test_db2_missing_updated_at_in_sql_failing() {
        let (_dir, pool) = setup_test_db().await;

        // In SQL schema, updated_at has NO default value. Direct insert without updated_at fails NOT NULL constraint.
        let err = sqlx::query(
            "INSERT INTO entries (id, kind, title) VALUES ('manual-1', 'project', 'Manual')",
        )
        .execute(&pool)
        .await
        .unwrap_err();

        let err_msg = err.to_string();
        assert!(
            err_msg.contains("NOT NULL constraint failed") && err_msg.contains("updated_at"),
            "DB-2: schema must enforce updated_at has no default, got: {err_msg}"
        );
    }

    // -----------------------------------------------------------------------
    // DB-6 Tests: Soft-delete & Hard-delete checks against selection_json
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_db6_soft_and_hard_delete_unreferenced_passing() {
        let (_dir, pool) = setup_test_db().await;

        let entry = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Project,
                title: "Unreferenced Project".into(),
                organisation: None,
                location: None,
                url: None,
                description: None,
                start_month: None,
                end_month: None,
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap();

        // Soft-delete sets archived_at
        soft_delete_entry(&pool, &entry.id).await.unwrap();

        let fetched = get_entry(&pool, &entry.id).await.unwrap().unwrap();
        assert!(
            fetched.archived_at.is_some(),
            "soft delete must set archived_at (DB-6)"
        );

        let active_list = list_entries(&pool, false).await.unwrap();
        assert!(
            active_list.iter().all(|e| e.id != entry.id),
            "soft deleted entry must not appear in active list"
        );

        let all_list = list_entries(&pool, true).await.unwrap();
        assert!(
            all_list.iter().any(|e| e.id == entry.id),
            "soft deleted entry must appear in include_archived=true list"
        );

        // Hard delete unreferenced entry succeeds
        hard_delete_entry(&pool, &entry.id).await.unwrap();
        assert!(get_entry(&pool, &entry.id).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_db6_hard_delete_referenced_entry_failing() {
        let (_dir, pool) = setup_test_db().await;

        let entry = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Project,
                title: "Referenced Project".into(),
                organisation: None,
                location: None,
                url: None,
                description: None,
                start_month: None,
                end_month: None,
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap();

        insert_test_app(&pool, "app-db6-entry").await;

        // Artifact selection references this entry id
        let selection_json = format!(
            r#"{{"summary":"Summary","entries":[{{"entry_id":"{}","highlight_ids":[]}}],"skill_ids":[],"email":{{"subject":"Sub","body":"Body"}}}}"#,
            entry.id
        );
        insert_test_artifact(&pool, "art-db6-entry", "app-db6-entry", &selection_json).await;

        // Hard delete must fail under DB-6
        let err = hard_delete_entry(&pool, &entry.id).await.unwrap_err();
        match err {
            CoreError::ReferencedByArtifact(msg) => {
                assert!(msg.contains(&entry.id));
                assert!(msg.contains("DB-6"));
            }
            other => panic!("expected CoreError::ReferencedByArtifact, got: {other:?}"),
        }

        // Verify entry was not deleted
        assert!(get_entry(&pool, &entry.id).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn test_db6_hard_delete_referenced_highlight_failing() {
        let (_dir, pool) = setup_test_db().await;

        let entry = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Project,
                title: "Parent Project".into(),
                organisation: None,
                location: None,
                url: None,
                description: None,
                start_month: None,
                end_month: None,
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap();

        let hl = create_highlight(
            &pool,
            &NewHighlight {
                id: None,
                entry_id: entry.id.clone(),
                body: "Crucial project achievement".into(),
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap();

        insert_test_app(&pool, "app-db6-hl").await;

        // Artifact selection references the highlight id
        let selection_json = format!(
            r#"{{"summary":"Summary","entries":[{{"entry_id":"some-other","highlight_ids":["{}"]}}],"skill_ids":[],"email":{{"subject":"Sub","body":"Body"}}}}"#,
            hl.id
        );
        insert_test_artifact(&pool, "art-db6-hl", "app-db6-hl", &selection_json).await;

        // 1. Hard delete highlight fails under DB-6
        let err_hl = hard_delete_highlight(&pool, &hl.id).await.unwrap_err();
        match err_hl {
            CoreError::ReferencedByArtifact(msg) => {
                assert!(msg.contains(&hl.id));
                assert!(msg.contains("DB-6"));
            }
            other => panic!("expected CoreError::ReferencedByArtifact, got: {other:?}"),
        }

        // 2. Hard delete parent entry ALSO fails because its highlight is referenced (DB-6)
        let err_entry = hard_delete_entry(&pool, &entry.id).await.unwrap_err();
        assert!(matches!(err_entry, CoreError::ReferencedByArtifact(_)));

        // Both highlight and entry are preserved
        assert!(get_highlight(&pool, &hl.id).await.unwrap().is_some());
        assert!(get_entry(&pool, &entry.id).await.unwrap().is_some());
    }

    // -----------------------------------------------------------------------
    // DB-7 Tests: Entry validation rules for experience and education
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_db7_experience_and_education_rules_passing() {
        let (_dir, pool) = setup_test_db().await;

        // Experience with non-empty organisation and start_month succeeds
        let exp = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Experience,
                title: "Staff Software Engineer".into(),
                organisation: Some("Acme Corp".into()),
                location: Some("Remote".into()),
                url: None,
                description: None,
                start_month: Some("2023-01".into()),
                end_month: Some("2026-10".into()),
                sort_order: None,
                archived_at: None,
            },
        )
        .await;
        assert!(
            exp.is_ok(),
            "experience with org and start_month must succeed (DB-7)"
        );

        // Education with non-empty organisation succeeds (even without start_month)
        let edu = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Education,
                title: "B.Sc. Computer Science".into(),
                organisation: Some("MIT".into()),
                location: None,
                url: None,
                description: None,
                start_month: None,
                end_month: None,
                sort_order: None,
                archived_at: None,
            },
        )
        .await;
        assert!(edu.is_ok(), "education with org must succeed (DB-7)");

        // Project without organisation or start_month succeeds
        let proj = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Project,
                title: "Side Project".into(),
                organisation: None,
                location: None,
                url: None,
                description: None,
                start_month: None,
                end_month: None,
                sort_order: None,
                archived_at: None,
            },
        )
        .await;
        assert!(proj.is_ok(), "project without org/start_month must succeed");
    }

    #[tokio::test]
    async fn test_db7_experience_and_education_rules_failing() {
        let (_dir, pool) = setup_test_db().await;

        // 1. Experience missing organisation (None) fails
        let err1 = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Experience,
                title: "Dev".into(),
                organisation: None,
                location: None,
                url: None,
                description: None,
                start_month: Some("2024-01".into()),
                end_month: None,
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err1, CoreError::Validation(msg) if msg.contains("organisation")));

        // 2. Experience with whitespace organisation fails
        let err2 = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Experience,
                title: "Dev".into(),
                organisation: Some("   ".into()),
                location: None,
                url: None,
                description: None,
                start_month: Some("2024-01".into()),
                end_month: None,
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err2, CoreError::Validation(msg) if msg.contains("organisation")));

        // 3. Experience missing start_month (None) fails
        let err3 = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Experience,
                title: "Dev".into(),
                organisation: Some("Acme".into()),
                location: None,
                url: None,
                description: None,
                start_month: None,
                end_month: None,
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err3, CoreError::Validation(msg) if msg.contains("start_month")));

        // 4. Education missing organisation fails
        let err4 = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Education,
                title: "Degree".into(),
                organisation: None,
                location: None,
                url: None,
                description: None,
                start_month: None,
                end_month: None,
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err4, CoreError::Validation(msg) if msg.contains("organisation")));
    }

    // -----------------------------------------------------------------------
    // DB-8 Tests: end_month >= start_month
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_db8_month_ordering_passing() {
        let (_dir, pool) = setup_test_db().await;

        // End month after start month succeeds
        let res1 = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Experience,
                title: "Senior Role".into(),
                organisation: Some("Tech Inc".into()),
                location: None,
                url: None,
                description: None,
                start_month: Some("2020-01".into()),
                end_month: Some("2024-12".into()),
                sort_order: None,
                archived_at: None,
            },
        )
        .await;
        assert!(res1.is_ok(), "end_month > start_month must succeed (DB-8)");

        // End month equal to start month succeeds (single month)
        let res2 = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Experience,
                title: "Short Role".into(),
                organisation: Some("Tech Inc".into()),
                location: None,
                url: None,
                description: None,
                start_month: Some("2024-05".into()),
                end_month: Some("2024-05".into()),
                sort_order: None,
                archived_at: None,
            },
        )
        .await;
        assert!(res2.is_ok(), "end_month == start_month must succeed (DB-8)");

        // End month null (current) succeeds
        let res3 = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Experience,
                title: "Current Role".into(),
                organisation: Some("Tech Inc".into()),
                location: None,
                url: None,
                description: None,
                start_month: Some("2024-01".into()),
                end_month: None,
                sort_order: None,
                archived_at: None,
            },
        )
        .await;
        assert!(res3.is_ok(), "null end_month (current) must succeed (DB-8)");
    }

    #[tokio::test]
    async fn test_db8_month_ordering_failing() {
        let (_dir, pool) = setup_test_db().await;

        // end_month before start_month fails validation
        let err = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Experience,
                title: "Time Traveler".into(),
                organisation: Some("Tech Inc".into()),
                location: None,
                url: None,
                description: None,
                start_month: Some("2025-06".into()),
                end_month: Some("2023-01".into()),
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap_err();

        match err {
            CoreError::Validation(msg) => {
                assert!(msg.contains("cannot be before start_month"));
                assert!(msg.contains("DB-8"));
            }
            other => panic!("expected CoreError::Validation for DB-8, got: {other:?}"),
        }
    }

    // -----------------------------------------------------------------------
    // DB-9 Tests: Tag slug normalisation
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_db9_tag_slug_normalisation_passing() {
        let (_dir, pool) = setup_test_db().await;

        // Normalise complex input with spaces, underscores, symbols, consecutive dashes
        let tag = create_tag(
            &pool,
            "  Data_Science & Machine_Learning--v1.0!  ",
            "Data Science",
        )
        .await
        .expect("create_tag with complex slug must normalise and succeed (DB-9)");

        assert_eq!(
            tag.slug, "data-science-machine-learning-v10",
            "slug must be fully normalised per DB-9"
        );

        // Fetch by slug with original or normalised input
        let fetched1 = get_tag_by_slug(&pool, "data-science-machine-learning-v10")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(fetched1.id, tag.id);

        let fetched2 = get_tag_by_slug(&pool, "  Data_Science & Machine_Learning--v1.0!  ")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(fetched2.id, tag.id);
    }

    #[tokio::test]
    async fn test_db9_tag_slug_normalisation_failing() {
        let (_dir, pool) = setup_test_db().await;

        // Pure punctuation normalises to empty -> must fail
        let err1 = create_tag(&pool, "??? !!! ***", "Invalid Tag")
            .await
            .unwrap_err();
        assert!(matches!(err1, CoreError::Validation(_)));

        // Empty string fails
        let err2 = create_tag(&pool, "", "Empty Tag").await.unwrap_err();
        assert!(matches!(err2, CoreError::Validation(_)));

        // Only underscores/dashes fails
        let err3 = create_tag(&pool, "---___---", "Dashes Only")
            .await
            .unwrap_err();
        assert!(matches!(err3, CoreError::Validation(_)));
    }

    // -----------------------------------------------------------------------
    // Profile & Profile Links CRUD Tests
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_profile_crud() {
        let (_dir, pool) = setup_test_db().await;

        // Initially empty
        let initial = get_profile(&pool).await.unwrap();
        assert!(initial.is_none());

        // Create profile
        let profile = update_profile(
            &pool,
            &ProfileInput {
                full_name: "Jane Doe".into(),
                email: "jane@example.com".into(),
                phone: Some("+1 555-0100".into()),
                location: Some("San Francisco, CA".into()),
                headline: Some("Principal Engineer".into()),
            },
        )
        .await
        .unwrap();

        assert_eq!(profile.id, 1);
        assert_eq!(profile.full_name, "Jane Doe");
        assert_eq!(profile.email, "jane@example.com");

        // Update profile
        let updated = update_profile(
            &pool,
            &ProfileInput {
                full_name: "Jane Doe Smith".into(),
                email: "jane.smith@example.com".into(),
                phone: None,
                location: Some("New York, NY".into()),
                headline: Some("VP Engineering".into()),
            },
        )
        .await
        .unwrap();

        assert_eq!(updated.id, 1);
        assert_eq!(updated.full_name, "Jane Doe Smith");
        assert_eq!(updated.email, "jane.smith@example.com");
        assert!(updated.phone.is_none());

        // Empty name or email rejected
        let err_name = update_profile(
            &pool,
            &ProfileInput {
                full_name: "   ".into(),
                email: "valid@example.com".into(),
                phone: None,
                location: None,
                headline: None,
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err_name, CoreError::Validation(_)));
    }

    #[tokio::test]
    async fn test_profile_links_crud() {
        let (_dir, pool) = setup_test_db().await;

        let link1 = add_profile_link(
            &pool,
            &NewProfileLink {
                id: None,
                label: "GitHub".into(),
                url: "https://github.com/janedoe".into(),
                sort_order: Some(1),
            },
        )
        .await
        .unwrap();

        let link2 = add_profile_link(
            &pool,
            &NewProfileLink {
                id: None,
                label: "LinkedIn".into(),
                url: "https://linkedin.com/in/janedoe".into(),
                sort_order: Some(0),
            },
        )
        .await
        .unwrap();

        let list = list_profile_links(&pool).await.unwrap();
        assert_eq!(list.len(), 2);
        // Sorted by sort_order: link2 (0), link1 (1)
        assert_eq!(list[0].id, link2.id);
        assert_eq!(list[1].id, link1.id);

        // Update link
        let mut modified = link1.clone();
        modified.label = "GitHub Org".into();
        let updated = update_profile_link(&pool, &modified).await.unwrap();
        assert_eq!(updated.label, "GitHub Org");

        // Delete link
        delete_profile_link(&pool, &link2.id).await.unwrap();
        let list_after = list_profile_links(&pool).await.unwrap();
        assert_eq!(list_after.len(), 1);

        // Delete non-existent link returns NotFound
        let err_del = delete_profile_link(&pool, "non-existent")
            .await
            .unwrap_err();
        assert!(matches!(err_del, CoreError::NotFound(_)));
    }

    // -----------------------------------------------------------------------
    // Skills CRUD Tests
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_skills_crud() {
        let (_dir, pool) = setup_test_db().await;

        let s1 = add_skill(&pool, "Rust", Some("Languages"), 1)
            .await
            .unwrap();
        let s2 = add_skill(&pool, "TypeScript", Some("Languages"), 2)
            .await
            .unwrap();

        let list = list_skills(&pool).await.unwrap();
        assert_eq!(list.len(), 2);

        // Duplicate skill name fails unique constraint
        let err_dup = add_skill(&pool, "Rust", None, 3).await.unwrap_err();
        assert!(matches!(err_dup, CoreError::Database(_)));

        // Get skill
        let fetched = get_skill(&pool, &s1.id).await.unwrap().unwrap();
        assert_eq!(fetched.name, "Rust");

        // Delete skill
        delete_skill(&pool, &s2.id).await.unwrap();
        assert!(get_skill(&pool, &s2.id).await.unwrap().is_none());

        // Delete non-existent returns NotFound
        let err_del = delete_skill(&pool, "missing-id").await.unwrap_err();
        assert!(matches!(err_del, CoreError::NotFound(_)));
    }

    // -----------------------------------------------------------------------
    // Highlights & Tag Associations CRUD Tests
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_highlights_crud() {
        let (_dir, pool) = setup_test_db().await;

        let entry = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Project,
                title: "Highlight Parent".into(),
                organisation: None,
                location: None,
                url: None,
                description: None,
                start_month: None,
                end_month: None,
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap();

        let hl = create_highlight(
            &pool,
            &NewHighlight {
                id: None,
                entry_id: entry.id.clone(),
                body: "Optimised SQLite query performance by 40%".into(),
                sort_order: Some(1),
                archived_at: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(hl.entry_id, entry.id);

        // Empty body fails validation
        let err_body = create_highlight(
            &pool,
            &NewHighlight {
                id: None,
                entry_id: entry.id.clone(),
                body: "   ".into(),
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err_body, CoreError::Validation(_)));

        // Soft delete highlight
        soft_delete_highlight(&pool, &hl.id).await.unwrap();
        let active = list_highlights_for_entry(&pool, &entry.id, false)
            .await
            .unwrap();
        assert!(active.is_empty());
        let all = list_highlights_for_entry(&pool, &entry.id, true)
            .await
            .unwrap();
        assert_eq!(all.len(), 1);
    }

    #[tokio::test]
    async fn test_tag_associations_crud() {
        let (_dir, pool) = setup_test_db().await;

        let entry = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Project,
                title: "Tagged Project".into(),
                organisation: None,
                location: None,
                url: None,
                description: None,
                start_month: None,
                end_month: None,
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap();

        let tag = create_tag(&pool, "systems-programming", "Systems Programming")
            .await
            .unwrap();

        // Valid weight between 1 and 10 succeeds
        let et = add_entry_tag(
            &pool,
            &entry.id,
            &tag.id,
            8,
            Some("Core focus of the project"),
        )
        .await
        .unwrap();
        assert_eq!(et.weight, 8);

        let tags = list_entry_tags(&pool, &entry.id).await.unwrap();
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].tag_id, tag.id);

        // Weight out of bounds fails validation
        let err_low = add_entry_tag(&pool, &entry.id, &tag.id, 0, None)
            .await
            .unwrap_err();
        assert!(matches!(err_low, CoreError::Validation(_)));

        let err_high = add_entry_tag(&pool, &entry.id, &tag.id, 11, None)
            .await
            .unwrap_err();
        assert!(matches!(err_high, CoreError::Validation(_)));

        // Delete association
        delete_entry_tag(&pool, &entry.id, &tag.id).await.unwrap();
        let remaining = list_entry_tags(&pool, &entry.id).await.unwrap();
        assert!(remaining.is_empty());

        // Highlight tags
        let hl = create_highlight(
            &pool,
            &NewHighlight {
                id: None,
                entry_id: entry.id.clone(),
                body: "Highlight for tagging".into(),
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap();

        let ht = add_highlight_tag(&pool, &hl.id, &tag.id, 9).await.unwrap();
        assert_eq!(ht.weight, 9);

        let hl_tags = list_highlight_tags(&pool, &hl.id).await.unwrap();
        assert_eq!(hl_tags.len(), 1);

        delete_highlight_tag(&pool, &hl.id, &tag.id).await.unwrap();
        assert!(list_highlight_tags(&pool, &hl.id).await.unwrap().is_empty());
    }

    // -----------------------------------------------------------------------
    // DB-11 / Template Repository Tests
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_template_repository_helpers() {
        let (_dir, pool) = setup_test_db().await;

        // get_default_template returns seeded default template
        let default_tmpl = get_default_template(&pool)
            .await
            .expect("get_default_template should succeed")
            .expect("default template must be present");
        assert_eq!(default_tmpl.name, "default");
        assert!(default_tmpl.is_default);

        // get_template by valid ID
        let found = get_template(&pool, &default_tmpl.id)
            .await
            .expect("get_template should succeed")
            .expect("template should be found by id");
        assert_eq!(found, default_tmpl);

        // get_template by non-existent ID
        let not_found = get_template(&pool, "non-existent-id")
            .await
            .expect("get_template should succeed");
        assert!(not_found.is_none());

        // Insert a second, non-default template
        sqlx::query(
            "INSERT INTO templates (id, name, typst_source, page_target, is_default, updated_at) \
             VALUES ('tmpl-alpha', 'alpha', '= Alpha', 1, 0, '2026-01-01T00:00:00Z')",
        )
        .execute(&pool)
        .await
        .expect("inserting template must succeed");

        // list_templates returns both sorted by name ASC
        let list = list_templates(&pool)
            .await
            .expect("list_templates must succeed");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "alpha");
        assert!(!list[0].is_default);
        assert_eq!(list[1].name, "default");
        assert!(list[1].is_default);

        // Update template alpha
        let updated_alpha = update_template(&pool, "tmpl-alpha", 2, "= Alpha Updated")
            .await
            .expect("update_template should succeed");
        assert_eq!(updated_alpha.page_target, 2);
        assert_eq!(updated_alpha.typst_source, "= Alpha Updated");

        // Invalid page_target fails
        assert!(update_template(&pool, "tmpl-alpha", 5, "= Bad")
            .await
            .is_err());
        assert!(update_template(&pool, "tmpl-alpha", 0, "= Bad")
            .await
            .is_err());

        // Set alpha as default (DB-5)
        set_default_template(&pool, "tmpl-alpha")
            .await
            .expect("set_default_template should succeed");
        let new_default = get_default_template(&pool)
            .await
            .unwrap()
            .expect("default exists");
        assert_eq!(new_default.id, "tmpl-alpha");
        let old_default = get_template(&pool, &default_tmpl.id)
            .await
            .unwrap()
            .unwrap();
        assert!(!old_default.is_default);
    }

    #[tokio::test]
    async fn test_update_skill_and_upsert_tag_and_replace_tags_and_app_status() {
        let (_dir, pool) = setup_test_db().await;

        // update_skill passing & failing
        let skill = add_skill(&pool, "Rust", Some("Languages"), 1)
            .await
            .expect("add_skill");
        let updated = update_skill(
            &pool,
            &Skill {
                id: skill.id.clone(),
                name: "Rust (Async)".into(),
                category: Some("Systems".into()),
                sort_order: 2,
            },
        )
        .await
        .expect("update_skill");
        assert_eq!(updated.name, "Rust (Async)");
        assert_eq!(updated.category.as_deref(), Some("Systems"));
        assert_eq!(updated.sort_order, 2);

        let missing_skill = update_skill(
            &pool,
            &Skill {
                id: "missing-id".into(),
                name: "Go".into(),
                category: None,
                sort_order: 0,
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(missing_skill, CoreError::NotFound(_)));

        // upsert_tag normalises slug (DB-9) and updates label idempotently
        let tag1 = upsert_tag(&pool, "Distributed Systems", None)
            .await
            .expect("upsert_tag create");
        assert_eq!(tag1.slug, "distributed-systems");
        assert_eq!(tag1.label, "Distributed Systems");

        let tag1_updated = upsert_tag(&pool, "distributed_systems", Some("Distributed Sys"))
            .await
            .expect("upsert_tag update");
        assert_eq!(tag1_updated.id, tag1.id);
        assert_eq!(tag1_updated.label, "Distributed Sys");

        assert!(matches!(
            upsert_tag(&pool, "!!!", None).await.unwrap_err(),
            CoreError::Validation(_)
        ));

        // replace_entry_tags & replace_highlight_tags
        let entry = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Project,
                title: "KV Store".into(),
                organisation: None,
                location: None,
                url: None,
                description: None,
                start_month: None,
                end_month: None,
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap();
        let hl = create_highlight(
            &pool,
            &NewHighlight {
                id: None,
                entry_id: entry.id.clone(),
                body: "Built Raft consensus".into(),
                sort_order: None,
                archived_at: None,
            },
        )
        .await
        .unwrap();

        let tag2 = upsert_tag(&pool, "Rust", None).await.unwrap();
        let etags = replace_entry_tags(
            &pool,
            &entry.id,
            &[(tag1.id.clone(), 9, Some("Core".into()))],
        )
        .await
        .unwrap();
        assert_eq!(etags.len(), 1);
        assert_eq!(etags[0].tag_id, tag1.id);

        // Replacing removes previous tag1 and keeps only tag2
        let etags2 = replace_entry_tags(&pool, &entry.id, &[(tag2.id.clone(), 8, None)])
            .await
            .unwrap();
        assert_eq!(etags2.len(), 1);
        assert_eq!(etags2[0].tag_id, tag2.id);

        // Weight out of range fails
        assert!(matches!(
            replace_entry_tags(&pool, &entry.id, &[(tag2.id.clone(), 11, None)])
                .await
                .unwrap_err(),
            CoreError::Validation(_)
        ));

        let htags = replace_highlight_tags(&pool, &hl.id, &[(tag2.id.clone(), 10)])
            .await
            .unwrap();
        assert_eq!(htags.len(), 1);
        assert_eq!(htags[0].weight, 10);

        // update_application_status passing & failing
        let app = create_application(&pool, "Acme", "Engineer", "JD", None)
            .await
            .unwrap();
        let app_updated = update_application_status(&pool, &app.id, "sent")
            .await
            .unwrap();
        assert_eq!(app_updated.status.as_str(), "sent");

        assert!(matches!(
            update_application_status(&pool, &app.id, "bogus")
                .await
                .unwrap_err(),
            CoreError::Validation(_)
        ));
        assert!(matches!(
            update_application_status(&pool, "missing-app", "sent")
                .await
                .unwrap_err(),
            CoreError::NotFound(_)
        ));
    }
}
