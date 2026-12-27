//! Pure agent access resolution shared by persistence, sync effects, and runtime adapters.
//!
//! A channel's access comes from the channel, else its project, else the app. Each agent then
//! works at that level or the closest narrower behavior its provider can enforce on the device.

use ganbaru_chat_contracts::models::{
    ChatAccessDowngradeReason, ChatAgentAccess, ChatAgentAccessSource, ChatEffectiveAgentAccess,
    ChatFolderCapability, ChatRuntimeApprovalPolicy, ProviderAuthoritySupport,
};
use sha2::{Digest, Sha256};

#[cfg(test)]
pub(crate) mod test_support;

/// What one agent may do under a requested access level with one provider's enforcement.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResolvedAgentAccess {
    pub requested: ChatAgentAccess,
    /// `None` when the provider cannot even reply without a folder.
    pub effective: Option<ChatEffectiveAgentAccess>,
    pub folder_capability: ChatFolderCapability,
    pub runtime_approval: ChatRuntimeApprovalPolicy,
    pub scratch_allowed: bool,
    /// How scratch commands are approved, meaningful only when `scratch_allowed`.
    pub scratch_approval: ChatRuntimeApprovalPolicy,
    /// Why the requested level failed, absent when the agent works as requested.
    pub downgrade_reason: Option<ChatAccessDowngradeReason>,
}

impl ResolvedAgentAccess {
    /// Whether the agent may work in the channel at all.
    pub const fn can_work(&self) -> bool {
        self.effective.is_some()
    }
}

/// The most a level can ever allow, whatever the provider supports.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AgentAccessCeiling {
    pub folder_capability: ChatFolderCapability,
    pub auto_approve: bool,
    pub scratch_allowed: bool,
}

/// Returns the most `level` allows with a provider that enforces everything.
pub const fn access_ceiling(level: ChatAgentAccess) -> AgentAccessCeiling {
    match level {
        ChatAgentAccess::Talk => AgentAccessCeiling {
            folder_capability: ChatFolderCapability::None,
            auto_approve: false,
            scratch_allowed: false,
        },
        ChatAgentAccess::Read => AgentAccessCeiling {
            folder_capability: ChatFolderCapability::Read,
            auto_approve: false,
            scratch_allowed: false,
        },
        ChatAgentAccess::Ask => AgentAccessCeiling {
            folder_capability: ChatFolderCapability::Publish,
            auto_approve: false,
            scratch_allowed: true,
        },
        ChatAgentAccess::Own => AgentAccessCeiling {
            folder_capability: ChatFolderCapability::Publish,
            auto_approve: true,
            scratch_allowed: true,
        },
    }
}

const fn command_capability(support: &ProviderAuthoritySupport) -> ChatFolderCapability {
    if support.classified_publish {
        ChatFolderCapability::Publish
    } else {
        ChatFolderCapability::Execute
    }
}

const fn supports_own(support: &ProviderAuthoritySupport) -> bool {
    support.confined_commands && support.writable_root && support.network_boundary
}

const fn supports_ask(support: &ProviderAuthoritySupport) -> bool {
    support.writable_root && support.network_boundary && support.person_approved_commands
}

const fn supports_edit_only(support: &ProviderAuthoritySupport) -> bool {
    support.writable_root && support.deny_shell && support.network_boundary
}

const fn supports_read(support: &ProviderAuthoritySupport) -> bool {
    support.read_only_root && support.deny_shell && support.network_boundary
}

