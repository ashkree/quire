---
name: shadcn-ui
description: Adding and styling shadcn/ui components in Quire's React + Tailwind frontend (`ui/`) while enforcing Paper & Notes palette tokens and INV-9 offline constraints.
---

# Quire shadcn/ui Guide

Quire's desktop UI lives in `ui/` (Vite + React + TypeScript + Tailwind CSS v4 + shadcn/ui).

## Adding Components

Use the shadcn CLI targeting `ui/` (or query the project's `shadcn` MCP server configured in `.mcp.json` and `.agents/mcp_config.json`):

```bash
pnpm --dir ui dlx shadcn@latest add <component-name>
```

Components are installed under `ui/src/components/ui/` using the `@/` path alias (`ui/src/*`).

## Strict Paper & Notes Palette Rules

Quire uses a warm, tactile **Paper & Notes** theme defined in `ui/src/index.css`:

- **ZERO pure white (`#FFFFFF` / `#fff` / `bg-white` / `text-white`)** and **ZERO pure black (`#000000` / `#000` / `bg-black` / `text-black`)** anywhere in `ui/src/`.
- Always use semantic theme tokens:
  - Canvas background: `bg-background` (`#E8E4D8` warm parchment desk)
  - Floating paper cards & popovers: `bg-card` / `bg-popover` (`#F4F2EA`)
  - Primary Asphalt ink & active pills: `bg-primary text-primary-foreground` (`#302F2C` / `#EFEDE3`)
  - Recessed surfaces & inputs: `bg-secondary` (`#ECE9DF`) / `bg-muted` (`#E3DEC9`)
  - Subtle warm-stone borders: `border-border` (`#D6CFC0`)
  - Lavender Haze focus rings & accents: `ring-ring` / `bg-accent` (`#92A9E1`)
- Keep floating paper cards rounded (`rounded-lg` = `1.125rem` / `18px`) with subtle warm Asphalt elevation shadows (`rgba(48, 47, 44, ...)`).
- Editorial headings use `font-serif` (local system serif stack); body copy uses `font-sans`; metadata/badges/IDs use `font-mono`.

## Offline-Only Invariant (`INV-9`)

- **No external CDNs, Google Fonts, or remote assets** in `ui/index.html`, `ui/src/index.css`, or any React component.
- All fonts are local system stacks; the tactile paper grain (`body::before` & `body::after`) uses inline SVG `feTurbulence` data URIs.
- When adding a shadcn component, audit it for any `bg-white`, `text-white`, `bg-black`, or `text-black` utility classes and replace them with semantic tokens (`bg-card`, `text-primary-foreground`, `bg-primary`, etc.).
