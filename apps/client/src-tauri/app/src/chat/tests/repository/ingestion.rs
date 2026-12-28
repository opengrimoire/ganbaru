use super::*;

#[test]
fn ingestion_batches_adjacent_deltas_and_notifies_only_after_commit() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = pool_with_thread().await;
            let emitter = Arc::new(RecordingEmitter::default());
            let mut ingestor = ChatEventIngestor::new(pool.clone(), emitter.clone());
            ingestor
                .ingest(content_event("event-batch-1", "Hello "))
                .await
                .unwrap();
            ingestor
                .ingest(content_event("event-batch-2", "world"))
                .await
                .unwrap();
            assert_eq!(
                sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM chat_events")
                    .fetch_one(&pool)
                    .await
                    .unwrap(),
                0
            );
            assert!(emitter.0.lock().unwrap().is_empty());
            ingestor.flush().await.unwrap();
            let text: String = sqlx::query_scalar(
                "SELECT normalized_markdown FROM chat_messages WHERE id = 'assistant-message-1'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(text, "Hello world");
            let notifications = emitter.0.lock().unwrap();
            assert_eq!(notifications.len(), 1);
            assert_eq!(notifications[0].sequence, 1);
        });
}

#[test]
fn ingestion_splits_delta_batches_at_the_memory_bound() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = pool_with_thread().await;
            let emitter = Arc::new(RecordingEmitter::default());
            let mut ingestor = ChatEventIngestor::new(pool.clone(), emitter.clone());
            let first = "a".repeat(40 * 1024);
            let second = "b".repeat(40 * 1024);
            ingestor
                .ingest(content_event("event-bounded-1", &first))
                .await
                .unwrap();
            ingestor
                .ingest(content_event("event-bounded-2", &second))
                .await
                .unwrap();
            ingestor.flush().await.unwrap();
            assert_eq!(
                sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM chat_events")
                    .fetch_one(&pool)
                    .await
                    .unwrap(),
                2
            );
            let text: String = sqlx::query_scalar(
                "SELECT normalized_markdown FROM chat_messages WHERE id = 'assistant-message-1'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(text, format!("{first}{second}"));
            let preview: String =
                sqlx::query_scalar("SELECT latest_preview FROM chat_threads WHERE id = 'thread-1'")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(preview, "b".repeat(2000));
            assert_eq!(emitter.0.lock().unwrap().len(), 2);
        });
}

#[test]
fn ingestion_bounds_command_output_with_a_visible_notice() {
    tokio::runtime::Runtime::new().expect("start a runtime").block_on(async {
        let pool = pool_with_thread().await;
        let emitter = Arc::new(RecordingEmitter::default());
        let mut ingestor = ChatEventIngestor::new(pool.clone(), emitter);
        let mut first = content_event("event-output-1", &"a".repeat(2 * 1024 * 1024 - 10));
        let mut second = content_event("event-output-2", &"b".repeat(100));
        let mut discarded = content_event("event-output-3", "must not be retained");
        for request in [&mut first, &mut second, &mut discarded] {
            let CanonicalEvent::ContentDelta(delta) = &mut request.runtime.event else {
                unreachable!()
            };
            delta.item_id = "command-1".to_string();
            delta.stream_kind = ContentStreamKind::CommandOutput;
        }
        ingestor.ingest(first).await.unwrap();
        ingestor.ingest(second).await.unwrap();
        ingestor.ingest(discarded).await.unwrap();
        ingestor.flush().await.unwrap();
        let payloads: Vec<String> = sqlx::query_scalar(
            "SELECT payload_data FROM chat_events WHERE event_type = 'content_delta' ORDER BY sequence",
        ).fetch_all(&pool).await.unwrap();
        let retained = payloads
            .into_iter()
            .map(|payload| {
                serde_json::from_str::<serde_json::Value>(&payload).unwrap()["payload"]["delta"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect::<String>();
        assert!(retained.contains("[Output truncated at the 2 MiB Chat artifact limit]"));
        assert!(!retained.contains("must not be retained"));
        assert!(retained.len() <= 2 * 1024 * 1024 + 64);
    });
}

#[test]
fn ingestion_retains_a_pending_batch_after_append_failure() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = pool_with_thread().await;
            let emitter = Arc::new(RecordingEmitter::default());
            let mut ingestor = ChatEventIngestor::new(pool.clone(), emitter.clone());
            ingestor
                .ingest(content_event("event-retry", "retained"))
                .await
                .unwrap();
            sqlx::query(
                "CREATE TRIGGER reject_chat_event
             BEFORE INSERT ON chat_events
             BEGIN SELECT RAISE(ABORT, 'fixture rejection'); END",
            )
            .execute(&pool)
            .await
            .unwrap();
            assert!(ingestor.flush().await.is_err());
            assert!(emitter.0.lock().unwrap().is_empty());
            sqlx::query("DROP TRIGGER reject_chat_event")
                .execute(&pool)
                .await
                .unwrap();
            ingestor.flush().await.unwrap();
            assert_eq!(
                sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM chat_events")
                    .fetch_one(&pool)
                    .await
                    .unwrap(),
                1
            );
            assert_eq!(emitter.0.lock().unwrap().len(), 1);
        });
}

