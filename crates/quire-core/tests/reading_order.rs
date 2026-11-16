use quire_core::render::render;
use quire_core::resolve::ResolvedCv;

fn normalize_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn collect_reading_tokens(cv: &ResolvedCv) -> Vec<String> {
    let mut tokens = Vec::new();

    // 1. Profile
    tokens.push(cv.profile.full_name.clone());
    if let Some(h) = &cv.profile.headline {
        if !h.is_empty() {
            tokens.push(h.clone());
        }
    }
    if !cv.profile.email.is_empty() {
        tokens.push(cv.profile.email.clone());
    }
    if let Some(p) = &cv.profile.phone {
        if !p.is_empty() {
            tokens.push(p.clone());
        }
    }
    if let Some(l) = &cv.profile.location {
        if !l.is_empty() {
            tokens.push(l.clone());
        }
    }
    for link in &cv.profile.links {
        tokens.push(link.label.clone());
    }

    // 2. Summary
    if !cv.summary.is_empty() {
        tokens.push("Summary".to_string());
        tokens.push(cv.summary.clone());
    }

    // 3. Sections
    for sec in &cv.sections {
        tokens.push(sec.title.clone());
        for entry in &sec.entries {
            tokens.push(entry.title.clone());
            if let Some(org) = &entry.organisation {
                if !org.is_empty() {
                    tokens.push(org.clone());
                }
            }
            if let Some(loc) = &entry.location {
                if !loc.is_empty() {
                    tokens.push(loc.clone());
                }
            }
            if let Some(dates) = &entry.dates {
                if !dates.is_empty() {
                    tokens.push(dates.clone());
                }
            }
            if let Some(desc) = &entry.description {
                if !desc.is_empty() {
                    tokens.push(desc.clone());
                }
            }
            for h in &entry.highlights {
                tokens.push(h.clone());
            }
        }
    }

    // 4. Skills
    if !cv.skills.is_empty() {
        tokens.push("Skills".to_string());
        for group in &cv.skills {
            if let Some(cat) = &group.category {
                if !cat.is_empty() {
                    tokens.push(cat.clone());
                }
            }
            for name in &group.names {
                tokens.push(name.clone());
            }
        }
    }

    tokens
}

fn assert_reading_order(pdf_bytes: &[u8], cv: &ResolvedCv) -> Result<(), String> {
    let raw_text = pdf_extract::extract_text_from_mem(pdf_bytes)
        .map_err(|e| format!("failed to extract PDF text: {e}"))?;
    let normalized_pdf = normalize_whitespace(&raw_text);

    let tokens = collect_reading_tokens(cv);
    let mut current_pos = 0;

    for token in &tokens {
        let normalized_token = normalize_whitespace(token);
        if normalized_token.is_empty() {
            continue;
        }

        match normalized_pdf[current_pos..].find(&normalized_token) {
            Some(idx) => {
                current_pos += idx + normalized_token.len();
            }
            None => {
                return Err(format!(
                    "Token '{normalized_token}' not found after position {current_pos}. PDF text from here: '{}'",
                    &normalized_pdf[current_pos..normalized_pdf.len().min(current_pos + 120)]
                ));
            }
        }
    }

    Ok(())
}

#[test]
fn test_reading_order_passes_for_all_fixtures_render_9() {
    let default_typ = include_str!("../../../assets/templates/default.typ");

    let fixtures = [
        include_str!("../../../tests/fixtures/resolved/full.json"),
        include_str!("../../../tests/fixtures/resolved/minimal.json"),
        include_str!("../../../tests/fixtures/resolved/special-chars.json"),
    ];

    for json_str in fixtures {
        let cv: ResolvedCv = serde_json::from_str(json_str).unwrap();
        let output = render(default_typ, &cv).expect("render should succeed");
        assert_reading_order(&output.pdf, &cv)
            .expect("reading order must match resolved CV structure");
    }
}

#[test]
fn test_reading_order_fails_when_sections_swapped_in_template() {
    let full_json = include_str!("../../../tests/fixtures/resolved/full.json");
    let cv: ResolvedCv = serde_json::from_str(full_json).unwrap();

    // Template with Skills placed BEFORE Sections (swapped order)
    let swapped_template = r#"
#let cv = json(bytes(sys.inputs.cv_json))

#set page(paper: "a4", margin: 1.5cm)
#set text(font: "Noto Sans", size: 9.5pt)

// Header
#align(center)[
  #text(size: 18pt, weight: "bold")[#cv.profile.full_name]
]

// Summary
#if cv.summary != none and cv.summary != "" [
  #text(size: 11pt, weight: "bold")[Summary]
  #cv.summary
]

// SWAPPED: Skills placed before Sections
#if cv.skills != none and cv.skills.len() > 0 [
  #text(size: 11pt, weight: "bold")[Skills]
  #for group in cv.skills [
    #if group.category != none and group.category != "" [
      #text(weight: "bold")[#group.category: ]
      #group.names.join(", ")
    ] else [
      #group.names.join(", ")
    ]
  ]
]

// Sections placed after Skills
#for sec in cv.sections [
  #text(size: 11pt, weight: "bold")[#sec.title]
  #for entry in sec.entries [
    #text(weight: "bold")[#entry.title]
    #if entry.highlights != none and entry.highlights.len() > 0 [
      #list(..entry.highlights)
    ]
  ]
]
"#;

    let output = render(swapped_template, &cv).expect("swapped template should render");
    let res = assert_reading_order(&output.pdf, &cv);
    assert!(
        res.is_err(),
        "Reading order verification MUST fail when template swaps sections, but passed: {res:?}"
    );
}
