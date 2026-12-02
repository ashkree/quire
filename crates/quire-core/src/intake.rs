//! Intake module for capturing job applications (SPEC 13, INTAKE-1 to INTAKE-6, INV-9).

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::error::CoreError;
use crate::models::{new_id, now_rfc3339, Application};

pub const MAX_JD_CHARS: usize = 50_000;

/// Options for fetching job descriptions from a URL (SPEC 13, INTAKE-2, INTAKE-4).
#[derive(Debug, Clone)]
pub struct FetchOptions {
    /// Whether to use Jina Reader (`https://r.jina.ai/<url>`).
    pub use_jina: bool,
    /// Override base URL for Jina Reader (for offline tests with loopback server).
    pub jina_base_url: Option<String>,
    /// Request timeout (default 15 seconds).
    pub timeout: Option<std::time::Duration>,
}

impl Default for FetchOptions {
    fn default() -> Self {
        Self {
            use_jina: false,
            jina_base_url: None,
            timeout: Some(std::time::Duration::from_secs(15)),
        }
    }
}

/// Result of fetching a job description from a URL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchedJobDescription {
    pub text: String,
    pub fetched_at: String,
}

/// Output summary for listing applications (SPEC 11, CLI-2).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApplicationSummary {
    pub id: String,
    pub company: String,
    pub role: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    pub latest_artifact_state: String, // "draft", "final", or "none"
    #[serde(default)]
    pub artifact_state: String, // alias for latest_artifact_state
    pub created_at: String,
    pub updated_at: String,
}

/// Result of adding an application via intake.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntakeResult {
    pub application: Application,
    pub warnings: Vec<String>,
}

/// Strip HTML comments `<!-- ... -->`.
pub fn strip_html_comments(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 4..];
        if let Some(end) = after_start.find("-->") {
            rest = &after_start[end + 3..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

/// Strip matched sections (e.g. `<script>...</script>`, `<style>...</style>`, `<nav>...</nav>`, etc.) case-insensitively.
pub fn strip_html_sections(html: &str, tags: &[&str]) -> String {
    // ASCII-only lowering keeps byte offsets identical to `html`; tag names are ASCII.
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut idx = 0;
    let bytes = html.as_bytes();
    let lower_bytes = lower.as_bytes();
    let len = bytes.len();

    'outer: while idx < len {
        if bytes[idx] == b'<' {
            for &tag in tags {
                let tag_len = tag.len();
                if idx + 1 + tag_len <= len
                    && &lower_bytes[idx + 1..idx + 1 + tag_len] == tag.as_bytes()
                {
                    let next_char = if idx + 1 + tag_len < len {
                        lower_bytes[idx + 1 + tag_len]
                    } else {
                        b'>'
                    };
                    if next_char == b' '
                        || next_char == b'\t'
                        || next_char == b'\n'
                        || next_char == b'\r'
                        || next_char == b'>'
                        || next_char == b'/'
                    {
                        // Matched opening tag `<tag...`. Now scan for closing `</tag`
                        let close_pat = format!("</{tag}");
                        if let Some(close_pos) = lower[idx..].find(&close_pat) {
                            let abs_close = idx + close_pos;
                            if let Some(gt_pos) = lower[abs_close..].find('>') {
                                idx = abs_close + gt_pos + 1;
                                continue 'outer;
                            }
                        } else {
                            // Unclosed tag section, skip remaining content
                            break 'outer;
                        }
                    }
                }
            }
        }
        // INTAKE-2: copy up to the next `<` as one slice. `<` is ASCII, so the cut
        // always lands on a char boundary and multi-byte text survives intact.
        let from = if bytes[idx] == b'<' { idx + 1 } else { idx };
        let next = html[from..].find('<').map_or(len, |p| from + p);
        out.push_str(&html[idx..next]);
        idx = next;
    }
    out
}

/// Replace block-level tags and line-break tags with newlines.
pub fn replace_block_tags(html: &str) -> String {
    // ASCII-only lowering keeps byte offsets identical to `html`; tag names are ASCII.
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut idx = 0;
    let bytes = html.as_bytes();
    let lower_bytes = lower.as_bytes();
    let len = bytes.len();

    let block_names = [
        "p",
        "div",
        "br",
        "hr",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "li",
        "tr",
        "section",
        "article",
        "blockquote",
        "table",
        "ul",
        "ol",
        "dl",
        "dt",
        "dd",
    ];

    while idx < len {
        if bytes[idx] == b'<' {
            let is_close = idx + 1 < len && bytes[idx + 1] == b'/';
            let name_start = if is_close { idx + 2 } else { idx + 1 };
            let mut matched = false;
            for &bname in &block_names {
                let blen = bname.len();
                if name_start + blen <= len
                    && &lower_bytes[name_start..name_start + blen] == bname.as_bytes()
                {
                    let next_char = if name_start + blen < len {
                        lower_bytes[name_start + blen]
                    } else {
                        b'>'
                    };
                    if next_char == b' '
                        || next_char == b'\t'
                        || next_char == b'\n'
                        || next_char == b'\r'
                        || next_char == b'>'
                        || next_char == b'/'
                    {
                        if let Some(gt_offset) = lower[idx..].find('>') {
                            out.push('\n');
                            idx += gt_offset + 1;
                            matched = true;
                            break;
                        }
                    }
                }
            }
            if matched {
                continue;
            }
        }
        // INTAKE-2: copy up to the next `<` as one slice. `<` is ASCII, so the cut
        // always lands on a char boundary and multi-byte text survives intact.
        let from = if bytes[idx] == b'<' { idx + 1 } else { idx };
        let next = html[from..].find('<').map_or(len, |p| from + p);
        out.push_str(&html[idx..next]);
        idx = next;
    }
    out
}

/// Remove all remaining HTML tags `<...>`.
pub fn strip_all_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        if ch == '<' {
            in_tag = true;
        } else if ch == '>' {
            in_tag = false;
        } else if !in_tag {
            out.push(ch);
        }
    }
    out
}

