# Product direction

Ganbaru is an anti-procrastination and anti-burnout productivity app. It combines planning, focus, knowledge, communication, and distraction blocking without hosted Ganbaru infrastructure.

The product is free, local-first, privacy-first, donation-funded, and licensed under AGPL 3.0. AI is optional. The app must stay useful when no provider is installed, configured, or reachable.

## Product principles

### Local ownership

The user controls their vault and their selected external working folders. Structured application data lives in SQLite. A canonical document stays a file when its format is naturally file-owned. Export formats do not silently become a second source of truth.

### Sustainable productivity

The product should help people make useful progress without rewarding exhaustion. Calendar capacity, recovery time, Pomodoro history, review load, and later delegation budgets are constraints, not obstacles to bypass.

### Connected systems with clear owners

Features should cooperate through typed, auditable transitions. Each system owns one kind of record:

- Calendar owns time.
- Projects owns committed work.
- Notes owns durable knowledge.
- Chat owns communication and provenance.
- Execution sessions own provider activity.

No feature should quietly duplicate the canonical records of another feature. The [system map](system-map.md) owns these boundaries.

### Progressive complexity

The first useful path should stay simple. Advanced recurrence, custom focus rhythms, automation, agent access, sync, and AI controls should appear when their context requires them. Powerful behavior must not make ordinary local use harder to understand.

### Explicit authority

These actions never grant broader access by implication: installing a provider, joining a channel, mentioning an AI agent, or having a record identifier. Sensitive reads, filesystem access, shell execution, external services, and cross-channel disclosure require explicit authority.

### Self-hosted and donation-funded

Ganbaru does not depend on a subscription or on a hosted service that the project operates. Product infrastructure such as sync must be user-provisioned and self-hostable. Its setup guidance must be easy for non-technical users to follow. Optional third-party integrations may use their documented external services.

### Platform-appropriate behavior

Linux and Windows are the primary desktop targets. Android is the first mobile implementation. macOS and iOS follow when their build, signing, and platform contracts are ready. Shared domain logic does not imply identical capabilities on every operating system.

### Text selection

Interface labels, controls, and explanatory dialog text are not selectable. User-authored content, editable fields, code, and terminal output stay selectable, so people can copy and work with their data.

## Product areas

The [feature index](../features/README.md) is the current capability map. The main product areas are:

- Calendar planning, recurrence, import, export, notifications, and capacity.
- Pomodoro focus rhythms, recovery, idle handling, and progress displays.
- Projects for tasks, planning views, dependencies, history, templates, and later structured delegation.
- Notes and Quick notes for durable knowledge and lightweight capture.
- Chat for project communication and optional local coding-agent execution.
- Distraction blockers for browsers, desktop applications, and selected Android applications.
- Music and app sounds integrated with focus and platform media controls.
- Themes, localization, profiles, and adaptive desktop and mobile shells.
- Device sync and collaboration between people, implemented in source with physical acceptance pending.
- Planned diary, sleep, work environment, and BYOK assistant systems, and deferred gamification.

Feature documents own detailed behavior. The [roadmap](../ROADMAP.md) owns delivery order.

## Scope boundaries

Ganbaru is not a hosted project-management service, an enterprise device-management product, a browser surveillance tool, or an automatic authority broker for AI. It does not collect telemetry or require a Ganbaru account.

Planned collaboration does not change the local-first source-of-truth model. Planned AI does not change the explicit authorization model. Planned gamification must measure genuine progress, without gambling with real money or punishing recovery.

## Related documents

- [System map](system-map.md): ownership and cross-feature transitions.
- [Feature index](../features/README.md): current implementation status and feature specifications.
- [Architecture](../architecture/README.md): current code and platform boundaries.
- [Data architecture](../data/architecture.md): storage categories and the vault.
- [Roadmap](../ROADMAP.md): remaining delivery sequence.