const fn behavior(
    requested: ChatAgentAccess,
    effective: Option<ChatEffectiveAgentAccess>,
    support: &ProviderAuthoritySupport,
) -> ResolvedAgentAccess {
    let (folder_capability, runtime_approval, scratch_allowed) = match effective {
        Some(ChatEffectiveAgentAccess::Own) => (
            command_capability(support),
            ChatRuntimeApprovalPolicy::AutoApprove,
            true,
        ),
        Some(ChatEffectiveAgentAccess::Ask) => (
            command_capability(support),
            ChatRuntimeApprovalPolicy::Ask,
            true,
        ),
        Some(ChatEffectiveAgentAccess::EditOnly) => (
            ChatFolderCapability::Edit,
            ChatRuntimeApprovalPolicy::Ask,
            false,
        ),
        Some(ChatEffectiveAgentAccess::Read) => (
            ChatFolderCapability::Read,
            ChatRuntimeApprovalPolicy::Ask,
            false,
        ),
        Some(ChatEffectiveAgentAccess::Talk) | None => (
            ChatFolderCapability::None,
            ChatRuntimeApprovalPolicy::Ask,
            false,
        ),
    };
    ResolvedAgentAccess {
        requested,
        effective,
        folder_capability,
        runtime_approval,
        scratch_allowed,
        scratch_approval: runtime_approval,
        downgrade_reason: None,
    }
}

const fn failure_reason(level: ChatAgentAccess) -> ChatAccessDowngradeReason {
    match level {
        ChatAgentAccess::Own => ChatAccessDowngradeReason::CannotConfineCommands,
        ChatAgentAccess::Ask => ChatAccessDowngradeReason::CannotAskBeforeCommands,
        ChatAgentAccess::Read => ChatAccessDowngradeReason::CannotReadOnly,
        ChatAgentAccess::Talk => ChatAccessDowngradeReason::CannotIsolate,
    }
}

/// Resolves what an agent does under `requested` with `support`, falling back through own, ask,
/// edit only, read, and talk to the widest behavior that is no wider than the request.
pub fn resolve_agent_access(
    requested: ChatAgentAccess,
    support: &ProviderAuthoritySupport,
) -> ResolvedAgentAccess {
    let wants = |level: ChatAgentAccess| requested >= level;
    let effective = if wants(ChatAgentAccess::Own) && supports_own(support) {
        Some(ChatEffectiveAgentAccess::Own)
    } else if wants(ChatAgentAccess::Ask) && supports_ask(support) {
        Some(ChatEffectiveAgentAccess::Ask)
    } else if wants(ChatAgentAccess::Ask) && supports_edit_only(support) {
        Some(ChatEffectiveAgentAccess::EditOnly)
    } else if wants(ChatAgentAccess::Read) && supports_read(support) {
        Some(ChatEffectiveAgentAccess::Read)
    } else if support.isolated_conversation {
        Some(ChatEffectiveAgentAccess::Talk)
    } else {
        None
    };
    let mut resolved = behavior(requested, effective, support);
    if effective != Some(ChatEffectiveAgentAccess::from(requested)) {
        resolved.downgrade_reason = Some(failure_reason(requested));
    }
    resolved
}

/// Returns whether frozen authority exceeds what `level` can ever allow.
pub fn exceeds_access(
    level: ChatAgentAccess,
    folder_capability: ChatFolderCapability,
    runtime_approval: ChatRuntimeApprovalPolicy,
    uses_scratch: bool,
) -> bool {
    let ceiling = access_ceiling(level);
    folder_capability.rank() > ceiling.folder_capability.rank()
        || (runtime_approval == ChatRuntimeApprovalPolicy::AutoApprove && !ceiling.auto_approve)
        || (uses_scratch && !ceiling.scratch_allowed)
}

/// A channel or project access level with whose edit it is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StoredAgentAccess {
    pub level: ChatAgentAccess,
    /// Whether another person of a shared space may have written the level, as
    /// [`access_from_other_person_sql`] decides.
    pub from_other_person: bool,
}

/// Resolves a channel's access: the channel's own value, else its project's, else the app's.
///
/// A value another person wrote only narrows. It applies while it is no wider than what this
/// person's own settings give, which is the project's value when this person wrote it, else the
/// app's. A wider one gives way to those settings, and the source names the setting that applies.
pub fn effective_channel_access(
    channel: Option<StoredAgentAccess>,
    project: Option<StoredAgentAccess>,
    app: ChatAgentAccess,
) -> (ChatAgentAccess, ChatAgentAccessSource) {
    let personal = match project {
        Some(project) if !project.from_other_person => {
            (project.level, ChatAgentAccessSource::Project)
        }
        _ => (app, ChatAgentAccessSource::App),
    };
    let (stored, source) = match (channel, project) {
        (Some(channel), _) => (channel, ChatAgentAccessSource::Channel),
        (None, Some(project)) => (project, ChatAgentAccessSource::Project),
        (None, None) => return personal,
    };
    if stored.from_other_person && stored.level > personal.0 {
        personal
    } else {
        (stored.level, source)
    }
}

