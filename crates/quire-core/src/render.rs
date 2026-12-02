//! Typst rendering engine, embedded fonts, and deterministic PDF export (SPEC 8, INV-7).

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use typst::diag::SourceDiagnostic;
use typst::foundations::{Datetime, Dict, IntoValue, Smart};
use typst::layout::{Frame, FrameItem};
use typst::syntax::{DiagSpanKind, Source, SpanKind, SyntaxKind, SyntaxNode};
use typst_as_lib::{TypstAsLibError, TypstEngine, TypstTemplateEngineBuilder};
use typst_layout::PagedDocument;
use typst_pdf::{PdfOptions, Timestamp};
use typst_render::{render as typst_render_page, RenderOptions};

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

// ---------------------------------------------------------------------------
// Template Validation (RENDER-3)
// ---------------------------------------------------------------------------

fn node_line_column(node: &SyntaxNode, source: &Source) -> (Option<usize>, Option<usize>) {
    let range = match node.span().get() {
        SpanKind::Detached => None,
        SpanKind::Range { range, .. } => Some(range),
        SpanKind::Number { num, .. } => source.range(num, None),
    };
    if let Some(range) = range {
        if let Some((l, c)) = source.lines().byte_to_line_column(range.start) {
            (Some(l + 1), Some(c + 1))
        } else {
            (None, None)
        }
    } else {
        (None, None)
    }
}

fn check_syntax_node_for_forbidden(
    node: &SyntaxNode,
    source: &Source,
    diagnostics: &mut Vec<RenderDiagnostic>,
) {
    match node.kind() {
        SyntaxKind::ModuleInclude | SyntaxKind::Include => {
            let (line, column) = node_line_column(node, source);
            diagnostics.push(RenderDiagnostic {
                message: "forbidden keyword 'include' in template (RENDER-3)".to_string(),
                line,
                column,
            });
        }
        SyntaxKind::ModuleImport | SyntaxKind::Import => {
            let (line, column) = node_line_column(node, source);
            diagnostics.push(RenderDiagnostic {
                message: "forbidden keyword 'import' on external files in template (RENDER-3)"
                    .to_string(),
                line,
                column,
            });
        }
        // RENDER-3: flag every reference to `eval` or `read`, not only direct calls, so
        // aliases (`#let e = eval`), field access (`std.eval`) and passing the function
        // as a value are rejected too. Shadowing these names is rejected as well; that is
        // the conservative side of the rule.
        SyntaxKind::Ident | SyntaxKind::MathIdent => {
            let name = node.leaf_text().as_str();
            if name == "eval" || name == "read" {
                let (line, column) = node_line_column(node, source);
                diagnostics.push(RenderDiagnostic {
                    message: format!(
                        "forbidden function call '{name}' in template (RENDER-3): remove every use or alias of '{name}'; templates read data only from sys.inputs.cv_json"
                    ),
                    line,
                    column,
                });
            }
        }
        _ => {}
    }

    for child in node.children() {
        check_syntax_node_for_forbidden(child, source, diagnostics);
    }
}

/// Validate template source per RENDER-3.
/// Rejects forbidden constructs (`eval`, `read`, `include`, non-embedded `import`)
/// and validates compilation against `tests/fixtures/resolved/full.json`.
pub fn validate_template(source_text: &str) -> Result<(), RenderError> {
    let source = Source::detached(source_text);
    let mut diagnostics = Vec::new();
    check_syntax_node_for_forbidden(source.root(), &source, &mut diagnostics);

    if !diagnostics.is_empty() {
        return Err(RenderError {
            message: "template contains forbidden constructs (RENDER-3)".to_string(),
            diagnostics,
        });
    }

    let full_json = include_str!("../../../tests/fixtures/resolved/full.json");
    let engine = engine_builder().main_file(source_text).build();

    let mut inputs = Dict::new();
    inputs.insert("cv_json".into(), full_json.into_value());

    let warned = engine.compile_with_input::<_, PagedDocument>(inputs);
    match warned.output {
        Ok(_) => Ok(()),
        Err(err) => {
            let diags = match err {
                TypstAsLibError::TypstSource(src_diags) => src_diags
                    .iter()
                    .map(|d| map_diagnostic(d, source_text))
                    .collect(),
                other => vec![RenderDiagnostic {
                    message: other.to_string(),
                    line: None,
                    column: None,
                }],
            };
            Err(RenderError {
                message: "template failed compilation against full.json (RENDER-3)".to_string(),
                diagnostics: diags,
            })
        }
    }
}

// ---------------------------------------------------------------------------
// Render API (RENDER-1, RENDER-5, RENDER-6, RENDER-7)
// ---------------------------------------------------------------------------