#[test]
fn ingestion_rejects_diagnostics_that_are_not_redacted() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = pool_with_thread().await;
            let emitter = Arc::new(RecordingEmitter::default());
            let mut ingestor = ChatEventIngestor::new(pool, emitter);
            let mut request = content_event("event-secret", "ignored");
            request.runtime.redacted_diagnostic = Some(VersionedJson {
                schema_version: 1,
                value: serde_json::json!({ "authorization": "Bearer private" }),
            });
            request.diagnostic_expires_at =
                Some(UtcTimestamp::new("2026-07-21T12:00:00Z").unwrap());
            assert!(ingestor.ingest(request).await.is_err());

            let mut request = content_event("event-home-path", "ignored");
            request.runtime.redacted_diagnostic = Some(VersionedJson {
                schema_version: 1,
                value: serde_json::json!({ "detail": "c:\\users\\person\\secret.txt" }),
            });
            request.diagnostic_expires_at =
                Some(UtcTimestamp::new("2026-07-21T12:00:00Z").unwrap());
            assert!(ingestor.ingest(request).await.is_err());
        });
}

#[test]
fn ingestion_caps_streamed_message_text_with_a_notice_and_warning() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = pool_with_thread().await;
            let emitter = Arc::new(RecordingEmitter::default());
            let mut ingestor = ChatEventIngestor::new(pool.clone(), emitter);
            let chunk = "a".repeat(3 * 1024 * 1024);
            for index in 0..3 {
                ingestor
                    .ingest(content_event(&format!("event-message-{index}"), &chunk))
                    .await
                    .unwrap();
            }
            ingestor
                .ingest(content_event(
                    "event-message-dropped",
                    "must not be retained",
                ))
                .await
                .unwrap();
            ingestor.flush().await.unwrap();
            let text: String = sqlx::query_scalar(
                "SELECT normalized_markdown FROM chat_messages WHERE id = 'assistant-message-1'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert!(text.ends_with("[Text truncated at the 8 MiB Chat message limit]\n"));
            assert!(!text.contains("must not be retained"));
            assert!(text.len() <= 8 * 1024 * 1024 + 64);
            assert_eq!(text_limit_warnings(&pool).await, 1);
        });
}

#[test]
fn ingestion_caps_streamed_text_across_the_items_of_one_turn() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = pool_with_thread().await;
            let emitter = Arc::new(RecordingEmitter::default());
            let mut ingestor = ChatEventIngestor::new(pool.clone(), emitter);
            let chunk = "b".repeat(3 * 1024 * 1024 + 512 * 1024);
            for item in 0..6 {
                for part in 0..2 {
                    let mut request = content_event(&format!("event-turn-{item}-{part}"), &chunk);
                    let CanonicalEvent::ContentDelta(delta) = &mut request.runtime.event else {
                        unreachable!()
                    };
                    delta.item_id = format!("assistant-message-{item}");
                    ingestor.ingest(request).await.unwrap();
                }
            }
            ingestor.flush().await.unwrap();
            let texts: Vec<String> = sqlx::query_scalar(
                "SELECT normalized_markdown FROM chat_messages ORDER BY sequence_anchor",
            )
            .fetch_all(&pool)
            .await
            .unwrap();
            let retained = texts.iter().map(String::len).sum::<usize>();
            assert_eq!(texts.len(), 5, "items after the turn cap are not stored");
            assert!(texts[4].ends_with("[Text truncated at the 32 MiB Chat turn limit]\n"));
            assert!(retained <= 32 * 1024 * 1024 + 64);
            assert_eq!(text_limit_warnings(&pool).await, 1);
        });
}