/// The widest access work another person asks of an agent can run under: the agent edits
/// files only with its owner approving each command. Own is never granted to another person.
pub const GRANTED_ACCESS_LIMIT: ChatAgentAccess = ChatAgentAccess::Ask;

/// The access work another person asks of an agent runs under: the narrowest of the ceiling of
/// the owner's grant, the channel's access, and the owner's app access, and never wider than
/// [`GRANTED_ACCESS_LIMIT`]. The channel's access is a shared setting any channel editor
/// changes, so it never widens what the owner granted or allows on their own device.
pub fn granted_request_access(
    grant_ceiling: ChatAgentAccess,
    channel: ChatAgentAccess,
    owner_app: ChatAgentAccess,
) -> ChatAgentAccess {
    grant_ceiling
        .min(channel)
        .min(owner_app)
        .min(GRANTED_ACCESS_LIMIT)
}

/// Id of the single row of app agent settings.
pub const APP_AGENT_SETTINGS_ID: &str = "vault";

/// The sync table and merge group that hold one scope's access level.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AccessSyncGroup {
    pub table_id: u16,
    pub group_id: u8,
}

/// The merge group of `chat_channels.agent_access`, keyed by the channel's id.
pub const CHANNEL_ACCESS_SYNC_GROUP: AccessSyncGroup = AccessSyncGroup {
    table_id: 364,
    group_id: 4,
};

/// The merge group of `chat_project_agent_settings.agent_access`, keyed by the project's id.
pub const PROJECT_ACCESS_SYNC_GROUP: AccessSyncGroup = AccessSyncGroup {
    table_id: 358,
    group_id: 1,
};

/// Returns an SQL condition that holds when another person may have written the access level of
/// the row whose sync key is the SQL expression `row_key`.
///
/// Only a row of a shared space can hold one. Its level is this person's when they edited it here
/// and the edit is not sealed yet, or when every version the merge still keeps comes from one of
/// their devices, live or removed, as the personal space lists them. Several kept versions are
/// concurrent edits, so one version from someone else, or no version at all, makes the condition
/// hold.
pub fn access_from_other_person_sql(group: AccessSyncGroup, row_key: &str) -> String {
    let AccessSyncGroup { table_id, group_id } = group;
    let group_bit = 1_u64 << group_id;
    format!(
        "(EXISTS (
             SELECT 1 FROM sync_rows access_row
             JOIN sync_spaces access_space
               ON access_space.space_id = access_row.space_id AND access_space.kind = 'shared'
             LEFT JOIN sync_register_versions access_version
               ON access_version.table_id = access_row.table_id
              AND access_version.row_key = access_row.row_key
              AND access_version.group_id = {group_id}
             WHERE access_row.table_id = {table_id} AND access_row.row_key = {row_key}
               AND NOT EXISTS (
                 SELECT 1 FROM sync_writers access_writer
                 JOIN sync_devices access_device
                   ON access_device.space_id = access_writer.space_id
                  AND access_device.device_id = access_writer.device_id
                 JOIN sync_spaces access_personal ON access_personal.kind = 'personal'
                 JOIN sync_devices access_own_device
                   ON access_own_device.space_id = access_personal.space_id
                  AND access_own_device.device_id = access_device.device_id
                  AND access_own_device.device_key = access_device.device_key
                 WHERE access_writer.space_id = access_row.space_id
                   AND access_writer.writer_id = access_version.writer_id
               )
         ) AND NOT EXISTS (
             SELECT 1 FROM sync_capture access_capture
             WHERE access_capture.table_id = {table_id} AND access_capture.row_key = {row_key}
               AND access_capture.mask & {group_bit} <> 0
         ))"
    )
}

