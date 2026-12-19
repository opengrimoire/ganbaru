# Work environments

**Planned.** A work environment is a context template that prepares the user's workspace for a Calendar occurrence or a manual activity. It is distinct from an AI execution environment and grants no filesystem or Chat authority.

## Portable context

A work environment can define portable intent such as:

- Project and optional task, Note, or Chat destination.
- Music phase assignments.
- Distraction rule overrides.
- Edge-panel context.
- Preferred application and browser resources, as user-approved references.

Portable intent can sync in the future even when a device cannot perform every action.

## Desktop actions

Desktop adapters may offer:

- Open an explicitly selected application.
- Open or focus approved browser task resources.
- Minimize a previously activated environment window when it is safely identified.
- Prepare Music and the relevant Ganbaru context.

Closing an application is never a generic environment action. If supported, it follows [anti-distraction native enforcement](distractions/native-apps.md): on-demand selection, protected-app policy, exact process identity, fresh persisted authorization, confirmation, and fail-safe behavior. Process name or PID alone is not enough.

The app never closes terminals, editors, browsers with unsaved work, system utilities, shells, generic runtimes, or unrelated processes only because the new template does not list them.

## Activation

A user can assign an environment to a Calendar event or activate it manually. Activation shows a preview of the actions that the current device supports. Destructive or state-discarding actions require explicit confirmation.

Activation keeps drafts, open review state, active timers, and active provider runs. It can suggest or open a linked conversation. It never retargets provider continuation, changes an execution folder, or broadens participant access.

An unsupported action appears as unavailable only when that helps explain portability. Otherwise the normal action flow omits it.

## Templates and overrides

Events reference a stable environment template. Activation reads the current template, unless the event stores an explicit snapshot for a behavior that must stay stable.

Each per-event override is typed by its owning feature, such as a Music phase override. Overrides never become one unvalidated environment JSON blob.

Before activation ships, each feature must document its precedence between global defaults, project defaults, environment intent, event snapshots, and event overrides.

## Mobile boundary

Mobile can use portable context and feature defaults but cannot orchestrate arbitrary applications like a desktop. Android selected-app distraction blocking is a separate safety feature, not environment window management.

## AI execution distinction

A human work environment prepares the person's context. An AI execution environment is exactly one authorized project working folder or private scratch generation, resolved for a run. Activating a work environment cannot grant an agent access, choose an unapproved folder, or change a running provider session.

See [Calendar](calendar/README.md), [Music automation](music/automation.md), [Distraction blocker](distractions/README.md), [Edge panel](edge-panel.md), and [Chat execution](chat/execution-and-workspace.md).