fn decode_single_entity(entity: &str) -> Option<char> {
    if let Some(dec) = entity.strip_prefix('#') {
        if let Some(hex) = dec.strip_prefix('x').or_else(|| dec.strip_prefix('X')) {
            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
        } else {
            dec.parse::<u32>().ok().and_then(char::from_u32)
        }
    } else {
        match entity.to_lowercase().as_str() {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "copy" => Some('©'),
            "reg" => Some('®'),
            "trade" => Some('™'),
            "mdash" => Some('—'),
            "ndash" => Some('–'),
            "bull" => Some('•'),
            "hellip" => Some('…'),
            "euro" => Some('€'),
            "pound" => Some('£'),
            "yen" => Some('¥'),
            "cent" => Some('¢'),
            _ => None,
        }
    }
}

/// Decode named and numeric HTML entities.
pub fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '&' {
            let mut entity = String::new();
            let mut found_semicolon = false;
            while let Some(&next_ch) = chars.peek() {
                if next_ch == ';' {
                    chars.next();
                    found_semicolon = true;
                    break;
                } else if next_ch.is_alphanumeric() || next_ch == '#' {
                    entity.push(chars.next().unwrap());
                    if entity.len() > 10 {
                        break;
                    }
                } else {
                    break;
                }
            }
            if found_semicolon {
                if let Some(decoded) = decode_single_entity(&entity) {
                    out.push(decoded);
                    continue;
                } else {
                    out.push('&');
                    out.push_str(&entity);
                    out.push(';');
                    continue;
                }
            } else {
                out.push('&');
                out.push_str(&entity);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Normalise lines, collapse multiple empty lines, and trim whitespace.
pub fn normalise_extracted_text(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut prev_was_empty = false;

    for line in text.lines() {
        let de_nbsp = line.replace('\u{00a0}', " ");
        let trimmed = de_nbsp.trim();
        if trimmed.is_empty() {
            if !prev_was_empty && !lines.is_empty() {
                lines.push(String::new());
                prev_was_empty = true;
            }
        } else {
            lines.push(trimmed.to_string());
            prev_was_empty = false;
        }
    }

    while let Some(last) = lines.last() {
        if last.is_empty() {
            lines.pop();
        } else {
            break;
        }
    }

    lines.join("\n")
}

/// Extract readable plain text from raw HTML (INTAKE-2).
///
/// Strips scripts, styles, noscript, head, nav, header, footer, svg, and comments.
/// Replaces block elements with line breaks and cleanly decodes HTML entities.
pub fn extract_html_readable_text(html: &str) -> String {
    let without_comments = strip_html_comments(html);
    let without_sections = strip_html_sections(
        &without_comments,
        &[
            "script", "style", "noscript", "head", "nav", "header", "footer", "svg",
        ],
    );
    let with_breaks = replace_block_tags(&without_sections);
    let stripped = strip_all_tags(&with_breaks);
    let decoded = decode_html_entities(&stripped);
    normalise_extracted_text(&decoded)
}

/// Extract readable text using readability heuristic when applicable, falling back to clean tag stripping.
pub fn extract_readable_text(html: &str, url: Option<&str>) -> String {
    let without_comments = strip_html_comments(html);
    let without_sections = strip_html_sections(
        &without_comments,
        &[
            "script", "style", "noscript", "head", "nav", "header", "footer", "svg",
        ],
    );

    let parsed_url = url
        .and_then(|u| reqwest::Url::parse(u).ok())
        .unwrap_or_else(|| reqwest::Url::parse("https://example.com").expect("valid fallback url"));

    let mut cursor = std::io::Cursor::new(without_sections.as_bytes());
    if let Ok(product) = readability::extractor::extract(&mut cursor, &parsed_url) {
        let text = product.text.trim();
        // If readability produced a substantial article body (>= 60 chars), use it
        if text.chars().count() >= 60 {
            let decoded = decode_html_entities(text);
            let normalised = normalise_extracted_text(&decoded);
            if !normalised.is_empty() {
                return normalised;
            }
        }
    }

    let with_breaks = replace_block_tags(&without_sections);
    let stripped = strip_all_tags(&with_breaks);
    let decoded = decode_html_entities(&stripped);
    normalise_extracted_text(&decoded)
}

/// Fetch job description text from a URL using the specified options (INTAKE-2, INTAKE-4, INV-9).
pub async fn fetch_url_job_description(
    url: &str,
    options: &FetchOptions,
) -> Result<FetchedJobDescription, CoreError> {
    let trimmed_url = url.trim();
    if trimmed_url.is_empty() {
        return Err(CoreError::Validation("url cannot be empty".into()));
    }

    let parsed_url = reqwest::Url::parse(trimmed_url)
        .map_err(|e| CoreError::Validation(format!("invalid URL '{trimmed_url}': {e}")))?;

    if parsed_url.scheme() != "http" && parsed_url.scheme() != "https" {
        return Err(CoreError::Validation(format!(
            "URL scheme must be http or https, got '{}'",
            parsed_url.scheme()
        )));
    }

    let timeout = options
        .timeout
        .unwrap_or_else(|| std::time::Duration::from_secs(15));

    let client = reqwest::Client::builder()
        .timeout(timeout)
        .user_agent("quire/0.1.0")
        .build()
        .map_err(|e| CoreError::Fetch(format!("failed to build HTTP client: {e}")))?;

    if options.use_jina {
        // INTAKE-4: Jina Reader backend
        let base = options
            .jina_base_url
            .clone()
            .or_else(|| std::env::var("QUIRE_JINA_BASE_URL").ok())
            .unwrap_or_else(|| "https://r.jina.ai".to_string());

        let trimmed_base = base.trim_end_matches('/');
        let jina_url = format!("{trimmed_base}/{trimmed_url}");

        let resp = client
            .get(&jina_url)
            .send()
            .await
            .map_err(|e| CoreError::Fetch(format!("failed to fetch from Jina Reader: {e}")))?;

        let status = resp.status();
        if !status.is_success() {
            return Err(CoreError::Fetch(format!(
                "Jina Reader returned HTTP status {status}"
            )));
        }

        let body = resp
            .text()
            .await
            .map_err(|e| CoreError::Fetch(format!("failed to read Jina response: {e}")))?;

        let cleaned = normalise_extracted_text(&body);
        let fetched_at = now_rfc3339();

        Ok(FetchedJobDescription {
            text: cleaned,
            fetched_at,
        })
    } else {
        // INTAKE-2: Local HTTP GET and readable text extraction
        let resp =
            client.get(parsed_url.as_str()).send().await.map_err(|e| {
                CoreError::Fetch(format!("failed to fetch URL '{trimmed_url}': {e}"))
            })?;

        let status = resp.status();
        if !status.is_success() {
            return Err(CoreError::Fetch(format!(
                "HTTP request to '{trimmed_url}' returned status {status}"
            )));
        }

        let html = resp
            .text()
            .await
            .map_err(|e| CoreError::Fetch(format!("failed to read response text: {e}")))?;

        let text = extract_readable_text(&html, Some(trimmed_url));
        let fetched_at = now_rfc3339();

        Ok(FetchedJobDescription { text, fetched_at })
    }
}

/// Convenience helper to fetch readable URL text (INTAKE-2, INTAKE-4).
pub async fn fetch_url_text(url: &str, use_jina: bool) -> Result<String, CoreError> {
    let options = FetchOptions {
        use_jina,
        ..Default::default()
    };
    let res = fetch_url_job_description(url, &options).await?;
    Ok(res.text)
}

/// Process job description text and check for duplicates (INTAKE-5, INTAKE-6).
pub async fn intake_application(
    pool: &SqlitePool,
    company: &str,
    role: &str,
    jd_text: &str,
    source_url: Option<&str>,
) -> Result<IntakeResult, CoreError> {
    intake_application_with_fetched_at(pool, company, role, jd_text, source_url, None).await
}

/// Process job description text, storing `source_url` and optional `jd_fetched_at` timestamp.
pub async fn intake_application_with_fetched_at(
    pool: &SqlitePool,
    company: &str,
    role: &str,
    jd_text: &str,
    source_url: Option<&str>,
    jd_fetched_at: Option<&str>,
) -> Result<IntakeResult, CoreError> {
    let company_trimmed = company.trim();
    if company_trimmed.is_empty() {
        return Err(CoreError::Validation("company cannot be empty".into()));
    }
    let role_trimmed = role.trim();
    if role_trimmed.is_empty() {
        return Err(CoreError::Validation("role cannot be empty".into()));
    }

    let mut warnings = Vec::new();

    // INTAKE-5: Truncate job description text over 50,000 characters
    let effective_jd = if jd_text.chars().count() > MAX_JD_CHARS {
        warnings.push(format!(
            "Job description text exceeds {MAX_JD_CHARS} characters and was truncated to {MAX_JD_CHARS} characters."
        ));
        jd_text.chars().take(MAX_JD_CHARS).collect::<String>()
    } else {
        jd_text.to_string()
    };

    // INTAKE-6: Duplicate source_url warning
    if let Some(url) = source_url {
        let trimmed_url = url.trim();
        if !trimmed_url.is_empty() {
            let existing: Option<(String,)> =
                sqlx::query_as("SELECT id FROM applications WHERE source_url = ? LIMIT 1")
                    .bind(trimmed_url)
                    .fetch_optional(pool)
                    .await
                    .map_err(CoreError::Database)?;

            if let Some((existing_id,)) = existing {
                warnings.push(format!(
                    "An application with source_url '{trimmed_url}' already exists (id: {existing_id})."
                ));
            }
        }
    }

    let id = new_id();
    let now = now_rfc3339();
    let clean_url = source_url.map(str::trim).filter(|s| !s.is_empty());
    let clean_fetched_at = jd_fetched_at.map(str::trim).filter(|s| !s.is_empty());

    sqlx::query(
        "INSERT INTO applications (id, company, role, source_url, jd_text, jd_fetched_at, status, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, 'new', ?, ?)",
    )
    .bind(&id)
    .bind(company_trimmed)
    .bind(role_trimmed)
    .bind(clean_url)
    .bind(&effective_jd)
    .bind(clean_fetched_at)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .map_err(CoreError::Database)?;

    let app = crate::repo::get_application(pool, &id)
        .await?
        .ok_or_else(|| CoreError::NotFound(format!("application '{id}'")))?;

    Ok(IntakeResult {
        application: app,
        warnings,
    })
}

/// List all applications with their latest artifact state (SPEC 11, CLI-2).
pub async fn list_applications(pool: &SqlitePool) -> Result<Vec<ApplicationSummary>, CoreError> {
    #[derive(sqlx::FromRow)]
    struct Row {
        id: String,
        company: String,
        role: String,
        status: String,
        source_url: Option<String>,
        latest_artifact_state: Option<String>,
        created_at: String,
        updated_at: String,
    }

    let rows: Vec<Row> = sqlx::query_as(
        "SELECT \
             a.id, a.company, a.role, a.status, a.source_url, a.created_at, a.updated_at, \
             (SELECT art.state FROM artifacts art WHERE art.application_id = a.id ORDER BY art.version DESC LIMIT 1) AS latest_artifact_state \
         FROM applications a \
         ORDER BY a.created_at DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(CoreError::Database)?;

    let summaries = rows
        .into_iter()
        .map(|r| {
            let state = r
                .latest_artifact_state
                .unwrap_or_else(|| "none".to_string());
            ApplicationSummary {
                id: r.id,
                company: r.company,
                role: r.role,
                status: r.status,
                source_url: r.source_url,
                latest_artifact_state: state.clone(),
                artifact_state: state,
                created_at: r.created_at,
                updated_at: r.updated_at,
            }
        })
        .collect();

    Ok(summaries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_pool;
    use crate::paths::QuirePaths;
    use tempfile::TempDir;

    async fn setup_test_pool() -> (SqlitePool, TempDir) {
        let temp = TempDir::new().unwrap();
        let paths = QuirePaths::from_base_dir(temp.path().to_path_buf());
        paths.ensure_dirs().unwrap();
        let pool = init_pool(&paths).await.unwrap();
        (pool, temp)
    }

    #[test]
    fn test_extract_html_readable_text_strips_scripts_styles_nav_entities() {
        let html = r#"
            <!DOCTYPE html>
            <html>
            <head>
                <title>Job Page</title>
                <style>body { font-family: sans-serif; }</style>
                <script>console.log("tracking");</script>
            </head>
            <body>
                <!-- Header navigation -->
                <nav><a href="/">Home</a> <a href="/jobs">Jobs</a></nav>
                <header><h1>Corporate Portal</h1></header>
                <main>
                    <h2>Senior Rust Engineer</h2>
                    <p>Acme &amp; Co. is seeking a talented engineer &mdash; remote friendly.</p>
                    <p>Salary range: &pound;80,000 &#8211; &pound;95,000 &copy; 2026.</p>
                    <ul>
                        <li>Experience with Tokio &amp; async Rust</li>
                        <li>Knowledge of SQLite &quot;WAL&quot; mode</li>
                    </ul>
                </main>
                <footer>
                    <p>Copyright &copy; 2026 Acme Corp. All rights reserved.</p>
                </footer>
                <noscript><p>JavaScript required</p></noscript>
                <script type="text/javascript">
                    window.tracker = true;
                </script>
            </body>
            </html>
        "#;

        let extracted = extract_html_readable_text(html);

        // Sections and noise must be stripped
        assert!(!extracted.contains("Corporate Portal"));
        assert!(!extracted.contains("Home"));
        assert!(!extracted.contains("Jobs"));
        assert!(!extracted.contains("tracking"));
        assert!(!extracted.contains("JavaScript required"));
        assert!(!extracted.contains("All rights reserved"));
        assert!(!extracted.contains("<p>"));
        assert!(!extracted.contains("</p>"));

        // Content must be present with decoded entities
        assert!(extracted.contains("Senior Rust Engineer"));
        assert!(extracted.contains("Acme & Co. is seeking a talented engineer — remote friendly."));
        assert!(extracted.contains("Salary range: £80,000 – £95,000 © 2026."));
        assert!(extracted.contains("Experience with Tokio & async Rust"));
        assert!(extracted.contains("Knowledge of SQLite \"WAL\" mode"));
    }

    // INTAKE-2: raw (non-entity) multi-byte characters must survive extraction.
    #[test]
    fn test_extract_html_readable_text_keeps_raw_non_ascii() {
        let html = "<html><head><title>x</title></head><body>\
            <p>Entwickler:in für Zürich — €90k, 東京 ok 🚀</p>\
            <div>İstanbul office</div><script>var a='ü';</script>\
            <p>naïve café</p></body></html>";
        let extracted = extract_html_readable_text(html);
        assert_eq!(
            extracted,
            "Entwickler:in für Zürich — €90k, 東京 ok 🚀\n\nİstanbul office\n\nnaïve café"
        );
    }

    #[test]
    fn test_extract_html_readable_text_ascii_only_round_trip() {
        // Failing case before the fix would mangle "é"; plain ASCII must stay unchanged.
        assert_eq!(
            extract_html_readable_text("<p>plain text</p>"),
            "plain text"
        );
    }

    #[test]
    fn test_decode_html_entities_and_edge_cases() {
        assert_eq!(decode_html_entities("AT&T"), "AT&T");
        assert_eq!(decode_html_entities("a &amp; b"), "a & b");
        assert_eq!(decode_html_entities("&quot;hello&quot;"), "\"hello\"");
        assert_eq!(decode_html_entities("it&#39;s"), "it's");
        assert_eq!(decode_html_entities("price: &#x24;50"), "price: $50");
        assert_eq!(decode_html_entities("dash &#8211; here"), "dash – here");
    }

    #[tokio::test]
    async fn test_fetch_url_job_description_local_backend_with_loopback_server() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://127.0.0.1:{}/jobs/rust-lead", addr.port());

        let server_task = tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf).await;
                let body = r##"
                    <html>
                    <head><title>Rust Lead</title></head>
                    <body>
                        <nav><a href="#">Menu</a></nav>
                        <h1>Rust Technical Lead</h1>
                        <p>We are building Quire &amp; next-gen local apps.</p>
                        <footer>Footer info</footer>
                    </body>
                    </html>
                "##;
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.flush().await;
            }
        });

        let options = FetchOptions {
            use_jina: false,
            jina_base_url: None,
            timeout: Some(std::time::Duration::from_secs(5)),
        };

        let result = fetch_url_job_description(&url, &options)
            .await
            .expect("local fetch must succeed");

        server_task.await.unwrap();

        assert!(result.text.contains("Rust Technical Lead"));
        assert!(result.text.contains("Quire & next-gen local apps."));
        assert!(!result.text.contains("Menu"));
        assert!(!result.text.contains("Footer info"));
        assert!(!result.fetched_at.is_empty());
    }

    #[tokio::test]
    async fn test_fetch_url_job_description_jina_backend_with_loopback_server() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mock_jina_base = format!("http://127.0.0.1:{}", addr.port());

        let server_task = tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req_str = String::from_utf8_lossy(&buf[..n]);

                // Verify Jina requested the target URL path
                assert!(
                    req_str.contains("/https://example.com/jobs/dev")
                        || req_str.contains("example.com")
                );

                let markdown_body =
                    "# Staff Engineer\n\nJina Reader extracted content with Markdown.\n";
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    markdown_body.len(),
                    markdown_body
                );
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.flush().await;
            }
        });

        let options = FetchOptions {
            use_jina: true,
            jina_base_url: Some(mock_jina_base),
            timeout: Some(std::time::Duration::from_secs(5)),
        };

        let result = fetch_url_job_description("https://example.com/jobs/dev", &options)
            .await
            .expect("jina fetch must succeed");

        server_task.await.unwrap();

        assert_eq!(
            result.text,
            "# Staff Engineer\n\nJina Reader extracted content with Markdown."
        );
        assert!(!result.fetched_at.is_empty());
    }

    #[tokio::test]
    async fn test_fetch_url_job_description_http_error_returns_fetch_error() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://127.0.0.1:{}/not-found", addr.port());

        let server_task = tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf).await;
                let response =
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.flush().await;
            }
        });

        let options = FetchOptions {
            use_jina: false,
            ..Default::default()
        };

        let err = fetch_url_job_description(&url, &options)
            .await
            .expect_err("404 must return fetch error");

        server_task.await.unwrap();

        match err {
            CoreError::Fetch(msg) => assert!(msg.contains("404")),
            other => panic!("expected CoreError::Fetch, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn test_intake_application_with_fetched_at_stores_timestamp() {
        let (pool, _temp) = setup_test_pool().await;

        let url = "https://example.com/jobs/456";
        let fetched_at = "2026-11-17T05:00:00Z";
        let res = intake_application_with_fetched_at(
            &pool,
            "Beta Systems",
            "Platform Lead",
            "Job requirements text",
            Some(url),
            Some(fetched_at),
        )
        .await
        .expect("intake with fetched_at must succeed");

        assert_eq!(res.application.source_url.as_deref(), Some(url));
        assert_eq!(res.application.jd_fetched_at.as_deref(), Some(fetched_at));

        let loaded = crate::repo::get_application(&pool, &res.application.id)
            .await
            .unwrap()
            .expect("application must exist");
        assert_eq!(loaded.jd_fetched_at.as_deref(), Some(fetched_at));
    }

    #[tokio::test]
    async fn test_intake_5_truncation_warning_at_50000_chars() {
        let (pool, _temp) = setup_test_pool().await;

        let long_jd = "A".repeat(50_005);
        let res = intake_application(&pool, "Acme", "Engineer", &long_jd, None)
            .await
            .expect("intake must succeed");

        assert_eq!(res.application.company, "Acme");
        assert_eq!(res.application.jd_text.chars().count(), 50_000);
        assert_eq!(res.warnings.len(), 1);
        assert!(res.warnings[0].contains("exceeds 50000 characters"));
    }

    #[tokio::test]
    async fn test_intake_6_duplicate_source_url_warning() {
        let (pool, _temp) = setup_test_pool().await;

        let url = "https://example.com/jobs/123";
        let res1 = intake_application(&pool, "Company A", "Dev 1", "JD text", Some(url))
            .await
            .expect("first intake must succeed");
        assert!(res1.warnings.is_empty());

        let res2 = intake_application(&pool, "Company B", "Dev 2", "JD text 2", Some(url))
            .await
            .expect("second intake must succeed even with duplicate url");
        assert_eq!(res2.warnings.len(), 1);
        assert!(res2.warnings[0].contains("already exists"));
        assert!(res2.warnings[0].contains(&res1.application.id));

        // Both applications exist in database
        let list = list_applications(&pool).await.unwrap();
        assert_eq!(list.len(), 2);
    }

    #[tokio::test]
    async fn test_list_applications_artifact_states() {
        let (pool, _temp) = setup_test_pool().await;

        let res1 = intake_application(&pool, "Company 1", "Role 1", "JD", None)
            .await
            .unwrap();
        let list1 = list_applications(&pool).await.unwrap();
        assert_eq!(list1.len(), 1);
        assert_eq!(list1[0].latest_artifact_state, "none");
        assert_eq!(list1[0].artifact_state, "none");

        // Insert dummy draft artifact
        let artifact_id = crate::models::new_id();
        let now = crate::models::now_rfc3339();
        sqlx::query(
            "INSERT INTO artifacts (
                id, application_id, version, state,
                selection_json, resolved_json,
                template_id, template_source, template_sha256,
                typst_version, quire_version,
                pdf_bytes, pdf_sha256, page_count,
                warnings_json, email_subject, email_body,
                created_by, run_id, created_at, finalised_at
            ) VALUES (
                ?, ?, 1, 'draft',
                '{}', '{}',
                NULL, '', '',
                '0.15.1', '0.1.0',
                X'00', 'sha', 1,
                '[]', NULL, NULL,
                'user', NULL, ?, NULL
            )",
        )
        .bind(&artifact_id)
        .bind(&res1.application.id)
        .bind(&now)
        .execute(&pool)
        .await
        .unwrap();

        let list2 = list_applications(&pool).await.unwrap();
        assert_eq!(list2[0].latest_artifact_state, "draft");

        // Finalise artifact
        sqlx::query("UPDATE artifacts SET state = 'final', finalised_at = ? WHERE id = ?")
            .bind(&now)
            .bind(&artifact_id)
            .execute(&pool)
            .await
            .unwrap();

        let list3 = list_applications(&pool).await.unwrap();
        assert_eq!(list3[0].latest_artifact_state, "final");
    }
}