/// Compile a template and resolved CV into a `PagedDocument`.
fn compile_cv(
    template: &str,
    cv: &crate::resolve::ResolvedCv,
) -> Result<(PagedDocument, Vec<SourceDiagnostic>), RenderError> {
    let cv_json = serde_json::to_string(cv).map_err(|e| RenderError {
        message: format!("failed to serialize resolved CV: {e}"),
        diagnostics: vec![],
    })?;

    let engine = engine_builder().main_file(template).build();

    let mut inputs = Dict::new();
    inputs.insert("cv_json".into(), cv_json.into_value());

    let warned = engine.compile_with_input::<_, PagedDocument>(inputs);
    match warned.output {
        Ok(doc) => Ok((doc, warned.warnings.to_vec())),
        Err(err) => {
            let diags = match err {
                TypstAsLibError::TypstSource(src_diags) => src_diags
                    .iter()
                    .map(|d| map_diagnostic(d, template))
                    .collect(),
                other => vec![RenderDiagnostic {
                    message: other.to_string(),
                    line: None,
                    column: None,
                }],
            };
            Err(RenderError {
                message: "failed to compile document".to_string(),
                diagnostics: diags,
            })
        }
    }
}

/// Render a resolved CV using a Typst template to a deterministic PDF (RENDER-1, RENDER-5, RENDER-6).
pub fn render(
    template: &str,
    cv: &crate::resolve::ResolvedCv,
) -> Result<RenderOutput, RenderError> {
    let (doc, compiler_warnings) = compile_cv(template, cv)?;
    let page_count = doc.pages().len() as u32;
    let warnings = collect_warnings(&compiler_warnings, Some(&doc));

    let pdf = typst_pdf::pdf(&doc, &deterministic_pdf_options()).map_err(|e| RenderError {
        message: format!("failed to export PDF: {e:?}"),
        diagnostics: vec![],
    })?;

    Ok(RenderOutput {
        pdf,
        page_count,
        warnings,
    })
}