/// Returns an SQL expression for the rank of the access level `level`, an SQL expression, in the
/// order talk, read, ask, own, or `unknown` when it names no level.
pub(crate) fn access_rank_sql(level: &str, unknown: i64) -> String {
    let arms = ChatAgentAccess::ALL
        .into_iter()
        .enumerate()
        .map(|(rank, access)| format!("WHEN '{}' THEN {rank}", access.as_str()))
        .collect::<Vec<_>>()
        .join(" ");
    format!("(CASE {level} {arms} ELSE {unknown} END)")
}

/// Returns an SQL scalar expression for the stored access level of the conversation whose id is
/// `conversation_id`, a column or parameter of the enclosing query, resolved like
/// [`effective_channel_access`]. A missing app settings row resolves to talk, so a damaged vault
/// grants nothing.
pub fn effective_access_level_sql(conversation_id: &str) -> String {
    let channel = "access_channel.agent_access";
    let project = "access_project.agent_access";
    let app = "access_app.agent_access";
    let other_channel =
        access_from_other_person_sql(CHANNEL_ACCESS_SYNC_GROUP, "access_channel.id");
    let other_project =
        access_from_other_person_sql(PROJECT_ACCESS_SYNC_GROUP, "access_project.project_id");
    let personal =
        format!("(CASE WHEN {project} IS NULL OR {other_project} THEN {app} ELSE {project} END)");
    // A level this build does not know ranks lowest, so it stays and grants nothing.
    let rank = |level: &str| access_rank_sql(level, -1);
    format!(
        "coalesce(
             (SELECT CASE
                  WHEN {channel} IS NULL THEN CASE
                      WHEN {project} IS NULL THEN {app}
                      WHEN {project_rank} > {app_rank} AND {other_project} THEN {app}
                      ELSE {project}
                  END
                  WHEN {channel_rank} > {personal_rank} AND {other_channel} THEN {personal}
                  ELSE {channel}
              END
              FROM chat_agent_app_settings access_app
              LEFT JOIN chat_conversations access_conversation
                ON access_conversation.id = {conversation_id}
              LEFT JOIN chat_channels access_channel
                ON access_channel.conversation_id = access_conversation.id
              LEFT JOIN chat_project_agent_settings access_project
                ON access_project.project_id = access_conversation.project_id
              WHERE access_app.id = '{APP_AGENT_SETTINGS_ID}'),
             '{talk}'
         )",
        project_rank = rank(project),
        app_rank = rank(app),
        channel_rank = rank(channel),
        personal_rank = rank(&personal),
        talk = ChatAgentAccess::Talk.as_str()
    )
}

/// Heading that introduces the app scope of instructions.
pub const APP_INSTRUCTIONS_HEADING: &str = "## Instructions for every channel";
/// Heading that introduces the project scope of instructions.
pub const PROJECT_INSTRUCTIONS_HEADING: &str = "## Project instructions";
/// Heading that introduces the channel scope of instructions.
pub const CHANNEL_INSTRUCTIONS_HEADING: &str = "## Channel instructions";

/// Joins the app, project, and channel instructions in that order under headings, skipping
/// scopes whose instructions are blank.
pub fn compose_instructions(app: &str, project: &str, channel: &str) -> String {
    [
        (APP_INSTRUCTIONS_HEADING, app),
        (PROJECT_INSTRUCTIONS_HEADING, project),
        (CHANNEL_INSTRUCTIONS_HEADING, channel),
    ]
    .into_iter()
    .filter_map(|(heading, text)| {
        let text = text.trim();
        (!text.is_empty()).then(|| format!("{heading}\n\n{text}"))
    })
    .collect::<Vec<_>>()
    .join("\n\n")
}

