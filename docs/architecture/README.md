# Architecture

Ganbaru is a pnpm and Cargo monorepo. It holds one Svelte 5 frontend, a Tauri v2 application shell, Tauri-free Rust domain crates, Android adapter plugins, and a Chromium extension. Canonical data stays local. Platforms share domain behavior, but each platform keeps only the authority it really has.

This documentation records why the major boundaries exist. `package.json`, `apps/client/package.json`, `Cargo.toml`, and the package manifests own the exact dependency versions. The [workspace map in `AGENTS.md`](../../AGENTS.md#workspace-structure) owns the directory list.

## System shape

| Layer | Primary location | Responsibility |
| --- | --- | --- |
| Product UI | `apps/client/src/` | Svelte components, typed client models, local presentation state, and platform-adaptive shells |
| Tauri composition | `apps/client/src-tauri/app/` | Commands, managed state, lifecycle, platform services, and adapter composition |
| Domain services | `crates/ganbaru-*` | Tauri-free persistence, contracts, provider transports, filesystem boundaries, and reusable logic |
| Durable storage | `crates/ganbaru-db/migrations/` and the active vault | SQLite schema, managed assets, and file-authoritative documents |
| Android adapters | `crates/ganbaru-mobile-*` and `apps/client/src-tauri/gen/android/` | Notifications, document transfer, media, anti-distraction access, and Android application integration |
| Browser integration | `extensions/chromium/` and `crates/ganbaru-native-messaging/` | Chromium blocking, status, and local native messaging |

The desktop binary and the mobile library entry stay thin. `ganbaru-tauri-app` owns application composition. A core crate does not depend on Tauri when its domain can be tested and reused on its own.

## Runtime boundaries

### Frontend and native backend

The frontend calls typed wrappers under `apps/client/src/lib/api/`. Tauri commands validate input and delegate to application or domain services. The frontend never opens the SQLite database directly. An IPC response is not trusted only because it comes from the local process.

Long-running or user-sized filesystem and platform work stays bounded and off the asynchronous command executors. Database transactions stay on the asynchronous SQLx path. See [Native backend](native-backend.md#asynchronous-and-blocking-work).

### Desktop and mobile

Desktop and mobile select different composition roots and frontend entries at build time. They share components and domain services only where the behavior is really common. Desktop process control, the tray, native coding-agent execution, local working folders, the updater, and detached windows never enter Android bundles.

Android uses narrow native plugins for capabilities that a WebView cannot provide reliably. See the [platform index](../platforms/README.md).

### Canonical and derived data

SQLite owns structured application records and the Notes graph. Files own formats that are naturally external or user-authored, such as project working files. Search indexes, exported Markdown, projections, caches, benchmark databases, and device-local runtime state are derived or scoped data. They never compete with the canonical stores.

[Data architecture](../data/architecture.md) owns the full storage contract.

### Optional integrations

Native coding-agent providers, browser blocking, YouTube, Spotify, Android system services, sync, and future BYOK assistants all sit behind explicit adapters. Provider trust, browser installation, operating-system permission, or network reachability never widens application authority on its own. See [Integration boundaries](integrations.md).

## Technology choices

- **Svelte 5 with runes** gives local reactive state without an external state manager.
- **Vite** builds separate desktop and mobile entry graphs from one frontend workspace.
- **Tailwind CSS and shared primitives in `components/ui/`** give reusable UI foundations. Ganbaru owns its product-specific components.
- **Tauri v2** supplies the native shell, the command boundary, platform configuration, and desktop or mobile composition. A [GPUI desktop interface](../gpui/README.md) is planned.
- **Rust** owns SQLite, filesystem safety, provider processes, media playback, native messaging, platform services, and bounded background work.
- **SQLx with SQLite** gives the canonical structured store and embedded timestamped migrations.
- **Turborepo over pnpm workspaces** coordinates frontend tasks. Cargo owns the Rust workspace.

Add a dependency only for an implemented boundary, never for speculative future use. Character-level text merging is deferred, and Notes block text replicates as a surfaced register, so no text CRDT is a dependency. Planned BYOK, external MCP, diary, sleep, and gamification work stays out of the dependency manifests until implementation starts.

## Detailed documents

- [Frontend](frontend.md): Svelte structure, file naming and placement, state, localization, and loading boundaries.
- [UI foundations](ui-foundations.md): shared surfaces, rows, fields, controls, scroll fades, and hover submenus.
- [Native backend](native-backend.md): Rust workspace, Tauri composition, persistence, and native services.
- [Integration boundaries](integrations.md): Chat providers, browser integration, media, platform adapters, and networked systems.
- [Architecture decisions](decisions/README.md): focused decisions whose rationale should outlive a particular implementation.
- [Data architecture](../data/architecture.md): sources of truth and the Ganbaru folder.
- [Security](../data/security/README.md): threat model and enforcement boundaries.
