//! Typst rendering engine, embedded fonts, and deterministic PDF export (SPEC 8, INV-7).

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use typst::diag::SourceDiagnostic;
use typst::foundations::{Datetime, Smart};
use typst::layout::{Frame, FrameItem};
use typst::syntax::{DiagSpanKind, Source};
use typst_as_lib::{TypstEngine, TypstTemplateEngineBuilder};
use typst_layout::PagedDocument;
use typst_pdf::{PdfOptions, Timestamp};

// ---------------------------------------------------------------------------
// Embedded Fonts (INV-7, RENDER-4, D-017)
// ---------------------------------------------------------------------------

pub static FONT_NOTO_SANS_REGULAR: &[u8] =
    include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf");
pub static FONT_NOTO_SANS_BOLD: &[u8] = include_bytes!("../../../assets/fonts/NotoSans-Bold.ttf");
pub static FONT_NOTO_SANS_ITALIC: &[u8] =
    include_bytes!("../../../assets/fonts/NotoSans-Italic.ttf");
pub static FONT_NOTO_SANS_BOLD_ITALIC: &[u8] =
    include_bytes!("../../../assets/fonts/NotoSans-BoldItalic.ttf");

/// Return the embedded font bytes (INV-7, RENDER-4).
pub fn embedded_fonts() -> [&'static [u8]; 4] {
    [
        FONT_NOTO_SANS_REGULAR,
        FONT_NOTO_SANS_BOLD,
        FONT_NOTO_SANS_ITALIC,
        FONT_NOTO_SANS_BOLD_ITALIC,
    ]
}

/// Create a new `TypstEngine` builder configured exclusively with embedded fonts (INV-7, RENDER-4).
/// No system fonts are looked up.
pub fn engine_builder() -> TypstTemplateEngineBuilder {
    TypstEngine::builder().fonts(embedded_fonts())
}

// ---------------------------------------------------------------------------
// Render Diagnostic & Warning Models (SPEC 7.2, 8.1, RENDER-6)
// ---------------------------------------------------------------------------

/// A non-fatal warning generated during validation or rendering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warning {
    pub code: String,
    pub message: String,
}

/// Location and message for a template compilation diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderDiagnostic {
    pub message: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

/// Error returned when template rendering fails (RENDER-6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("render error: {message}")]
pub struct RenderError {
    pub message: String,
    pub diagnostics: Vec<RenderDiagnostic>,
}

/// Result of rendering a document to PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderOutput {
    pub pdf: Vec<u8>,
    pub page_count: u32,
    pub warnings: Vec<Warning>,
}

// ---------------------------------------------------------------------------
// Deterministic PDF Options (RENDER-5)
// ---------------------------------------------------------------------------

static DETERMINISTIC_DATETIME: LazyLock<Datetime> =
    LazyLock::new(|| Datetime::from_ymd_hms(2026, 1, 1, 0, 0, 0).expect("valid datetime"));