async fn text_limit_warnings(pool: &sqlx::SqlitePool) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM chat_events
         WHERE event_type = 'runtime_warning' AND payload_data LIKE '%streamed_text_limit%'",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

fn plan_event(event_id: &str, delta: &str) -> AppendCanonicalEventRequest {
    let mut request = content_event(event_id, delta);
    request.runtime.event = CanonicalEvent::ProposedPlanDelta(ProposedPlanDeltaEvent {
        plan_id: "plan-1".to_string(),
        delta: delta.to_string(),
        content_index: 0,
    });
    request
}

#[test]
fn ingestion_batches_and_caps_proposed_plan_deltas() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = pool_with_thread().await;
            let emitter = Arc::new(RecordingEmitter::default());
            let mut ingestor = ChatEventIngestor::new(pool.clone(), emitter);
            for index in 0..100 {
                ingestor
                    .ingest(plan_event(&format!("event-plan-small-{index}"), "x"))
                    .await
                    .unwrap();
            }
            ingestor.flush().await.unwrap();
            assert_eq!(
                sqlx::query_scalar::<_, i64>(
                    "SELECT COUNT(*) FROM chat_events WHERE event_type = 'proposed_plan_delta'"
                )
                .fetch_one(&pool)
                .await
                .unwrap(),
                1,
                "adjacent plan deltas share one stored batch"
            );
            let chunk = "p".repeat(3 * 1024 * 1024);
            for index in 0..3 {
                ingestor
                    .ingest(plan_event(&format!("event-plan-{index}"), &chunk))
                    .await
                    .unwrap();
            }
            ingestor
                .ingest(plan_event("event-plan-dropped", "must not be retained"))
                .await
                .unwrap();
            ingestor.flush().await.unwrap();
            let markdown: String =
                sqlx::query_scalar("SELECT markdown FROM chat_plans WHERE id = 'plan-1'")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert!(markdown.starts_with(&"x".repeat(100)));
            assert!(markdown.ends_with("[Text truncated at the 8 MiB Chat message limit]\n"));
            assert!(!markdown.contains("must not be retained"));
            assert!(markdown.len() <= 8 * 1024 * 1024 + 64);
            assert_eq!(text_limit_warnings(&pool).await, 1);
        });
}

/// A clock the test advances by hand, so idle flush timing does not depend on the machine.
#[derive(Clone)]
struct ManualClock {
    start: std::time::Instant,
    offset: Arc<Mutex<std::time::Duration>>,
}

impl ManualClock {
    fn new() -> Self {
        Self {
            start: std::time::Instant::now(),
            offset: Arc::new(Mutex::new(std::time::Duration::ZERO)),
        }
    }

    fn advance(&self, by: std::time::Duration) {
        *self.offset.lock().unwrap() += by;
    }

    fn source(&self) -> crate::chat::ingestion::IngestionClock {
        let clock = self.clone();
        Arc::new(move || clock.start + *clock.offset.lock().unwrap())
    }
}

async fn stored_events(pool: &sqlx::SqlitePool) -> i64 {
    sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM chat_events")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[test]
fn ingestion_flushes_a_held_delta_only_after_the_idle_interval() {
    use crate::chat::ingestion::LIVE_DELTA_FLUSH_INTERVAL;
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = pool_with_thread().await;
            let emitter = Arc::new(RecordingEmitter::default());
            let clock = ManualClock::new();
            let mut ingestor =
                ChatEventIngestor::new(pool.clone(), emitter.clone()).with_clock(clock.source());
            ingestor
                .ingest(content_event("event-idle-1", "Hello "))
                .await
                .unwrap();
            clock.advance(LIVE_DELTA_FLUSH_INTERVAL / 2);
            ingestor
                .ingest(content_event("event-idle-2", "world"))
                .await
                .unwrap();
            clock.advance(LIVE_DELTA_FLUSH_INTERVAL / 2 - std::time::Duration::from_millis(1));
            assert!(!ingestor.flush_if_idle().await.unwrap());
            assert_eq!(stored_events(&pool).await, 0);
            assert!(emitter.0.lock().unwrap().is_empty());

            clock.advance(std::time::Duration::from_millis(1));
            assert!(ingestor.flush_if_idle().await.unwrap());
            assert_eq!(stored_events(&pool).await, 1);
            {
                let notifications = emitter.0.lock().unwrap();
                assert_eq!(notifications.len(), 1);
                assert_eq!(notifications[0].since_sequence, 1);
                assert_eq!(notifications[0].sequence, 1);
            }
            assert!(!ingestor.flush_if_idle().await.unwrap());
            let text: String = sqlx::query_scalar(
                "SELECT normalized_markdown FROM chat_messages WHERE id = 'assistant-message-1'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(text, "Hello world");
        });
}

