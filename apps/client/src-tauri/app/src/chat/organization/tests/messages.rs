//! Message validation: participant references, mentions, thread eligibility, search terms, and posted push confirmations.

use super::*;

#[test]
fn plain_at_text_is_valid_but_does_not_invoke_a_agent() {
    tauri::async_runtime::block_on(async {
        let pool = migrated_pool().await;
        let request = message("Please ask @atlas to review this.");
        validate_message_request(&request).unwrap();
        let invocation = resolve_invoked_agent(
            &pool,
            &ChatConversationId::new("conversation:test").unwrap(),
            None,
            &request.references,
        )
        .await
        .unwrap();
        assert!(invocation.is_none());
    });
}

#[test]
fn only_structured_participant_references_make_top_level_messages_thread_eligible() {
    let mut request = message("Ordinary channel message");
    assert!(!has_thread_eligible_mention(&request));

    request.normalized_markdown = "@Atlas Please review this.".to_string();
    request.references = vec![participant_reference(
        "reference:atlas",
        ChatParticipantId::new("participant:atlas").unwrap(),
        ChatParticipantKind::AiAgent,
        "Atlas",
        "@Atlas",
        0,
        6,
    )];

    assert!(has_thread_eligible_mention(&request));
}

#[test]
fn mentioning_a_person_or_yourself_opens_a_thread_but_a_folder_alone_does_not() {
    for kind in [ChatParticipantKind::LocalUser, ChatParticipantKind::Human] {
        let mut request = message("@Me Remember this.");
        request.references = vec![participant_reference(
            "reference:me",
            ChatParticipantId::new("participant:me").unwrap(),
            kind,
            "Me",
            "@Me",
            0,
            3,
        )];
        assert!(has_thread_eligible_mention(&request));
    }

    let folder = ChatMessageReference::WorkingFolder {
        metadata: ChatReferenceMetadata {
            reference_id: ChatMessageReferenceId::new("reference:folder").unwrap(),
            label_snapshot: "app".to_string(),
            start_offset: 0,
            end_offset: 4,
            plain_text_projection: "#app".to_string(),
        },
        working_folder_id: ProjectWorkingFolderId::new("folder:app").unwrap(),
    };
    let mut request = message("#app builds again.");
    request.references = vec![folder];
    assert!(!has_thread_eligible_mention(&request));
}

#[test]
fn active_continuations_reject_new_authority_bearing_references() {
    let participant = participant_reference(
        "reference:atlas",
        ChatParticipantId::new("participant:atlas").unwrap(),
        ChatParticipantKind::AiAgent,
        "Atlas",
        "@Atlas",
        0,
        6,
    );
    assert!(!has_authority_bearing_references(std::slice::from_ref(
        &participant
    )));
    require_continuation_scope_is_unchanged(true, &[participant]).unwrap();

    let channel = ChatMessageReference::Channel {
        metadata: ChatReferenceMetadata {
            reference_id: ChatMessageReferenceId::new("reference:source-channel").unwrap(),
            label_snapshot: "source".to_string(),
            start_offset: 0,
            end_offset: 7,
            plain_text_projection: "#source".to_string(),
        },
        channel_id: ChatChannelId::new("channel:source").unwrap(),
    };
    assert!(has_authority_bearing_references(std::slice::from_ref(
        &channel
    )));
    let error =
        require_continuation_scope_is_unchanged(true, std::slice::from_ref(&channel)).unwrap_err();
    assert_eq!(error.code, ChatErrorCode::Conflict);
    require_continuation_scope_is_unchanged(false, &[channel]).unwrap();
}

#[test]
fn two_structured_ai_mentions_are_rejected_before_dispatch() {
    tauri::async_runtime::block_on(async {
        let pool = migrated_pool().await;
        for index in 1..=2 {
            sqlx::query(
                "INSERT INTO chat_participants
                    (id, participant_kind, display_name, created_at, updated_at)
                 VALUES (?, 'ai_agent', ?, ?, ?)",
            )
            .bind(format!("participant:agent-{index}"))
            .bind(format!("Agent {index}"))
            .bind("2026-08-01T00:00:00.000Z")
            .bind("2026-08-01T00:00:00.000Z")
            .execute(&pool)
            .await
            .unwrap();
        }
        let references = (1..=2)
            .map(|index| {
                participant_reference(
                    &format!("reference:agent-{index}"),
                    ChatParticipantId::new(format!("participant:agent-{index}")).unwrap(),
                    ChatParticipantKind::AiAgent,
                    &format!("Agent {index}"),
                    &format!("@Agent {index}"),
                    u64::try_from((index - 1) * 9).unwrap(),
                    u64::try_from(index * 9).unwrap(),
                )
            })
            .collect::<Vec<_>>();
        let error = resolve_invoked_agent(
            &pool,
            &ChatConversationId::new("conversation:test").unwrap(),
            None,
            &references,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Validation);
        assert_eq!(error.field.as_deref(), Some("references"));
    });
}