/// Return deterministic PDF export options (RENDER-5).
pub fn deterministic_pdf_options() -> PdfOptions {
    PdfOptions {
        ident: Smart::Custom("quire-deterministic-cv-ident".to_string()),
        timestamp: Some(Timestamp::new_utc(*DETERMINISTIC_DATETIME)),
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------
// Diagnostics Mapping & Warning Classification Helper
// ---------------------------------------------------------------------------

/// Extract line and column numbers from a Typst `SourceDiagnostic` relative to source text.
pub fn map_diagnostic(diag: &SourceDiagnostic, source_text: &str) -> RenderDiagnostic {
    let source = Source::detached(source_text);
    let range = match diag.span.get() {
        DiagSpanKind::Detached => None,
        DiagSpanKind::Range { range, .. } => Some(range),
        DiagSpanKind::Number { num, sub_range, .. } => source.range(num, sub_range),
    };

    let (line, column) = if let Some(range) = range {
        if let Some((l, c)) = source.lines().byte_to_line_column(range.start) {
            (Some(l + 1), Some(c + 1))
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    RenderDiagnostic {
        message: diag.message.to_string(),
        line,
        column,
    }
}

/// Inspect document frames to detect missing glyphs (.notdef / glyph ID 0) (RENDER-4).
pub fn find_missing_glyphs(doc: &PagedDocument) -> Vec<Warning> {
    let mut warnings = Vec::new();
    for page in doc.pages() {
        check_frame_for_missing_glyphs(&page.frame, &mut warnings);
    }
    warnings
}

fn check_frame_for_missing_glyphs(frame: &Frame, warnings: &mut Vec<Warning>) {
    for (_pos, item) in frame.items() {
        match item {
            FrameItem::Text(text_item) => {
                for glyph in &text_item.glyphs {
                    if glyph.id == 0 {
                        let start = glyph.range.start as usize;
                        let end = glyph.range.end as usize;
                        let text_slice = text_item.text.get(start..end).unwrap_or("?");
                        warnings.push(Warning {
                            code: "MISSING_GLYPH".to_string(),
                            message: format!("missing glyph for character '{text_slice}'"),
                        });
                    }
                }
            }
            FrameItem::Group(group) => {
                check_frame_for_missing_glyphs(&group.frame, warnings);
            }
            _ => {}
        }
    }
}

/// Classify Typst compiler warnings and missing glyphs into Quire `Warning`s (RENDER-4).
pub fn collect_warnings(
    compiler_warnings: &[SourceDiagnostic],
    doc: Option<&PagedDocument>,
) -> Vec<Warning> {
    let mut warnings = Vec::new();
    for w in compiler_warnings {
        let msg = w.message.to_string();
        let code = if msg.to_lowercase().contains("glyph")
            || msg.to_lowercase().contains("character")
            || msg.to_lowercase().contains("font")
        {
            "MISSING_GLYPH".to_string()
        } else {
            "TYPST_WARNING".to_string()
        };
        warnings.push(Warning { code, message: msg });
    }

    if let Some(doc) = doc {
        warnings.extend(find_missing_glyphs(doc));
    }

    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    use typst::foundations::{Dict, IntoValue};

    #[test]
    fn test_embedded_fonts_cover_glyphs_fixture_with_zero_warnings() {
        let glyphs_fixture = include_str!("../../../tests/fixtures/text/glyphs.txt");

        // Format into a Typst source document explicitly selecting the embedded Noto Sans font
        // Pass glyphs via sys.inputs to uphold INV-3 and avoid Typst markup interpretation
        let typst_source = "\
            #set page(paper: \"a4\", margin: 1cm)\n\
            #set text(font: \"Noto Sans\", size: 9pt)\n\
            #sys.inputs.glyphs\n";

        let engine = engine_builder().main_file(typst_source).build();

        let mut inputs = Dict::new();
        inputs.insert("glyphs".into(), glyphs_fixture.into_value());

        let warned = engine.compile_with_input::<_, PagedDocument>(inputs);

        let doc = warned
            .output
            .expect("compilation of glyphs fixture must succeed");

        let warnings = collect_warnings(&warned.warnings, Some(&doc));

        // Verify zero warnings for Latin, Latin Extended, Greek, Cyrillic glyphs (RENDER-4)
        assert!(
            warnings.is_empty(),
            "expected zero missing-glyph warnings, but got: {warnings:?}"
        );

        assert!(!doc.pages().is_empty(), "rendered document must have pages");

        let pdf = typst_pdf::pdf(&doc, &deterministic_pdf_options()).expect("pdf export");
        assert!(!pdf.is_empty(), "pdf bytes must not be empty");
        // PDF header magic
        assert_eq!(&pdf[0..4], b"%PDF");
    }

    #[test]
    fn test_missing_glyph_warning_is_detected_and_classified() {
        // Crab emoji 🦀 is not in Noto Sans text font; Typst renders glyph ID 0 (.notdef)
        let typst_source = "\
            #set text(font: \"Noto Sans\")\n\
            #sys.inputs.content\n";

        let engine = engine_builder().main_file(typst_source).build();

        let mut inputs = Dict::new();
        inputs.insert("content".into(), "🦀".into_value());

        let warned = engine.compile_with_input::<_, PagedDocument>(inputs);
        let doc = warned.output.expect("compilation succeeded");

        let warnings = collect_warnings(&warned.warnings, Some(&doc));

        assert!(
            warnings.iter().any(|w| w.code == "MISSING_GLYPH"),
            "expected MISSING_GLYPH warning for character not in Noto Sans, got: {warnings:?}"
        );
    }
}
