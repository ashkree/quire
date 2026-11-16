-- 0001_init.sql
-- Quire initial schema: 12 tables, partial unique indexes, immutability triggers (SPEC 5.2, 5.3)

CREATE TABLE profile (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    full_name  TEXT NOT NULL,
    email      TEXT NOT NULL,
    phone      TEXT,
    location   TEXT,
    headline   TEXT,
    updated_at TEXT NOT NULL
);

CREATE TABLE profile_links (
    id         TEXT PRIMARY KEY,
    label      TEXT NOT NULL,
    url        TEXT NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE entries (
    id           TEXT PRIMARY KEY,
    kind         TEXT NOT NULL CHECK (kind IN
                 ('experience', 'project', 'education', 'certification')),
    title        TEXT NOT NULL CHECK (length(trim(title)) > 0),
    organisation TEXT,
    location     TEXT,
    url          TEXT,
    description  TEXT,
    start_month  TEXT CHECK (start_month IS NULL OR start_month GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]'),
    end_month    TEXT CHECK (end_month   IS NULL OR end_month   GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]'),
    sort_order   INTEGER NOT NULL DEFAULT 0,
    archived_at  TEXT,
    updated_at   TEXT NOT NULL
);

CREATE TABLE highlights (
    id          TEXT PRIMARY KEY,
    entry_id    TEXT NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
    body        TEXT NOT NULL CHECK (length(trim(body)) > 0),
    sort_order  INTEGER NOT NULL DEFAULT 0,
    archived_at TEXT,
    updated_at  TEXT NOT NULL
);

CREATE TABLE tags (
    id    TEXT PRIMARY KEY,
    slug  TEXT NOT NULL UNIQUE CHECK (slug GLOB '[a-z0-9]*' AND slug NOT GLOB '*[^a-z0-9-]*'),
    label TEXT NOT NULL
);

CREATE TABLE entry_tags (
    entry_id  TEXT NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
    tag_id    TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    weight    INTEGER NOT NULL DEFAULT 5 CHECK (weight BETWEEN 1 AND 10),
    rationale TEXT,
    PRIMARY KEY (entry_id, tag_id)
);

CREATE TABLE highlight_tags (
    highlight_id TEXT NOT NULL REFERENCES highlights(id) ON DELETE CASCADE,
    tag_id       TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    weight       INTEGER NOT NULL DEFAULT 5 CHECK (weight BETWEEN 1 AND 10),
    PRIMARY KEY (highlight_id, tag_id)
);

CREATE TABLE skills (
    id         TEXT PRIMARY KEY,
    name       TEXT NOT NULL UNIQUE,
    category   TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE templates (
    id           TEXT PRIMARY KEY,
    name         TEXT NOT NULL UNIQUE,
    typst_source TEXT NOT NULL,
    page_target  INTEGER NOT NULL DEFAULT 1 CHECK (page_target BETWEEN 1 AND 4),
    is_default   INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1)),
    updated_at   TEXT NOT NULL
);
CREATE UNIQUE INDEX templates_one_default ON templates(is_default) WHERE is_default = 1;

CREATE TABLE applications (
    id            TEXT PRIMARY KEY,
    company       TEXT NOT NULL,
    role          TEXT NOT NULL,
    source_url    TEXT,
    jd_text       TEXT NOT NULL,
    jd_fetched_at TEXT,
    status        TEXT NOT NULL DEFAULT 'new' CHECK (status IN
                  ('new', 'drafted', 'sent', 'interview', 'offer', 'rejected', 'withdrawn')),
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);

CREATE TABLE agent_runs (
    id             TEXT PRIMARY KEY,
    application_id TEXT NOT NULL REFERENCES applications(id),
    runner         TEXT NOT NULL,
    model          TEXT,
    state          TEXT NOT NULL CHECK (state IN
                   ('running', 'succeeded', 'failed', 'cancelled', 'timed_out')),
    started_at     TEXT NOT NULL,
    ended_at       TEXT,
    cost_usd       REAL,
    error          TEXT,
    stderr_tail    TEXT
);

CREATE TABLE artifacts (
    id              TEXT PRIMARY KEY,
    application_id  TEXT NOT NULL REFERENCES applications(id),
    version         INTEGER NOT NULL CHECK (version >= 1),
    state           TEXT NOT NULL CHECK (state IN ('draft', 'final')),
    selection_json  TEXT NOT NULL,
    resolved_json   TEXT NOT NULL,
    template_id     TEXT REFERENCES templates(id) ON DELETE SET NULL,
    template_source TEXT NOT NULL,
    template_sha256 TEXT NOT NULL,
    typst_version   TEXT NOT NULL,
    quire_version   TEXT NOT NULL,
    pdf_bytes       BLOB NOT NULL,
    pdf_sha256      TEXT NOT NULL,
    page_count      INTEGER NOT NULL,
    warnings_json   TEXT NOT NULL DEFAULT '[]',
    email_subject   TEXT,
    email_body      TEXT,
    created_by      TEXT NOT NULL,
    run_id          TEXT REFERENCES agent_runs(id),
    created_at      TEXT NOT NULL,
    finalised_at    TEXT,
    UNIQUE (application_id, version)
);
CREATE UNIQUE INDEX artifacts_one_final ON artifacts(application_id) WHERE state = 'final';

CREATE TRIGGER artifacts_final_no_update BEFORE UPDATE ON artifacts
WHEN OLD.state = 'final'
BEGIN SELECT RAISE(ABORT, 'final artifacts are immutable'); END;

CREATE TRIGGER artifacts_final_no_delete BEFORE DELETE ON artifacts
WHEN OLD.state = 'final'
BEGIN SELECT RAISE(ABORT, 'final artifacts are immutable'); END;