#[test]
fn message_validation_rejects_duplicate_atomic_mention_ranges() {
    let mut request = message("@Atlas");
    let reference = participant_reference(
        "reference:duplicate",
        ChatParticipantId::new("participant:atlas").unwrap(),
        ChatParticipantKind::AiAgent,
        "Atlas",
        "@Atlas",
        0,
        6,
    );
    request.references = vec![reference.clone(), reference];
    let error = validate_message_request(&request).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("references"));
}

#[test]
fn fts_queries_are_bounded_and_quote_each_term() {
    assert_eq!(
        normalized_fts_query("review exact-folder").unwrap(),
        "\"review\" AND \"exact-folder\""
    );
    assert!(normalized_fts_query("   ").is_err());
    assert!(normalized_fts_query(&"x".repeat(501)).is_err());
}

#[test]
fn a_posted_push_confirmation_marks_its_request_pushed() {
    use ganbaru_chat::coordination::contracts::ChatPushRequestState;
    use ganbaru_chat::coordination::push_requests::{
        PUSH_CONFIRMATION_REFERENCE_PREFIX, push_confirmation_id, read_push_request_state,
    };
    tauri::async_runtime::block_on(async {
        let pool = migrated_pool().await;
        seed_review_assignment_with_stranded_replies(&pool).await;
        let request_item = "item:push-request";
        let mention = "@Review agent".to_owned();
        let mut request = message("@Review agent Pushed topic to origin.");
        request.channel_id = ChatChannelId::new("channel:review").unwrap();
        request.reply_thread_id = Some(ChatReplyThreadId::new("reply-thread:review").unwrap());
        request.references = vec![ChatMessageReference::Participant {
            metadata: ChatReferenceMetadata {
                reference_id: ChatMessageReferenceId::new(
                    push_confirmation_id(PUSH_CONFIRMATION_REFERENCE_PREFIX, request_item).unwrap(),
                )
                .unwrap(),
                label_snapshot: "Review agent".to_owned(),
                start_offset: 0,
                end_offset: mention.len() as u64,
                plain_text_projection: mention,
            },
            participant_id: ChatParticipantId::new("participant:review-agent").unwrap(),
            participant_kind: ChatParticipantKind::AiAgent,
        }];
        let person_id = ganbaru_chat::local_participant::local_participant_id(&pool)
            .await
            .unwrap();
        let state = |item: &'static str| {
            let pool = pool.clone();
            async move {
                let mut connection = pool.acquire().await.unwrap();
                read_push_request_state(&mut connection, item)
                    .await
                    .unwrap()
            }
        };
        assert_ne!(state(request_item).await, ChatPushRequestState::Pushed);

        let mut transaction = pool.begin().await.unwrap();
        super::workflow::insert_communication_message(
            &mut transaction,
            super::workflow::CommunicationMessageWrite {
                author: super::workflow::MessageAuthor::LocalPerson,
                item_id: &super::common::conversation_item_id(&person_id).unwrap(),
                revision_id: &super::common::message_revision_id(&person_id).unwrap(),
                conversation_id: &ChatConversationId::new("conversation:review").unwrap(),
                reply_thread_id: request.reply_thread_id.as_ref(),
                order_key: "a3",
                content: (&request).into(),
                attachments: super::common::AttachmentSource::Device(&request.attachment_ids),
                invoked_agent_id: None,
                now: &UtcTimestamp::new("2026-08-04T17:07:00.000Z").unwrap(),
            },
        )
        .await
        .unwrap();
        transaction.commit().await.unwrap();

        assert_eq!(state(request_item).await, ChatPushRequestState::Pushed);
        assert_ne!(state("item:other").await, ChatPushRequestState::Pushed);
    });
}

#[test]
fn a_guest_posts_in_a_channel_held_without_its_project() {
    tauri::async_runtime::block_on(async {
        let pool = migrated_pool().await;
        seed_review_assignment_with_stranded_replies(&pool).await;
        super::context_packages::hold_review_channel_without_project(&pool).await;
        let mut request = message("Looks good from here");
        request.client_command_id = ChatCommandId::new("command:guest-post").unwrap();
        request.channel_id = ChatChannelId::new("channel:review").unwrap();
        let posted = super::routing::post_request(&pool, &request)
            .await
            .expect("a channel held without its project takes messages");
        let conversation: Option<String> =
            sqlx::query_scalar("SELECT conversation_id FROM chat_conversation_items WHERE id = ?")
                .bind(posted.item_id.as_str())
                .fetch_optional(&pool)
                .await
                .unwrap();
        assert_eq!(conversation.as_deref(), Some("conversation:review"));
    });
}
