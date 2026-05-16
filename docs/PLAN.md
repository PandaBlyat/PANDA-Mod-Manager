# PANDA — Design Plan

> Mod manager for **S.T.A.L.K.E.R. Anomaly**, built to retire Mod Organizer 2.

## Goals (in priority order)

1. **Install mods without leaving the app.** Paste a ModDB URL → mod
   appears in your library, no browser opens.
2. **Sharable modlists.** Export your entire setup as a single `.panda`
   file; a friend imports it and gets a byte-identical install.
3. **Real LTX conflict resolution.** 3-way merge of `.ltx` configs, the
   #1 pain point in Anomaly modding.
4. **Symlink-based, never destructive.** `gamedata/` is owned by PANDA;
   uninstalls are instant and clean.
5. **Profiles done right.** Switch between Vanilla+QoL, Hardcore, etc.
   without restarting or copying files.

## Scope

- **Platform:** Windows-only at launch.
- **Game version:** Vanilla Anomaly 1.5.1/1.5.2. Modpack support
  (GAMMA/EFP/BaS) is a Phase 6+ consideration.
- **Stack:** Rust engine + Tauri 2 + Svelte UI. MIT licensed.

## Architecture

```
+----------------+         +-----------------+
|  Svelte UI     |  ipc    |  Tauri shell    |
|  (ui/)         | <-----> |  (src-tauri/)   |
+----------------+         +--------+--------+
                                    |
                  +-----------------+-----------------+
                  |                 |                 |
            panda-core        panda-deploy      panda-archive
            (types,           (symlink           (zip/7z extract,
             manifest,         engine, plan,      layout detect)
             library,          conflict map,
             profile)          backup safety)
                  |
              panda-ltx (Phase 2)
              panda-moddb (Phase 3)
              panda-modpack (Phase 4)
```

### Engine crates (in this repo)

- **`panda-core`** — pure types and on-disk formats. No I/O against the
  network. Manifest, library scanning, profile, paths.
- **`panda-deploy`** — symlink planner + executor. Given a profile and
  library, produce a `DeployPlan` (a diff against current state) and
  apply it. Backs up pre-existing `gamedata/` files to `_panda/backup/`.
- **`panda-archive`** — zip / 7z extraction with traversal-safe joining
  and `gamedata/`-layout detection (root, wrapper folder, ambiguous).
- **`panda-ltx`** — LTX parser and 3-way merger. **Phase 2**, stubbed.
- **`panda-cli`** — CLI driver. Useful for CI and field debugging
  (`panda status`). Same APIs the Tauri shell will call.

### Crates that don't exist yet (deferred)

- **`panda-moddb`** — ModDB scraping via embedded WebView2. Phase 3.
- **`panda-modpack`** — `.panda` file format (export/import). Phase 4.
- **`panda-index`** — client for the community mod-index repo. Phase 3.

## On-disk layout

```
<PANDA_DATA_DIR>/
├── library/
│   └── mods/
│       └── <mod-id>/
│           ├── panda.json        # manifest
│           └── gamedata/...      # actual mod content
├── profiles/
│   └── default.json
├── settings.json
└── logs/

<ANOMALY_DIR>/
├── gamedata/                     # owned by PANDA: symlinks only
│   └── ... (links into <PANDA_DATA_DIR>/library/mods/*/gamedata/)
└── _panda/
    ├── deployed.json             # which links PANDA owns
    └── backup/                   # pre-existing files we preserved
```

`gamedata/` is the only directory PANDA touches inside the Anomaly
install. We never modify the user's `bin/`, `db/`, etc.

## Deployment model

Profile order is **lowest-priority first, last-wins**. When two enabled
mods both ship the same `gamedata/` relative path, the later entry in
the profile wins. The loser is recorded in the plan's conflict map so
the UI can show it.

The deploy algorithm:

1. Walk each enabled mod's `gamedata/` in reverse profile order.
2. The first mod to claim each relative path becomes the winner.
3. Compare the desired link set against `_panda/deployed.json`.
4. Emit `CreateLink` / `RemoveLink` actions for the diff.
5. On apply: back up any pre-existing user files; create symlinks (fall
   back to hardlinks on Windows without Developer Mode).
6. Persist the new `deployed.json`.

Re-running `deploy` with no changes is a no-op (verified in the
integration test).

## ModDB strategy — the honest version

ModDB has no public API and actively blocks scrapers, but **per-user
on-demand downloads from a real browser engine are not the threat
model they care about.**

1. **Community index first.** A separate repo (`panda-mod-index`) holds
   one JSON file per curated mod with direct download URL, version,
   dependencies, conflicts. Curated by trusted modders. Built from
   crowdsourced PANDA install events (after install, PANDA offers
   "share this entry to the index" → one-click PR).
2. **Hidden WebView2 fallback.** When a user pastes a ModDB URL not in
   the index, PANDA spins up an invisible WebView2 instance to load
   the page, executes Cloudflare's JS, picks a mirror, downloads. No
   browser window opens. This is exactly what Wabbajack does and is
   stable in practice.
3. **User-visible webview as last resort.** For Mega / Google Drive /
   anything needing user interaction, PANDA opens an embedded webview
   with the page loaded and watches its download folder. Always works.

Centralized scraping (proxying downloads through a PANDA server, or
mass-crawling ModDB's catalog) is **not** part of the design and would
get us blocked.

## Roadmap

| Phase | Scope | Status |
|------:|-------|--------|
| 1 | Engine: manifest, library, symlink deploy, archive extraction, CLI | **in progress** |
| 2 | Tauri shell + Svelte UI + LTX 3-way merger | next |
| 3 | ModDB integration (hidden WebView2 + community index repo) | |
| 4 | `.panda` modpack export/import | |
| 5 | Polish: signed installer, auto-update, dependency resolution | |
| 6+ | Modpack manager support (GAMMA / EFP / BaS) | speculative |

## Known risks

- **Windows symlinks need Developer Mode or admin.** Mitigation:
  fallback to hardlinks (no privilege needed) on a per-file basis. Done
  in `panda-deploy`.
- **ModDB HTML changes break our parser.** Mitigation: webview fallback
  + community index, both of which sidestep parser fragility.
- **Community index needs maintainers.** Mitigation: in-app PR
  generation reduces friction to near zero. Recruit 2-3 trusted modders
  early.
- **Some "mods" are .exe patchers.** Mitigation: surface them, never
  auto-run.
