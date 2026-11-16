//! In-memory read-only vault snapshot (SPEC 7.2, 8.2, PLAN T1.5).
//!
//! A `VaultSnapshot` captures the non-archived state of the vault in a single SQLite
//! transaction. Validation, resolve, and MCP reads operate on this snapshot without
//! performing additional database I/O or suffering from concurrent database writes.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::error::CoreError;
use crate::models::{Entry, EntryTag, Highlight, HighlightTag, Profile, ProfileLink, Skill, Tag};

/// A highlight within a vault snapshot, paired with its associated tag weights.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotHighlight {
    pub highlight: Highlight,
    pub tags: Vec<HighlightTag>,
}

/// An entry within a vault snapshot, paired with its associated tag weights
/// and non-archived highlights.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryWithHighlights {
    pub entry: Entry,
    pub tags: Vec<EntryTag>,
    pub highlights: Vec<SnapshotHighlight>,
}

/// An in-memory, read-only copy of the non-archived career vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultSnapshot {
    pub profile: Option<Profile>,
    pub links: Vec<ProfileLink>,
    pub skills: Vec<Skill>,
    pub tags: Vec<Tag>,
    pub entries: Vec<EntryWithHighlights>,
}

impl VaultSnapshot {
    /// Load the current non-archived state of the vault inside a single transaction.
    pub async fn load(pool: &SqlitePool) -> Result<Self, CoreError> {
        let mut tx = pool.begin().await.map_err(CoreError::Database)?;

        // 1. Load profile
        let profile = sqlx::query_as::<_, Profile>(
            "SELECT id, full_name, email, phone, location, headline, updated_at \
             FROM profile WHERE id = 1",
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(CoreError::Database)?;

        // 2. Load links
        let links = sqlx::query_as::<_, ProfileLink>(
            "SELECT id, label, url, sort_order FROM profile_links ORDER BY sort_order ASC, id ASC",
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(CoreError::Database)?;

        // 3. Load skills
        let skills = sqlx::query_as::<_, Skill>(
            "SELECT id, name, category, sort_order FROM skills ORDER BY sort_order ASC, name ASC",
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(CoreError::Database)?;

        // 4. Load tags
        let tags = sqlx::query_as::<_, Tag>("SELECT id, slug, label FROM tags ORDER BY slug ASC")
            .fetch_all(&mut *tx)
            .await
            .map_err(CoreError::Database)?;

        // 5. Load non-archived entries
        let raw_entries = sqlx::query_as::<_, Entry>(
            "SELECT id, kind, title, organisation, location, url, description, \
             start_month, end_month, sort_order, archived_at, updated_at \
             FROM entries WHERE archived_at IS NULL ORDER BY sort_order ASC, id ASC",
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(CoreError::Database)?;

        // 6. Load non-archived highlights belonging to non-archived entries
        let raw_highlights = sqlx::query_as::<_, Highlight>(
            "SELECT h.id, h.entry_id, h.body, h.sort_order, h.archived_at, h.updated_at \
             FROM highlights h \
             JOIN entries e ON e.id = h.entry_id \
             WHERE h.archived_at IS NULL AND e.archived_at IS NULL \
             ORDER BY h.sort_order ASC, h.id ASC",
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(CoreError::Database)?;

        // 7. Load entry tags
        let raw_entry_tags = sqlx::query_as::<_, EntryTag>(
            "SELECT entry_id, tag_id, weight, rationale FROM entry_tags ORDER BY weight DESC, tag_id ASC",
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(CoreError::Database)?;

        // 8. Load highlight tags
        let raw_highlight_tags = sqlx::query_as::<_, HighlightTag>(
            "SELECT highlight_id, tag_id, weight FROM highlight_tags ORDER BY weight DESC, tag_id ASC",
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(CoreError::Database)?;

        tx.commit().await.map_err(CoreError::Database)?;

        // Group highlight tags by highlight_id
        let mut hl_tags_map: HashMap<String, Vec<HighlightTag>> = HashMap::new();
        for ht in raw_highlight_tags {
            hl_tags_map
                .entry(ht.highlight_id.clone())
                .or_default()
                .push(ht);
        }

        // Group snapshot highlights by entry_id
        let mut highlights_map: HashMap<String, Vec<SnapshotHighlight>> = HashMap::new();
        for hl in raw_highlights {
            let tags = hl_tags_map.remove(&hl.id).unwrap_or_default();
            highlights_map
                .entry(hl.entry_id.clone())
                .or_default()
                .push(SnapshotHighlight {
                    highlight: hl,
                    tags,
                });
        }

        // Group entry tags by entry_id
        let mut entry_tags_map: HashMap<String, Vec<EntryTag>> = HashMap::new();
        for et in raw_entry_tags {
            entry_tags_map
                .entry(et.entry_id.clone())
                .or_default()
                .push(et);
        }

        // Assemble entries with highlights and tags
        let entries = raw_entries
            .into_iter()
            .map(|entry| {
                let tags = entry_tags_map.remove(&entry.id).unwrap_or_default();
                let highlights = highlights_map.remove(&entry.id).unwrap_or_default();
                EntryWithHighlights {
                    entry,
                    tags,
                    highlights,
                }
            })
            .collect();

        Ok(Self {
            profile,
            links,
            skills,
            tags,
            entries,
        })
    }

    /// Retrieve an entry with its highlights by entry ID.
    pub fn get_entry(&self, id: &str) -> Option<&EntryWithHighlights> {
        self.entries.iter().find(|e| e.entry.id == id)
    }

    /// Retrieve a highlight by ID along with its enclosing entry.
    pub fn get_highlight(&self, id: &str) -> Option<(&EntryWithHighlights, &SnapshotHighlight)> {
        for entry in &self.entries {
            if let Some(hl) = entry.highlights.iter().find(|h| h.highlight.id == id) {
                return Some((entry, hl));
            }
        }
        None
    }

    /// Retrieve a skill by ID or name.
    pub fn get_skill(&self, id: &str) -> Option<&Skill> {
        self.skills.iter().find(|s| s.id == id || s.name == id)
    }

    /// Retrieve a tag by ID.
    pub fn get_tag(&self, id: &str) -> Option<&Tag> {
        self.tags.iter().find(|t| t.id == id)
    }

    /// Retrieve a tag by slug.
    pub fn get_tag_by_slug(&self, slug: &str) -> Option<&Tag> {
        self.tags.iter().find(|t| t.slug == slug)
    }

    /// Find the parent entry for a highlight ID.
    pub fn find_highlight_entry(&self, highlight_id: &str) -> Option<&EntryWithHighlights> {
        self.entries
            .iter()
            .find(|e| e.highlights.iter().any(|h| h.highlight.id == highlight_id))
    }

    /// Collect all textual content from the vault for number auditing (VAL-5).
    /// Includes every profile field, entry field, highlight body, and skill name.
    pub fn all_vault_text(&self) -> Vec<String> {
        let mut text = Vec::new();
        if let Some(p) = &self.profile {
            text.push(p.full_name.clone());
            text.push(p.email.clone());
            if let Some(phone) = &p.phone {
                text.push(phone.clone());
            }
            if let Some(loc) = &p.location {
                text.push(loc.clone());
            }
            if let Some(headline) = &p.headline {
                text.push(headline.clone());
            }
        }
        for link in &self.links {
            text.push(link.label.clone());
            text.push(link.url.clone());
        }
        for skill in &self.skills {
            text.push(skill.name.clone());
            if let Some(cat) = &skill.category {
                text.push(cat.clone());
            }
        }
        for e in &self.entries {
            text.push(e.entry.title.clone());
            if let Some(org) = &e.entry.organisation {
                text.push(org.clone());
            }
            if let Some(loc) = &e.entry.location {
                text.push(loc.clone());
            }
            if let Some(url) = &e.entry.url {
                text.push(url.clone());
            }
            if let Some(desc) = &e.entry.description {
                text.push(desc.clone());
            }
            if let Some(start) = &e.entry.start_month {
                text.push(start.clone());
            }
            if let Some(end) = &e.entry.end_month {
                text.push(end.clone());
            }
            for hl in &e.highlights {
                text.push(hl.highlight.body.clone());
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_pool;
    use crate::models::{EntryKind, NewEntry, NewHighlight, NewProfileLink, ProfileInput};
    use crate::paths::QuirePaths;
    use crate::repo::{
        add_entry_tag, add_highlight_tag, add_profile_link, add_skill, create_entry,
        create_highlight, create_tag, soft_delete_entry, soft_delete_highlight, update_profile,
    };
    use tempfile::tempdir;

    #[tokio::test]
    async fn test_snapshot_excludes_archived_and_is_immutable_to_later_writes() {
        let dir = tempdir().expect("tempdir");
        std::env::set_var("QUIRE_DATA_DIR", dir.path());
        let paths = QuirePaths::resolve().expect("resolve paths");
        let pool = init_pool(&paths).await.expect("init_pool");

        // 1. Set up initial vault data
        update_profile(
            &pool,
            &ProfileInput {
                full_name: "Alice Developer".into(),
                email: "alice@example.com".into(),
                phone: Some("+1 555 0100".into()),
                location: Some("Remote".into()),
                headline: Some("Systems Engineer".into()),
            },
        )
        .await
        .unwrap();

        add_profile_link(
            &pool,
            &NewProfileLink {
                id: None,
                label: "GitHub".into(),
                url: "https://github.com/alice".into(),
                sort_order: Some(0),
            },
        )
        .await
        .unwrap();

        let tag = create_tag(&pool, "rust", "Rust").await.unwrap();
        let skill = add_skill(&pool, "Rust", Some("Languages"), 0)
            .await
            .unwrap();

        let active_entry = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Experience,
                title: "Rust Engineer".into(),
                organisation: Some("Fast Systems".into()),
                location: Some("Berlin".into()),
                url: None,
                description: Some("Built fast microservices".into()),
                start_month: Some("2023-01".into()),
                end_month: Some("2024-01".into()),
                sort_order: Some(0),
                archived_at: None,
            },
        )
        .await
        .unwrap();

        add_entry_tag(&pool, &active_entry.id, &tag.id, 9, Some("Core work"))
            .await
            .unwrap();

        let active_hl1 = create_highlight(
            &pool,
            &NewHighlight {
                id: None,
                entry_id: active_entry.id.clone(),
                body: "Optimised Tokio actor pipeline by 40%".into(),
                sort_order: Some(0),
                archived_at: None,
            },
        )
        .await
        .unwrap();

        add_highlight_tag(&pool, &active_hl1.id, &tag.id, 8)
            .await
            .unwrap();

        let archived_hl = create_highlight(
            &pool,
            &NewHighlight {
                id: None,
                entry_id: active_entry.id.clone(),
                body: "Old unneeded highlight".into(),
                sort_order: Some(1),
                archived_at: None,
            },
        )
        .await
        .unwrap();
        // Archive this highlight
        soft_delete_highlight(&pool, &archived_hl.id).await.unwrap();

        let archived_entry = create_entry(
            &pool,
            &NewEntry {
                id: None,
                kind: EntryKind::Project,
                title: "Old Hobby Project".into(),
                organisation: None,
                location: None,
                url: None,
                description: None,
                start_month: Some("2020-01".into()),
                end_month: Some("2020-06".into()),
                sort_order: Some(1),
                archived_at: None,
            },
        )
        .await
        .unwrap();
        // Archive this entry
        soft_delete_entry(&pool, &archived_entry.id).await.unwrap();

        // 2. Load snapshot
        let snapshot1 = VaultSnapshot::load(&pool).await.expect("load snapshot");

        // Assert profile, links, skills, tags
        assert_eq!(
            snapshot1.profile.as_ref().unwrap().full_name,
            "Alice Developer"
        );
        assert_eq!(snapshot1.links.len(), 1);
        assert_eq!(snapshot1.skills.len(), 1);
        assert_eq!(snapshot1.skills[0].id, skill.id);
        assert_eq!(snapshot1.tags.len(), 1);
        assert_eq!(snapshot1.tags[0].id, tag.id);

        // Assert archived entries are excluded
        assert_eq!(snapshot1.entries.len(), 1);
        assert_eq!(snapshot1.entries[0].entry.id, active_entry.id);
        assert_eq!(snapshot1.entries[0].tags.len(), 1);
        assert_eq!(snapshot1.entries[0].tags[0].tag_id, tag.id);

        // Assert archived highlight is excluded
        assert_eq!(snapshot1.entries[0].highlights.len(), 1);
        assert_eq!(
            snapshot1.entries[0].highlights[0].highlight.id,
            active_hl1.id
        );
        assert_eq!(snapshot1.entries[0].highlights[0].tags.len(), 1);
        assert_eq!(snapshot1.entries[0].highlights[0].tags[0].tag_id, tag.id);

        // Lookup helpers
        assert!(snapshot1.get_entry(&active_entry.id).is_some());
        assert!(snapshot1.get_entry(&archived_entry.id).is_none());
        assert!(snapshot1.get_highlight(&active_hl1.id).is_some());
        assert!(snapshot1.get_highlight(&archived_hl.id).is_none());
        assert_eq!(
            snapshot1
                .find_highlight_entry(&active_hl1.id)
                .unwrap()
                .entry
                .id,
            active_entry.id
        );

        // 3. Mutate database after snapshot was taken
        update_profile(
            &pool,
            &ProfileInput {
                full_name: "Alice Modified".into(),
                email: "modified@example.com".into(),
                phone: None,
                location: None,
                headline: Some("New Headline".into()),
            },
        )
        .await
        .unwrap();

        add_skill(&pool, "Python", Some("Languages"), 1)
            .await
            .unwrap();

        soft_delete_highlight(&pool, &active_hl1.id).await.unwrap();

        // 4. Assert snapshot1 is completely unchanged!
        assert_eq!(
            snapshot1.profile.as_ref().unwrap().full_name,
            "Alice Developer"
        );
        assert_eq!(
            snapshot1.profile.as_ref().unwrap().email,
            "alice@example.com"
        );
        assert_eq!(snapshot1.skills.len(), 1);
        assert_eq!(snapshot1.entries[0].highlights.len(), 1);
        assert_eq!(
            snapshot1.entries[0].highlights[0].highlight.id,
            active_hl1.id
        );

        // 5. Load a fresh snapshot and verify it reflects the mutations
        let snapshot2 = VaultSnapshot::load(&pool).await.expect("load snapshot 2");
        assert_eq!(
            snapshot2.profile.as_ref().unwrap().full_name,
            "Alice Modified"
        );
        assert_eq!(snapshot2.skills.len(), 2);
        // active_hl1 was soft deleted, so entry now has 0 highlights
        assert_eq!(snapshot2.entries[0].highlights.len(), 0);
    }
}