/// Render 2x scale PNG preview images for each page of the resolved CV (RENDER-7).
pub fn render_preview(
    template: &str,
    cv: &crate::resolve::ResolvedCv,
) -> Result<Vec<Vec<u8>>, RenderError> {
    let (doc, _) = compile_cv(template, cv)?;
    let mut pngs = Vec::with_capacity(doc.pages().len());

    for page in doc.pages() {
        let opts = RenderOptions {
            pixel_per_pt: 2.0.into(),
            ..Default::default()
        };
        let pixmap = typst_render_page(page, &opts);
        let png_bytes = pixmap.encode_png().map_err(|e| RenderError {
            message: format!("failed to encode preview PNG: {e}"),
            diagnostics: vec![],
        })?;
        pngs.push(png_bytes);
    }

    Ok(pngs)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn test_template_validation_rejects_forbidden_constructs_render_3() {
        // 1. Forbidden include
        let err_include = validate_template("#include \"secret.typ\"\n").unwrap_err();
        assert!(err_include
            .diagnostics
            .iter()
            .any(|d| d.message.contains("forbidden keyword 'include'")));

        // 2. Forbidden import
        let err_import = validate_template("#import \"secret.typ\": *\n").unwrap_err();
        assert!(err_import
            .diagnostics
            .iter()
            .any(|d| d.message.contains("forbidden keyword 'import'")));

        // 3b. Aliases, field access and value passing must not bypass the check.
        for src in [
            "#let e = eval\n#e(\"1 + 1\")\n",
            "#let r = read\n",
            "#std.eval(\"1\")\n",
            "#let apply(f) = f(\"x\")\n#apply(read)\n",
            "$ eval $\n",
        ] {
            let err = validate_template(src).expect_err(src);
            assert!(
                err.diagnostics
                    .iter()
                    .any(|d| d.message.contains("forbidden function call")),
                "expected RENDER-3 rejection for {src:?}, got {err:?}"
            );
        }

        // 3. Forbidden eval
        let err_eval = validate_template("#let code = \"1 + 1\"; #eval(code)\n").unwrap_err();
        assert!(err_eval
            .diagnostics
            .iter()
            .any(|d| d.message.contains("forbidden function call 'eval'")));

        // 4. Forbidden read
        let err_read = validate_template("#let content = read(\"data.txt\")\n").unwrap_err();
        assert!(err_read
            .diagnostics
            .iter()
            .any(|d| d.message.contains("forbidden function call 'read'")));
    }

    #[test]
    fn test_default_template_validates_and_renders_all_fixtures_literally() {
        let default_typ = include_str!("../../../assets/templates/default.typ");

        // RENDER-3: validate_template must succeed on default.typ
        validate_template(default_typ).expect("default.typ must validate");

        let engine = engine_builder().main_file(default_typ).build();

        // 1. full.json
        let full_json = include_str!("../../../tests/fixtures/resolved/full.json");
        let mut inputs_full = Dict::new();
        inputs_full.insert("cv_json".into(), full_json.into_value());
        let doc_full = engine
            .compile_with_input::<_, PagedDocument>(inputs_full)
            .output
            .expect("full.json must compile");
        let pdf_full = typst_pdf::pdf(&doc_full, &deterministic_pdf_options()).expect("full pdf");
        assert!(!pdf_full.is_empty());

        // 2. minimal.json (every optional field null)
        let min_json = include_str!("../../../tests/fixtures/resolved/minimal.json");
        let mut inputs_min = Dict::new();
        inputs_min.insert("cv_json".into(), min_json.into_value());
        let doc_min = engine
            .compile_with_input::<_, PagedDocument>(inputs_min)
            .output
            .expect("minimal.json must compile");
        let pdf_min = typst_pdf::pdf(&doc_min, &deterministic_pdf_options()).expect("min pdf");
        assert!(!pdf_min.is_empty());

        // 3. special-chars.json: C# $2M R&D 50% *nix user@host a_b <tag> \
        let special_json = include_str!("../../../tests/fixtures/resolved/special-chars.json");
        let mut inputs_special = Dict::new();
        inputs_special.insert("cv_json".into(), special_json.into_value());
        let warned_special = engine.compile_with_input::<_, PagedDocument>(inputs_special);
        let doc_special = warned_special
            .output
            .expect("special-chars.json must compile without error");
        let pdf_special =
            typst_pdf::pdf(&doc_special, &deterministic_pdf_options()).expect("special pdf");
        assert!(!pdf_special.is_empty());

        let warnings = collect_warnings(&warned_special.warnings, Some(&doc_special));
        assert!(
            warnings.is_empty(),
            "special-chars.json must render literally with zero missing glyphs or warnings, got: {warnings:?}"
        );
    }

    #[test]
    fn test_render_api_golden_and_deterministic_render_5_6_7() {
        use sha2::{Digest, Sha256};

        let default_typ = include_str!("../../../assets/templates/default.typ");
        let golden_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden");
        if !golden_dir.exists() {
            std::fs::create_dir_all(&golden_dir).expect("create golden dir");
        }

        let fixtures = [
            (
                "full",
                include_str!("../../../tests/fixtures/resolved/full.json"),
            ),
            (
                "minimal",
                include_str!("../../../tests/fixtures/resolved/minimal.json"),
            ),
            (
                "special-chars",
                include_str!("../../../tests/fixtures/resolved/special-chars.json"),
            ),
        ];

        let update_golden = std::env::var("QUIRE_UPDATE_GOLDEN").as_deref() == Ok("1");

        for (name, json_str) in fixtures {
            let cv: crate::resolve::ResolvedCv =
                serde_json::from_str(json_str).expect("deserialize resolved CV fixture");

            // RENDER-6: render
            let out1 = render(default_typ, &cv).expect("render out1");
            let out2 = render(default_typ, &cv).expect("render out2");

            // RENDER-5: determinism
            assert_eq!(
                out1.pdf, out2.pdf,
                "PDF rendering must be byte-identical across runs"
            );
            assert_eq!(out1.page_count, out2.page_count);
            assert_eq!(out1.warnings, out2.warnings);
            assert!(!out1.pdf.is_empty());
            assert_eq!(&out1.pdf[0..4], b"%PDF");

            // RENDER-7: render_preview (2x scale PNGs)
            let preview1 = render_preview(default_typ, &cv).expect("preview 1");
            let preview2 = render_preview(default_typ, &cv).expect("preview 2");
            assert_eq!(
                preview1, preview2,
                "Preview PNG rendering must be byte-identical"
            );
            assert_eq!(preview1.len(), out1.page_count as usize);
            for png in &preview1 {
                assert_eq!(
                    &png[0..8],
                    b"\x89PNG\r\n\x1a\n",
                    "preview must be valid PNG format"
                );
            }

            // Calculate SHA-256
            let mut hasher = Sha256::new();
            hasher.update(&out1.pdf);
            let hash_bytes = hasher.finalize();
            let hash_hex = format!(
                "{}\n",
                hash_bytes
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
            );

            let golden_file = golden_dir.join(format!("{name}.pdf.sha256"));
            if update_golden || !golden_file.exists() {
                std::fs::write(&golden_file, &hash_hex).expect("write golden hash");
            } else {
                let expected_hash =
                    std::fs::read_to_string(&golden_file).expect("read golden hash");
                assert_eq!(
                    hash_hex.trim(),
                    expected_hash.trim(),
                    "PDF hash mismatch for fixture '{name}' (RENDER-5). Use QUIRE_UPDATE_GOLDEN=1 to update."
                );
            }
        }
    }
}
