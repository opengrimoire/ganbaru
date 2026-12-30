//! Making an open channel of the shared project private, by its owner on the desktop that
//! anchors it.

use super::*;
use crate::collaboration::private_chat::convert::{ChannelPrivacyRequest, make_channel_private};
use crate::collaboration::scoped::{ShareBlock, access_view, set_restricted};
use ganbaru_collaboration::PeopleSources;

/// An open channel of the project `shared`, created by Alice.
struct OpenChannel {
    channel_id: String,
    conversation_id: String,
}

impl Anchor {
    /// Creates the channel `name` that the whole project reads, and seals it into the project's
    /// space.
    async fn open_channel(&self, name: &str) -> OpenChannel {
        let requested =
            ChatChannelId::new(ganbaru_chat::ids::new_id("channel").expect("channel id"))
                .expect("channel id");
        let rows = NewConversationRows::channel(
            &self.alice.public_key().contact_id(),
            "shared",
            &requested,
        )
        .expect("channel rows");
        let mut transaction = self.pool.begin().await.expect("begin");
        ganbaru_chat::local_participant::ensure_local_participant(&mut transaction)
            .await
            .expect("local participant");
        insert_conversation_rows(&mut transaction, &rows, Some((name, "Plans")))
            .await
            .expect("insert the channel");
        transaction.commit().await.expect("commit the channel");
        let channel = OpenChannel {
            channel_id: rows.channel_id().expect("the channel").as_str().to_string(),
            conversation_id: rows.conversation_id.clone(),
        };
        let root = scope_root(ScopeKind::ChatChannel, &channel.channel_id).expect("root");
        self.settle(|| async {
            ganbaru_chat_services::private_standing::shared_home(&self.pool, &root)
                .await
                .expect("read the channel's home")
                .is_some()
        })
        .await;
        channel
    }

    /// Makes `channel_id` private to `staying`, opening the scopes of `scopes`.
    async fn make_private(
        &self,
        channel_id: &str,
        staying: &[PersonPublicKey],
        scopes: &ShareableScopes,
    ) -> Result<PrivateSettled, CollaborationError> {
        let request = ChannelPrivacyRequest {
            project_id: "shared".to_string(),
            channel_id: channel_id.to_string(),
            member_keys: staying.iter().map(PersonPublicKey::to_text).collect(),
        };
        with_passes(
            &self.host,
            &self.runtime,
            make_channel_private(
                &self.pool,
                &self.runtime,
                &self.signer,
                &request,
                staying,
                &self.alice.public_key(),
                scopes,
                ChildSpaces::released(),
            ),
        )
        .await
    }

    /// Why `caller` cannot make `channel_id` private here, as the access view reports it.
    async fn private_block(&self, channel_id: &str, caller: &PersonPublicKey) -> serde_json::Value {
        let view = access_view(
            &self.pool,
            &channel_target(channel_id),
            caller,
            &PeopleSources::default(),
            &open_scopes(),
            ChildSpaces::released(),
            super::super::super::scoped::now_ms(),
        )
        .await
        .expect("read the channel's access");
        serde_json::to_value(view).expect("serialize the access")["privateBlock"].clone()
    }

    /// Whether a space claims `channel_id`.
    async fn has_space(&self, channel_id: &str) -> bool {
        space_of_scope(&self.pool, ScopeKind::ChatChannel, channel_id)
            .await
            .expect("read the channel's space")
            .is_some()
    }
}

fn channel_target(channel_id: &str) -> ScopeTarget {
    ScopeTarget {
        kind: ScopeKind::ChatChannel,
        root_key: channel_id.to_string(),
    }
}

