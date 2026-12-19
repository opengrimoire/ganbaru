# Profile

Profile is the vault-local identity of the local person. Communication, assignment, review, and collaboration surfaces reuse it. Settings stores an optional display name, full name, and profile picture. The display name is the primary visible identity. A surface that needs a visible label can use localized contextual copy such as `You`, for example when the display name is empty.

## Picture

The profile picture picker accepts PNG, JPEG, and WebP files up to 3 MB. It refuses SVG, because SVG can hold interactive or external content.

Ganbaru copies the selected image into `assets/profile/` under a name derived from its content. A portable preference stores only the managed relative path and the byte size. Sync brings the preference and the picture file to the person's other devices, and avatars reload once the file arrives. Replacing or removing the picture deletes the previous managed file.

## Editing

Settings opens one avatar panel. In it the person uploads, replaces, adjusts, or removes the picture, chooses whether the avatar shows it, and chooses a color. Icons and emoji are only for projects and groups, so a person always reads as a photo or initials.

- Uploading opens a square crop editor, so position and zoom are set in the same step. Canceling deletes the newly copied file.
- The app keeps the original image. The profile preferences store only the crop center and zoom, and every avatar applies them.
- The color is a slot of the active theme's event palette, so it follows theme changes. A vault without a saved color picks a random slot once and saves it.
- Without a shown image, the avatar shows the first character of each of the first two display-name words on that color.
- Chat messages and local Projects assignee or reviewer placeholders use the same renderer, so the identity looks the same everywhere.

Profile has no save button. Picture, crop, and color changes save at once. A name saves when its field loses focus, on Enter, or on leaving the section. Escape restores the saved name. An invalid name stays unsaved and shows its message.

## Identity in Chat

Chat stores the local person as a stable participant ID. It resolves that participant through the current Profile each time it renders a name or avatar. So a new display name or picture updates old messages, reply participants, member avatars, and message search results, without a rewrite of message content or history. Sent mentions keep their embedded participant label snapshots, because those preserve the text and context sent at that time. AI agents and other people resolve through their own participant identities, and the local Profile never overrides them.

The local profile represents a human participant. Each user-created AI agent has a distinct Agent-labeled identity. Provider accounts and models are execution metadata, not people. The base system seeds no AI agent. The UI must not let an agent impersonate the local person or another person.

## Collaboration

[Contacts and invitations](collaboration/README.md) adds participant and device identity, invitations, membership, and resource grants. It does not turn the local profile into a global hosted Ganbaru account. The contact card and each shared space share the display name, the optional full name, and the avatar color. The full name shows on the person card in Chat. A person exposes a display identity to the spaces they are in and keeps other profile data private. Identity visibility follows the same channel, project, Notes, task-discussion, and working-folder access boundaries as content.