#[test]
fn ingestion_stores_an_idle_delta_before_merging_the_next_one() {
    use crate::chat::ingestion::LIVE_DELTA_FLUSH_INTERVAL;
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = pool_with_thread().await;
            let emitter = Arc::new(RecordingEmitter::default());
            let clock = ManualClock::new();
            let mut ingestor =
                ChatEventIngestor::new(pool.clone(), emitter.clone()).with_clock(clock.source());
            ingestor
                .ingest(content_event("event-late-1", "first "))
                .await
                .unwrap();
            clock.advance(LIVE_DELTA_FLUSH_INTERVAL);
            ingestor
                .ingest(content_event("event-late-2", "second"))
                .await
                .unwrap();
            assert_eq!(stored_events(&pool).await, 1);
            assert!(!ingestor.flush_if_idle().await.unwrap());
            ingestor.flush().await.unwrap();
            let notifications = emitter.0.lock().unwrap();
            assert_eq!(
                notifications
                    .iter()
                    .map(|notification| (notification.since_sequence, notification.sequence))
                    .collect::<Vec<_>>(),
                vec![(1, 1), (2, 2)]
            );
        });
}

#[test]
fn ingestion_flushes_a_held_delta_at_once_for_an_event_it_cannot_merge() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = pool_with_thread().await;
            let emitter = Arc::new(RecordingEmitter::default());
            let clock = ManualClock::new();
            let mut ingestor =
                ChatEventIngestor::new(pool.clone(), emitter.clone()).with_clock(clock.source());
            ingestor
                .ingest(content_event("event-split-1", "message"))
                .await
                .unwrap();
            let mut reasoning = content_event("event-split-2", "thinking");
            if let CanonicalEvent::ContentDelta(delta) = &mut reasoning.runtime.event {
                delta.item_id = "reasoning-1".to_string();
                delta.stream_kind = ContentStreamKind::ReasoningText;
            }
            ingestor.ingest(reasoning).await.unwrap();
            assert_eq!(stored_events(&pool).await, 1);
            assert_eq!(emitter.0.lock().unwrap().len(), 1);
        });
}

#[test]
fn idle_flush_ticker_stores_a_held_delta_and_stops_with_the_ingestor() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = pool_with_thread().await;
            let emitter = Arc::new(RecordingEmitter::default());
            let ingestor = Arc::new(tokio::sync::Mutex::new(ChatEventIngestor::new(
                pool.clone(),
                emitter.clone(),
            )));
            ingestor
                .lock()
                .await
                .ingest(content_event("event-ticker", "streamed"))
                .await
                .unwrap();
            let ticker = tokio::spawn(crate::chat::ingestion::run_idle_flush(Arc::downgrade(
                &ingestor,
            )));
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while emitter.0.lock().unwrap().is_empty() {
                assert!(
                    std::time::Instant::now() < deadline,
                    "the ticker never flushed"
                );
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            assert_eq!(stored_events(&pool).await, 1);
            drop(ingestor);
            tokio::time::timeout(std::time::Duration::from_secs(10), ticker)
                .await
                .expect("the ticker stops once the ingestor is dropped")
                .unwrap();
        });
}

struct FixedSecrets(Vec<Arc<RegisteredSecret>>);

