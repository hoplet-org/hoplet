# Rig website

## Goal & why
A public site for Rig that explains it in one look and gets people to install it. The line is
**"Handle your services from here."** Rig is the one place you handle apps, databases, domains and
backups on every server you own, without SSH, while taking almost nothing from the server.

## Goals / non-goals
- Goals: home page, download page, changelog, docs at `/docs`, 404, SEO metadata, sitemap, robots,
  OG image, accessible and fast, reduced-motion aware.
- Non-goals: blog, pricing, team/about page, newsletter, testimonials, invented numbers.
- Anti-goals: punchline copy, stock imagery, glowing gradients, emerald/neon/purple-blue palettes.

## Constraints
- Lives in the existing `docs/` Next.js 16 + Fumadocs app (static export, trailing slash).
  Home moves from a redirect to the marketing page; docs stay at `/docs/`.
- Facts only from the repo. RAM figures are targets, labelled as such.
- License FSL-1.1-ALv2: say "source-available", never "open source".

## Chosen approach
- Brand: corner-mark logo (right-angle bracket + square), basalt `#12151C`, porcelain `#EDF1F6`,
  mulberry `#C45D86` (primary actions/active selection only), indigo `#4C72B0` secondary.
  Barlow display, Inter text, Commit Mono code. Motion 140–220 ms, no bounce.
- Dark-first, with a light theme for docs.
- Product visuals are built in HTML (multi-server dashboard mock, deploy strip, rig.toml plan),
  not screenshots, so they stay crisp, themeable and truthful.
- Components in the style of Magic UI / Aceternity (border beam, spotlight cards, animated
  terminal, marquee), hand-written with `motion` + Tailwind, no extra UI kits.

## Spec — home sections
1. Nav: logo, Docs, Download, Changelog, GitHub.
2. Hero: line, subline, copyable install command, "Read the docs"; dashboard mock with server
   sidebar, services and the deploy strip `PULL → BUILD → CHECK → SWAP → LIVE`.
3. Every server in one app (desktop multi-server).
4. Deploy what you have (git, Dockerfile, Railpack, static/SPA, Compose, `rig up`, `rig adopt`).
5. Light on the server (frame visual: Rig is the hairline, your apps fill the box).
6. What's handled for you (databases + backups, domains + HTTPS, previews, secrets, rollbacks,
   snapshots, metrics + alerts, team roles).
7. Four ways in: web, desktop, CLI, MCP (with approval example) + rig.toml plan.
8. Yours to keep: source-available, adopt in, export out.
9. Closing install CTA, footer.
