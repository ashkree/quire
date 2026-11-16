#let cv = json(bytes(sys.inputs.cv_json))

#set page(
  paper: "a4",
  margin: (top: 1.5cm, bottom: 1.5cm, left: 1.5cm, right: 1.5cm)
)

#set text(
  font: "Noto Sans",
  size: 9.5pt,
  fill: rgb("#111827"),
  spacing: 120%
)

#set par(justify: false, leading: 0.55em)

// Header
#align(center)[
  #text(size: 18pt, weight: "bold")[#cv.profile.full_name]
  
  #if cv.profile.headline != none and cv.profile.headline != "" [
    #v(-0.3em)
    #text(size: 11pt, fill: rgb("#4b5563"))[#cv.profile.headline]
  ]

  #v(-0.2em)
  #{
    let contact = ()
    if cv.profile.email != none and cv.profile.email != "" {
      contact.push(link("mailto:" + cv.profile.email)[#cv.profile.email])
    }
    if cv.profile.phone != none and cv.profile.phone != "" {
      contact.push(cv.profile.phone)
    }
    if cv.profile.location != none and cv.profile.location != "" {
      contact.push(cv.profile.location)
    }
    if cv.profile.links != none {
      for l in cv.profile.links {
        contact.push(link(l.url)[#l.label])
      }
    }
    text(size: 8.5pt, fill: rgb("#4b5563"))[#contact.join(" | ")]
  }
]

#v(0.5em)

// Summary
#if cv.summary != none and cv.summary != "" [
  #text(size: 11pt, weight: "bold")[Summary]
  #v(-0.4em)
  #line(length: 100%, stroke: 0.5pt + rgb("#d1d5db"))
  #v(-0.2em)
  #cv.summary
  #v(0.6em)
]

// Sections (Experience, Projects, Education, Certifications)
#for sec in cv.sections [
  #text(size: 11pt, weight: "bold")[#sec.title]
  #v(-0.4em)
  #line(length: 100%, stroke: 0.5pt + rgb("#d1d5db"))
  #v(-0.2em)
  
  #for entry in sec.entries [
    #grid(
      columns: (1fr, auto),
      align: (left, right),
      [
        #text(weight: "bold")[#entry.title]
        #if entry.organisation != none and entry.organisation != "" [
          #text(style: "italic")[ -- #entry.organisation]
        ]
        #if entry.location != none and entry.location != "" [
          #text(fill: rgb("#6b7280"))[ (#entry.location)]
        ]
      ],
      [
        #if entry.dates != none and entry.dates != "" [
          #text(size: 8.5pt, fill: rgb("#4b5563"))[#entry.dates]
        ]
      ]
    )

    #if entry.url != none and entry.url != "" [
      #v(-0.4em)
      #text(size: 8pt)[#link(entry.url)[#entry.url]]
    ]

    #if entry.description != none and entry.description != "" [
      #v(-0.2em)
      #text(size: 9pt)[#entry.description]
    ]

    #if entry.highlights != none and entry.highlights.len() > 0 [
      #v(-0.2em)
      #list(..entry.highlights)
    ]
    #v(0.4em)
  ]
  #v(0.2em)
]

// Skills
#if cv.skills != none and cv.skills.len() > 0 [
  #text(size: 11pt, weight: "bold")[Skills]
  #v(-0.4em)
  #line(length: 100%, stroke: 0.5pt + rgb("#d1d5db"))
  #v(-0.2em)
  
  #for group in cv.skills [
    #if group.category != none and group.category != "" [
      #text(weight: "bold")[#group.category: ]
      #group.names.join(", ")
    ] else [
      #group.names.join(", ")
    ]
    #linebreak()
  ]
]