impl SecretRedactor for FixedSecrets {
    fn registered(&self, thread_id: &ChatThreadId) -> Vec<Arc<RegisteredSecret>> {
        if thread_id.as_str() == "thread-1" {
            self.0.clone()
        } else {
            Vec::new()
        }
    }
}

const PROVIDED_SECRET: &str = "pk-live-7f3a9c";

fn secret_ingestor(pool: &sqlx::SqlitePool) -> ChatEventIngestor {
    let secret = RegisteredSecret::new(
        "API key",
        ganbaru_chat::credentials::SecretValue::new(PROVIDED_SECRET).unwrap(),
    );
    ChatEventIngestor::new(pool.clone(), Arc::new(RecordingEmitter::default()))
        .with_secret_redactor(Arc::new(FixedSecrets(vec![Arc::new(secret)])))
}

async fn assistant_text(pool: &sqlx::SqlitePool) -> String {
    sqlx::query_scalar(
        "SELECT normalized_markdown FROM chat_messages WHERE id = 'assistant-message-1'",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[test]
fn ingestion_redacts_a_provided_secret_split_across_deltas() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = pool_with_thread().await;
            let mut ingestor = secret_ingestor(&pool);
            for (index, piece) in ["The key is pk-", "live-", "7f3a9c, keep it safe"]
                .iter()
                .enumerate()
            {
                ingestor
                    .ingest(content_event(&format!("event-split-{index}"), piece))
                    .await
                    .unwrap();
                ingestor.flush().await.unwrap();
            }
            ingestor.flush().await.unwrap();
            assert_eq!(
                assistant_text(&pool).await,
                "The key is pk-live-7f3a9c, keep it safe"
                    .replace(PROVIDED_SECRET, "[secret: API key]")
            );
            assert!(!stored_text(&pool).await.contains(PROVIDED_SECRET));
        });
}

#[test]
fn ingestion_keeps_a_held_secret_prefix_that_never_completes() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = pool_with_thread().await;
            let mut ingestor = secret_ingestor(&pool);
            ingestor
                .ingest(content_event("event-prefix-1", "Values start with pk-li"))
                .await
                .unwrap();
            ingestor.flush().await.unwrap();
            assert_eq!(assistant_text(&pool).await, "Values start with ");
            ingestor
                .ingest(content_event("event-prefix-2", "pk-"))
                .await
                .unwrap();
            ingestor
                .ingest(canonical_request(
                    "event-prefix-complete",
                    None,
                    CanonicalEvent::ItemCompleted(ItemLifecycleEvent {
                        item_id: "assistant-message-1".to_string(),
                        kind: CanonicalItemKind::AssistantMessage,
                        status: ActivityStatus::Completed,
                        title: None,
                        detail: None,
                        safe_metadata: None,
                    }),
                ))
                .await
                .unwrap();
            assert_eq!(assistant_text(&pool).await, "Values start with pk-lipk-");
        });
}

#[test]
fn ingestion_redacts_a_provided_secret_in_every_provider_field() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = pool_with_thread().await;
            let mut ingestor = secret_ingestor(&pool);
            let mut request = canonical_request(
                "event-fields",
                None,
                CanonicalEvent::ItemCompleted(ItemLifecycleEvent {
                    item_id: "command-1".to_string(),
                    kind: CanonicalItemKind::CommandExecution,
                    status: ActivityStatus::Completed,
                    title: Some(format!("curl -H 'Authorization: {PROVIDED_SECRET}'")),
                    detail: Some(format!("sent {PROVIDED_SECRET}")),
                    safe_metadata: None,
                }),
            );
            request.runtime.provider_reference = Some(VersionedJson {
                schema_version: 1,
                value: serde_json::json!({ "argv": ["curl", PROVIDED_SECRET] }),
            });
            request.runtime.redacted_diagnostic = Some(VersionedJson {
                schema_version: 1,
                value: serde_json::json!({ "detail": format!("echo {PROVIDED_SECRET}") }),
            });
            request.diagnostic_expires_at =
                Some(UtcTimestamp::new("2026-07-21T12:00:00Z").unwrap());
            ingestor.ingest(request).await.unwrap();
            ingestor.flush().await.unwrap();
            let stored = stored_text(&pool).await;
            assert!(stored.contains("[secret: API key]"));
            assert!(!stored.contains(PROVIDED_SECRET));
        });
}
