# Project dependency cascade testing

**Status: Reference.** Native code calculates dependencies. Gantt geometry and date dragging stay in TypeScript.

## Automated coverage

Native tests compute complete chains independent of any view window. They cover downstream propagation, optional date fields, milestones, cycles, undated or invalid dates, foreign endpoints, overflow, protected work, and bounded input.

- A failed write on a later task rolls back every earlier date, revision, history row, and the receipt.
- A committed receipt survives reopening SQLite and does not overwrite a later edit on retry.

Frontend tests validate untrusted preview payloads and suppress late results after project switches. They keep the reviewed proposal and operation identity when apply is uncertain, and they preserve newer canonical task revisions.

## Manual acceptance

Run in the real desktop and Android app:

- Hide a dependency endpoint by filtering or collapsing Gantt. Date review still lists every affected task with original date, proposed date, and reason.
- Apply a branched chain with a milestone and due-date-only tasks. Durations and populated date fields survive reopening the project.
- A completed, archived, or Calendar-scheduled affected task explains the conflict and blocks Apply. Reference-only links allow ordinary date repair.
- A change made in another window after preview makes Apply report that review changed.
- Delay preview and switch projects. The old proposal never appears.
- Interrupt apply and retry. Confirm that dates and history change once.
- Gantt drag feedback stays immediate. Task detail, selection, keyboard navigation, and touch scrolling still work.