#[tokio::test]
async fn an_open_channel_becomes_private_to_the_people_who_stay() {
    let anchor = Anchor::sharing("private-convert-flow").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    let carol = PersonKeyPair::generate().expect("carol").1.public_key();
    anchor.invite(bob).await;
    anchor.invite(carol).await;
    let channel = anchor.open_channel("roadmap").await;
    let alice = anchor.alice.public_key();
    assert_eq!(
        anchor.private_block(&channel.channel_id, &alice).await,
        serde_json::Value::Null
    );
    assert_eq!(
        anchor.private_block(&channel.channel_id, &bob).await,
        serde_json::to_value(ShareBlock::NotParentOwner).expect("serialize the block")
    );

    let settled = anchor
        .make_private(&channel.channel_id, &[bob], &open_scopes())
        .await
        .expect("make the channel private");
    assert_eq!(settled.conversation_id, channel.conversation_id);
    assert_eq!(settled.stopped, None);
    assert!(settled.not_added.is_empty(), "{:?}", settled.not_added);
    anchor
        .settle(|| anchor.admits_only(&channel.conversation_id, &bob))
        .await;

    let listed = anchor.listed_one(&channel.conversation_id).await;
    assert_eq!(listed["state"], "active", "{listed}");
    assert_eq!(listed["name"], "roadmap", "{listed}");
    assert_eq!(listed["createdBySelf"], true, "{listed}");
    assert_eq!(
        waiting_count(&anchor.pool, &channel.conversation_id).await,
        0
    );
    let child = space_of_scope(&anchor.pool, ScopeKind::ChatChannel, &channel.channel_id)
        .await
        .expect("read the channel's space")
        .expect("the channel has a space");
    let project = project_space(&anchor.pool).await;
    assert_ne!(child.space, project);
    let now_ms = super::super::super::scoped::now_ms();
    let staying = active_members(&anchor.pool, &child.space, now_ms)
        .await
        .expect("read the channel's people");
    assert_eq!(staying, HashSet::from([alice, bob]));
    let project_people = active_members(&anchor.pool, &project, now_ms)
        .await
        .expect("read the project's people");
    assert_eq!(project_people, HashSet::from([alice, bob, carol]));

    let again = anchor
        .make_private(&channel.channel_id, &[bob, carol], &open_scopes())
        .await;
    assert!(
        matches!(again, Err(CollaborationError::Refused(_))),
        "{again:?}"
    );
    assert_eq!(
        waiting_count(&anchor.pool, &channel.conversation_id).await,
        0
    );
}

#[tokio::test]
async fn a_change_to_private_is_refused_before_anything_is_written() {
    let anchor = Anchor::sharing("private-convert-refusals-flow").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    let alice = anchor.alice.public_key();
    let channel = anchor.open_channel("roadmap").await;
    let conversation = channel.conversation_id.as_str();

    let stranger = anchor
        .make_private(&channel.channel_id, &[bob], &open_scopes())
        .await;
    assert!(
        matches!(stranger, Err(CollaborationError::InvalidRequest(_))),
        "{stranger:?}"
    );
    let closed = anchor
        .make_private(
            &channel.channel_id,
            &[],
            &ShareableScopes::for_tests(&[ScopeKind::Project]),
        )
        .await;
    assert!(
        matches!(closed, Err(CollaborationError::NotShareable(_))),
        "{closed:?}"
    );

    // The generic membership switch names nobody who stays, so it would leave everyone out.
    let switched = set_restricted(
        &anchor.pool,
        &anchor.runtime,
        &channel_target(&channel.channel_id),
        true,
        &alice,
        &open_scopes(),
        ChildSpaces::released(),
    )
    .await;
    assert!(
        matches!(switched, Err(CollaborationError::Refused(_))),
        "{switched:?}"
    );

    let mut conn = anchor.pool.acquire().await.expect("connection");
    let now = ganbaru_chat_contracts::models::UtcTimestamp::new("2026-11-20T00:00:00Z")
        .expect("timestamp");
    ganbaru_chat::project_defaults::ensure_project_chat_defaults(&mut conn, "shared", &now)
        .await
        .expect("create the default channel");
    drop(conn);
    let (_, default_channel) =
        ganbaru_chat::project_defaults::default_channel_ids("shared").expect("default ids");
    let default = anchor
        .make_private(&default_channel, &[], &open_scopes())
        .await;
    assert!(
        matches!(default, Err(CollaborationError::Refused(_))),
        "{default:?}"
    );

    sqlx::query("UPDATE chat_channels SET archived_at = updated_at WHERE id = ?")
        .bind(&channel.channel_id)
        .execute(&anchor.pool)
        .await
        .expect("archive the channel");
    let archived = anchor
        .make_private(&channel.channel_id, &[], &open_scopes())
        .await;
    assert!(
        matches!(archived, Err(CollaborationError::Refused(_))),
        "{archived:?}"
    );

    assert_eq!(waiting_count(&anchor.pool, conversation).await, 0);
    assert!(!anchor.has_space(&channel.channel_id).await);
    assert!(!anchor.has_space(&default_channel).await);
}