/// Returns the lowercase hex SHA-256 digest of composed instructions.
pub fn instructions_digest(instructions: &str) -> String {
    format!("{:x}", Sha256::digest(instructions.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn support_from_bits(bits: u16) -> ProviderAuthoritySupport {
        let bit = |index: u16| bits & (1 << index) != 0;
        ProviderAuthoritySupport {
            isolated_conversation: bit(0),
            internal_host_tools: true,
            deny_shell: bit(1),
            read_only_root: bit(2),
            writable_root: bit(3),
            confined_commands: bit(4),
            network_boundary: bit(5),
            classified_publish: bit(6),
            person_approved_commands: bit(7),
        }
    }

    fn full() -> ProviderAuthoritySupport {
        support_from_bits(u16::MAX)
    }

    #[test]
    fn full_support_works_at_every_requested_level() {
        let cases = [
            (ChatAgentAccess::Talk, ChatFolderCapability::None, false),
            (ChatAgentAccess::Read, ChatFolderCapability::Read, false),
            (ChatAgentAccess::Ask, ChatFolderCapability::Publish, true),
            (ChatAgentAccess::Own, ChatFolderCapability::Publish, true),
        ];
        for (level, folder, scratch) in cases {
            let resolved = resolve_agent_access(level, &full());
            assert_eq!(resolved.effective, Some(level.into()), "{level:?}");
            assert_eq!(resolved.folder_capability, folder, "{level:?}");
            assert_eq!(resolved.scratch_allowed, scratch, "{level:?}");
            assert_eq!(resolved.downgrade_reason, None, "{level:?}");
        }
        assert_eq!(
            resolve_agent_access(ChatAgentAccess::Own, &full()).runtime_approval,
            ChatRuntimeApprovalPolicy::AutoApprove
        );
        assert_eq!(
            resolve_agent_access(ChatAgentAccess::Ask, &full()).scratch_approval,
            ChatRuntimeApprovalPolicy::Ask
        );
    }

    #[test]
    fn unclassified_publish_stops_command_work_at_execute() {
        let support = ProviderAuthoritySupport {
            classified_publish: false,
            ..full()
        };
        for level in [ChatAgentAccess::Ask, ChatAgentAccess::Own] {
            assert_eq!(
                resolve_agent_access(level, &support).folder_capability,
                ChatFolderCapability::Execute
            );
        }
    }

    #[test]
    fn downgrades_name_why_the_requested_level_failed() {
        let cases = [
            (
                "no confinement asks instead",
                ChatAgentAccess::Own,
                ProviderAuthoritySupport {
                    confined_commands: false,
                    ..full()
                },
                Some(ChatEffectiveAgentAccess::Ask),
                ChatAccessDowngradeReason::CannotConfineCommands,
            ),
            (
                "no person approval edits without commands",
                ChatAgentAccess::Ask,
                ProviderAuthoritySupport {
                    person_approved_commands: false,
                    ..full()
                },
                Some(ChatEffectiveAgentAccess::EditOnly),
                ChatAccessDowngradeReason::CannotAskBeforeCommands,
            ),
            (
                "own without confinement or approval edits only",
                ChatAgentAccess::Own,
                ProviderAuthoritySupport {
                    confined_commands: false,
                    person_approved_commands: false,
                    ..full()
                },
                Some(ChatEffectiveAgentAccess::EditOnly),
                ChatAccessDowngradeReason::CannotConfineCommands,
            ),
            (
                "no writable root reads",
                ChatAgentAccess::Ask,
                ProviderAuthoritySupport {
                    writable_root: false,
                    ..full()
                },
                Some(ChatEffectiveAgentAccess::Read),
                ChatAccessDowngradeReason::CannotAskBeforeCommands,
            ),
            (
                "no read only root talks",
                ChatAgentAccess::Read,
                ProviderAuthoritySupport {
                    read_only_root: false,
                    ..full()
                },
                Some(ChatEffectiveAgentAccess::Talk),
                ChatAccessDowngradeReason::CannotReadOnly,
            ),
            (
                "no network boundary talks",
                ChatAgentAccess::Own,
                ProviderAuthoritySupport {
                    network_boundary: false,
                    ..full()
                },
                Some(ChatEffectiveAgentAccess::Talk),
                ChatAccessDowngradeReason::CannotConfineCommands,
            ),
            (
                "no isolation cannot talk",
                ChatAgentAccess::Talk,
                ProviderAuthoritySupport {
                    isolated_conversation: false,
                    ..full()
                },
                None,
                ChatAccessDowngradeReason::CannotIsolate,
            ),
        ];
        for (name, level, support, effective, reason) in cases {
            let resolved = resolve_agent_access(level, &support);
            assert_eq!(resolved.effective, effective, "{name}");
            assert_eq!(resolved.downgrade_reason, Some(reason), "{name}");
        }
    }

    #[test]
    fn edit_only_has_no_commands_and_no_scratch() {
        let resolved = resolve_agent_access(
            ChatAgentAccess::Ask,
            &ProviderAuthoritySupport {
                person_approved_commands: false,
                ..full()
            },
        );
        assert_eq!(resolved.folder_capability, ChatFolderCapability::Edit);
        assert!(!resolved.scratch_allowed);
        assert_eq!(resolved.runtime_approval, ChatRuntimeApprovalPolicy::Ask);
    }

    #[test]
    fn unworkable_agents_hold_no_authority() {
        let resolved = resolve_agent_access(ChatAgentAccess::Own, &support_from_bits(0));
        assert!(!resolved.can_work());
        assert_eq!(resolved.folder_capability, ChatFolderCapability::None);
        assert_eq!(resolved.runtime_approval, ChatRuntimeApprovalPolicy::Ask);
        assert!(!resolved.scratch_allowed);
    }

    #[test]
    fn resolution_never_exceeds_the_request_and_grows_with_it() {
        for bits in 0..256u16 {
            let support = support_from_bits(bits);
            let mut previous: Option<ResolvedAgentAccess> = None;
            for level in ChatAgentAccess::ALL {
                let resolved = resolve_agent_access(level, &support);
                if let Some(effective) = resolved.effective {
                    assert!(effective <= level.into(), "{bits:#b} {level:?}");
                }
                assert!(
                    !exceeds_access(
                        level,
                        resolved.folder_capability,
                        resolved.runtime_approval,
                        resolved.scratch_allowed
                    ),
                    "{bits:#b} {level:?}"
                );
                assert_eq!(
                    resolved.downgrade_reason.is_none(),
                    resolved.effective == Some(level.into()),
                    "{bits:#b} {level:?}"
                );
                if let Some(previous) = previous {
                    assert!(
                        previous.effective <= resolved.effective,
                        "{bits:#b} {level:?}"
                    );
                    assert!(
                        previous.folder_capability.rank() <= resolved.folder_capability.rank(),
                        "{bits:#b} {level:?}"
                    );
                }
                previous = Some(resolved);
            }
        }
    }

    #[test]
    fn exceeds_access_compares_against_the_level_ceiling() {
        use ChatFolderCapability as Folder;
        use ChatRuntimeApprovalPolicy::{Ask, AutoApprove};
        let cases = [
            (ChatAgentAccess::Talk, Folder::Read, Ask, false, true),
            (ChatAgentAccess::Talk, Folder::None, Ask, true, true),
            (ChatAgentAccess::Talk, Folder::None, Ask, false, false),
            (ChatAgentAccess::Read, Folder::Edit, Ask, false, true),
            (ChatAgentAccess::Read, Folder::Read, Ask, false, false),
            (
                ChatAgentAccess::Ask,
                Folder::Publish,
                AutoApprove,
                false,
                true,
            ),
            (ChatAgentAccess::Ask, Folder::Publish, Ask, true, false),
            (
                ChatAgentAccess::Own,
                Folder::Publish,
                AutoApprove,
                true,
                false,
            ),
        ];
        for (level, folder, approval, scratch, expected) in cases {
            assert_eq!(
                exceeds_access(level, folder, approval, scratch),
                expected,
                "{level:?} {folder:?} {approval:?} {scratch}"
            );
        }
    }

    fn this_person(level: ChatAgentAccess) -> Option<StoredAgentAccess> {
        Some(StoredAgentAccess {
            level,
            from_other_person: false,
        })
    }

    fn other_person(level: ChatAgentAccess) -> Option<StoredAgentAccess> {
        Some(StoredAgentAccess {
            level,
            from_other_person: true,
        })
    }

    #[test]
    fn a_level_from_another_person_applies_only_while_it_narrows() {
        use ChatAgentAccess::{Ask, Own, Read, Talk};
        use ChatAgentAccessSource::{App, Channel, Project};
        let cases = [
            (other_person(Own), None, Read, (Read, App)),
            (other_person(Talk), None, Read, (Talk, Channel)),
            (other_person(Read), None, Read, (Read, Channel)),
            (other_person(Own), this_person(Ask), Read, (Ask, Project)),
            (other_person(Own), other_person(Own), Read, (Read, App)),
            (other_person(Ask), other_person(Read), Own, (Ask, Channel)),
            (this_person(Own), other_person(Talk), Read, (Own, Channel)),
            (None, other_person(Own), Read, (Read, App)),
            (None, other_person(Talk), Read, (Talk, Project)),
        ];
        for (channel, project, app, expected) in cases {
            assert_eq!(
                effective_channel_access(channel, project, app),
                expected,
                "{channel:?} {project:?} {app:?}"
            );
        }
    }

    #[test]
    fn channel_access_inherits_from_project_then_app() {
        use ChatAgentAccess::{Ask, Own, Read, Talk};
        assert_eq!(
            effective_channel_access(this_person(Talk), this_person(Own), Ask),
            (Talk, ChatAgentAccessSource::Channel)
        );
        assert_eq!(
            effective_channel_access(None, this_person(Read), Own),
            (Read, ChatAgentAccessSource::Project)
        );
        assert_eq!(
            effective_channel_access(None, None, Own),
            (Own, ChatAgentAccessSource::App)
        );
    }

    #[test]
    fn instructions_join_scopes_in_order_and_skip_blank_ones() {
        assert_eq!(compose_instructions("", " \n", ""), "");
        assert_eq!(
            compose_instructions("Be brief.", "", "Review only.\n"),
            format!(
                "{APP_INSTRUCTIONS_HEADING}\n\nBe brief.\n\n{CHANNEL_INSTRUCTIONS_HEADING}\n\nReview only."
            )
        );
        let all = compose_instructions("a", "b", "c");
        let app = all.find(APP_INSTRUCTIONS_HEADING).unwrap();
        let project = all.find(PROJECT_INSTRUCTIONS_HEADING).unwrap();
        let channel = all.find(CHANNEL_INSTRUCTIONS_HEADING).unwrap();
        assert!(app < project && project < channel);
    }

    #[test]
    fn instructions_digest_is_stable_and_content_sensitive() {
        assert_eq!(
            instructions_digest(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_ne!(instructions_digest("a"), instructions_digest("b"));
    }

    #[test]
    fn a_talk_grant_reads_no_folder_even_where_the_channel_allows_reading() {
        let level = granted_request_access(
            ChatAgentAccess::Talk,
            ChatAgentAccess::Read,
            ChatAgentAccess::Own,
        );
        assert_eq!(level, ChatAgentAccess::Talk);
        let resolved = resolve_agent_access(level, &full());
        assert_eq!(resolved.folder_capability, ChatFolderCapability::None);
        assert!(!resolved.scratch_allowed);
        assert_eq!(
            resolved.effective,
            Some(ChatEffectiveAgentAccess::Talk),
            "talk work only replies from the channel"
        );
    }

    #[test]
    fn granted_work_takes_the_narrowest_level_and_never_owns() {
        for grant in ChatAgentAccess::ALL {
            for channel in ChatAgentAccess::ALL {
                for owner in ChatAgentAccess::ALL {
                    let level = granted_request_access(grant, channel, owner);
                    assert!(level <= grant && level <= channel && level <= owner);
                    assert!(
                        level <= GRANTED_ACCESS_LIMIT,
                        "{grant:?} {channel:?} {owner:?}"
                    );
                    let resolved = resolve_agent_access(level, &full());
                    assert_ne!(
                        resolved.runtime_approval,
                        ChatRuntimeApprovalPolicy::AutoApprove
                    );
                }
            }
        }
        assert_eq!(
            granted_request_access(
                ChatAgentAccess::Ask,
                ChatAgentAccess::Own,
                ChatAgentAccess::Own
            ),
            ChatAgentAccess::Ask
        );
        assert_eq!(
            granted_request_access(
                ChatAgentAccess::Ask,
                ChatAgentAccess::Own,
                ChatAgentAccess::Read
            ),
            ChatAgentAccess::Read
        );
    }
}
