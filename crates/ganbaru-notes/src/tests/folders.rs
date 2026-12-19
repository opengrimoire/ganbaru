use super::helpers::*;

const PROJECT_A: &str = "61616161-6161-4161-8161-616161616161";
const PROJECT_B: &str = "62626262-6262-4262-8262-626262626262";
const FOLDER_A: &str = "71717171-7171-4171-8171-717171717171";
const FOLDER_B: &str = "72727272-7272-4272-8272-727272727272";
const FOLDER_C: &str = "73737373-7373-4373-8373-737373737373";
const PAGE_D: &str = "44444444-4444-4444-8444-444444444444";

async fn seed_projects(pool: &SqlitePool) {
    sqlx::query("INSERT INTO project_groups (id, name, order_key) VALUES ('notes-folders', 'Notes folders', 'a1')")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO projects (id, name) VALUES (?1, 'Project A'), (?2, 'Project B');
         INSERT INTO collaboration_placements (id, group_id, order_key)
         VALUES (?1, 'notes-folders', 'a1'), (?2, 'notes-folders', 'a2')",
    )
    .bind(PROJECT_A)
    .bind(PROJECT_B)
    .execute(pool)
    .await
    .unwrap();
}

async fn create_project_page(
    pool: &SqlitePool,
    page_id: &str,
    block_id: &str,
    title: &str,
    folder_id: Option<&str>,
) {
    writes::create_page(
        pool,
        NotePageCreate {
            id: page_id.to_string(),
            title: title.to_string(),
            parent: workspace_parent(),
            folder_id: folder_id.map(str::to_string),
            project_id: Some(PROJECT_A.to_string()),
            first_block_id: block_id.to_string(),
            after_block_id: None,
            properties: None,
        },
    )
    .await
    .unwrap();
}

async fn create_folder(
    pool: &SqlitePool,
    id: &str,
    project_id: &str,
    parent_folder_id: Option<&str>,
    name: &str,
) {
    folders::create_folder(
        pool,
        NoteFolderCreate {
            id: id.to_string(),
            project_id: project_id.to_string(),
            parent_folder_id: parent_folder_id.map(str::to_string),
            name: name.to_string(),
        },
    )
    .await
    .unwrap();
}

#[test]
fn folders_create_list_update_and_reject_invalid_nesting() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        seed_projects(&pool).await;
        create_folder(&pool, FOLDER_A, PROJECT_A, None, "Research").await;
        create_folder(&pool, FOLDER_B, PROJECT_A, Some(FOLDER_A), "Sources").await;
        create_folder(&pool, FOLDER_C, PROJECT_B, None, "Other project").await;

        let listed = serde_json::to_value(folders::list_folders(&pool).await.unwrap()).unwrap();
        assert_eq!(listed.as_array().unwrap().len(), 3);
        assert_eq!(listed[1]["name"], "Sources");
        assert_eq!(listed[1]["parent_folder_id"], FOLDER_A);

        let updated = folders::update_folder(
            &pool,
            FOLDER_B,
            NoteFolderUpdate {
                parent_folder_id: None,
                name: "References".to_string(),
            },
        )
        .await
        .unwrap();
        let updated = serde_json::to_value(updated).unwrap();
        assert_eq!(updated["name"], "References");
        assert!(updated["parent_folder_id"].is_null());

        let cross_project = folders::update_folder(
            &pool,
            FOLDER_B,
            NoteFolderUpdate {
                parent_folder_id: Some(FOLDER_C.to_string()),
                name: "References".to_string(),
            },
        )
        .await;
        let Err(cross_project) = cross_project else {
            panic!("cross-project folder parent unexpectedly accepted");
        };
        assert_eq!(
            cross_project,
            "parent folder must belong to the same project"
        );

        folders::update_folder(
            &pool,
            FOLDER_B,
            NoteFolderUpdate {
                parent_folder_id: Some(FOLDER_A.to_string()),
                name: "References".to_string(),
            },
        )
        .await
        .unwrap();
        let descendant_move = folders::update_folder(
            &pool,
            FOLDER_A,
            NoteFolderUpdate {
                parent_folder_id: Some(FOLDER_B.to_string()),
                name: "Research".to_string(),
            },
        )
        .await;
        let Err(descendant_move) = descendant_move else {
            panic!("descendant folder parent unexpectedly accepted");
        };
        assert!(descendant_move.contains("cannot be moved under its descendant"));
    });
}

#[test]
fn folder_page_moves_keep_notion_parent_and_child_page_block_consistent() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        seed_projects(&pool).await;
        create_folder(&pool, FOLDER_A, PROJECT_A, None, "Research").await;
        create_project_page(&pool, PAGE_A, BLOCK_A, "Folder page", Some(FOLDER_A)).await;
        create_project_page(&pool, PAGE_B, BLOCK_B, "Parent page", None).await;

        let folder_page = reads::load_page(&pool, PAGE_A).await.unwrap();
        let folder_page = serde_json::to_value(folder_page).unwrap();
        assert_eq!(folder_page["page"]["parent"]["type"], "workspace");
        assert_eq!(folder_page["page"]["folder_id"], FOLDER_A);
        assert!(reads::get_block(&pool, PAGE_A, false).await.is_err());

        let nested = writes::move_page(
            &pool,
            PAGE_A,
            NoteMovePage {
                parent: page_parent(PAGE_B),
                folder_id: None,
            },
        )
        .await
        .unwrap();
        let nested = serde_json::to_value(nested).unwrap();
        assert_eq!(nested["page"]["parent"]["page_id"], PAGE_B);
        assert!(nested["page"]["folder_id"].is_null());
        assert_eq!(
            serde_json::to_value(reads::get_block(&pool, PAGE_A, false).await.unwrap()).unwrap()["type"],
            "child_page"
        );

        let moved_back = writes::move_page(
            &pool,
            PAGE_A,
            NoteMovePage {
                parent: workspace_parent(),
                folder_id: Some(FOLDER_A.to_string()),
            },
        )
        .await
        .unwrap();
        let moved_back = serde_json::to_value(moved_back).unwrap();
        assert_eq!(moved_back["page"]["parent"]["type"], "workspace");
        assert_eq!(moved_back["page"]["folder_id"], FOLDER_A);
        assert!(reads::get_block(&pool, PAGE_A, false).await.is_err());

        let duplicate = writes::duplicate_page(
            &pool,
            PAGE_A,
            NoteDuplicatePage {
                title: None,
                destination: None,
            },
        )
        .await
        .unwrap();
        let duplicate = serde_json::to_value(duplicate).unwrap();
        assert_eq!(duplicate["page"]["parent"]["type"], "workspace");
        assert_eq!(duplicate["page"]["folder_id"], FOLDER_A);
    });
}

#[test]
fn duplicate_page_places_the_copy_at_a_destination_and_leaves_the_original() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        seed_projects(&pool).await;
        create_folder(&pool, FOLDER_A, PROJECT_A, None, "Research").await;
        create_folder(&pool, FOLDER_B, PROJECT_B, None, "Elsewhere").await;
        create_project_page(&pool, PAGE_A, BLOCK_A, "Source", None).await;
        create_project_page(&pool, PAGE_B, BLOCK_B, "Parent page", None).await;
        let copy = |destination: NoteMovePage| {
            let pool = pool.clone();
            async move {
                writes::duplicate_page(
                    &pool,
                    PAGE_A,
                    NoteDuplicatePage {
                        title: None,
                        destination: Some(destination),
                    },
                )
                .await
                .map(|copy| serde_json::to_value(copy).unwrap())
            }
        };

        let nested = copy(NoteMovePage {
            parent: page_parent(PAGE_B),
            folder_id: None,
        })
        .await
        .unwrap();
        let nested_id = nested["page"]["id"].as_str().unwrap().to_string();
        assert_ne!(nested_id, PAGE_A);
        assert_eq!(nested["page"]["parent"]["page_id"], PAGE_B);
        assert_ne!(nested["blocks"]["results"][0]["id"], BLOCK_A);
        let parent_blocks = serde_json::to_value(
            reads::block_children(&pool, PAGE_B, None, Some(10))
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(parent_blocks["results"][1]["id"], nested_id.as_str());
        assert_eq!(parent_blocks["results"][1]["type"], "child_page");

        let filed = copy(NoteMovePage {
            parent: workspace_parent(),
            folder_id: Some(FOLDER_A.to_string()),
        })
        .await
        .unwrap();
        assert_eq!(filed["page"]["parent"]["type"], "workspace");
        assert_eq!(filed["page"]["folder_id"], FOLDER_A);

        let other_project = copy(NoteMovePage {
            parent: workspace_parent(),
            folder_id: Some(FOLDER_B.to_string()),
        })
        .await
        .unwrap();
        let other_id = other_project["page"]["id"].as_str().unwrap();
        assert_eq!(
            reads::page_project_id(&pool, other_id)
                .await
                .unwrap()
                .as_deref(),
            Some(PROJECT_B)
        );

        let original =
            serde_json::to_value(reads::load_page(&pool, PAGE_A).await.unwrap()).unwrap();
        assert_eq!(original["page"]["parent"]["type"], "workspace");
        assert!(original["page"]["folder_id"].is_null());
        assert_eq!(
            reads::page_project_id(&pool, PAGE_A)
                .await
                .unwrap()
                .as_deref(),
            Some(PROJECT_A)
        );

        let under_itself = copy(NoteMovePage {
            parent: page_parent(PAGE_A),
            folder_id: None,
        })
        .await;
        assert!(under_itself.is_err());
    });
}

#[test]
fn deleting_folder_promotes_children_and_pages_without_deleting_notes() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        seed_projects(&pool).await;
        create_folder(&pool, FOLDER_A, PROJECT_A, None, "Research").await;
        create_folder(&pool, FOLDER_B, PROJECT_A, Some(FOLDER_A), "Sources").await;
        create_project_page(&pool, PAGE_A, BLOCK_A, "Folder page", Some(FOLDER_B)).await;

        assert_eq!(
            folders::delete_folder(&pool, FOLDER_B).await.unwrap(),
            FOLDER_B
        );
        let page_folder: Option<String> =
            sqlx::query_scalar("SELECT folder_id FROM notes_pages WHERE id = ?")
                .bind(PAGE_A)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(page_folder.as_deref(), Some(FOLDER_A));

        folders::delete_folder(&pool, FOLDER_A).await.unwrap();
        let page_folder: Option<String> =
            sqlx::query_scalar("SELECT folder_id FROM notes_pages WHERE id = ?")
                .bind(PAGE_A)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(page_folder, None);
        assert!(reads::load_page(&pool, PAGE_A).await.is_ok());
    });
}

#[test]
fn deleting_project_deletes_its_pages_with_everything_nested_in_them() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        seed_projects(&pool).await;
        create_folder(&pool, FOLDER_A, PROJECT_A, None, "Research").await;
        create_folder(&pool, FOLDER_B, PROJECT_B, None, "Kept").await;
        create_project_page(&pool, PAGE_A, BLOCK_A, "Folder page", Some(FOLDER_A)).await;
        writes::create_page(
            &pool,
            NotePageCreate {
                id: PAGE_C.to_string(),
                title: "Other page".to_string(),
                parent: workspace_parent(),
                folder_id: Some(FOLDER_B.to_string()),
                project_id: Some(PROJECT_B.to_string()),
                first_block_id: BLOCK_C.to_string(),
                after_block_id: None,
                properties: None,
            },
        )
        .await
        .unwrap();
        for (id, block, parent) in [(PAGE_B, BLOCK_B, PAGE_A), (PAGE_D, BLOCK_D, PAGE_C)] {
            writes::create_page(
                &pool,
                NotePageCreate {
                    id: id.to_string(),
                    title: "Nested page".to_string(),
                    parent: page_parent(parent),
                    folder_id: None,
                    project_id: None,
                    first_block_id: block.to_string(),
                    after_block_id: None,
                    properties: None,
                },
            )
            .await
            .unwrap();
        }
        comments::create_comment(
            &pool,
            NoteCommentCreate {
                id: COMMENT_A.to_string(),
                parent: Some(page_parent(PAGE_A)),
                discussion_id: None,
                anchor: None,
                rich_text: vec![rich_text("Goes with the page")],
                attachments: None,
            },
        )
        .await
        .unwrap();
        // The page moves into the deleted project and leaves its block behind in the other one.
        writes::move_page(
            &pool,
            PAGE_D,
            NoteMovePage {
                parent: workspace_parent(),
                folder_id: Some(FOLDER_A.to_string()),
            },
        )
        .await
        .unwrap();
        writes::trash_page(&pool, PAGE_D, true).await.unwrap();

        let mut doomed = [PAGE_A, PAGE_B, PAGE_D].map(str::to_string);
        doomed.sort();
        assert_eq!(
            writes::project_delete_cascade(&pool, PROJECT_A)
                .await
                .unwrap(),
            doomed
        );
        assert_eq!(
            writes::count_project_pages(&pool, PROJECT_A).await.unwrap(),
            2,
            "a trashed page is not counted"
        );

        let mut tx = pool.begin().await.unwrap();
        assert_eq!(
            writes::delete_project_pages_tx(&mut tx, PROJECT_A)
                .await
                .unwrap(),
            doomed
        );
        tx.commit().await.unwrap();

        let pages: Vec<String> = sqlx::query_scalar("SELECT id FROM notes_pages")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(pages, [PAGE_C]);
        let leftovers: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM notes_blocks WHERE page_id <> ?1 OR type = 'child_page'),
                    (SELECT COUNT(*) FROM notes_comments),
                    (SELECT COUNT(*) FROM notes_page_history_snapshots WHERE page_id <> ?1)",
        )
        .bind(PAGE_C)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(leftovers, (0, 0, 0));
        assert!(reads::load_page(&pool, PAGE_C).await.is_ok());
    });
}

async fn create_nested_page(
    pool: &SqlitePool,
    page_id: &str,
    block_id: &str,
    parent_page_id: &str,
) {
    writes::create_page(
        pool,
        NotePageCreate {
            id: page_id.to_string(),
            title: format!("Nested {page_id}"),
            parent: page_parent(parent_page_id),
            folder_id: None,
            project_id: None,
            first_block_id: block_id.to_string(),
            after_block_id: None,
            properties: None,
        },
    )
    .await
    .unwrap();
}

async fn stored_project(pool: &SqlitePool, page_id: &str) -> Option<String> {
    sqlx::query_scalar("SELECT project_id FROM notes_pages WHERE id = ?")
        .bind(page_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn loaded_project(pool: &SqlitePool, page_id: &str) -> serde_json::Value {
    serde_json::to_value(reads::load_page(pool, page_id).await.unwrap()).unwrap()["page"]
        ["project_id"]
        .clone()
}

async fn shell_page_count(pool: &SqlitePool, project_id: &str) -> i64 {
    let shell = workspace_shell::load_workspace_shell(
        pool,
        NoteWorkspaceShellRequest {
            project_id: Some(project_id.to_string()),
            expanded_page_ids: Vec::new(),
            seed_page_ids: Vec::new(),
            selected_page_id: None,
            page_cursor: None,
            folder_cursor: None,
            destination_candidates: false,
            page_query: None,
            include_navigation_index: false,
        },
    )
    .await
    .unwrap();
    serde_json::to_value(shell).unwrap()["total_page_count"]
        .as_i64()
        .unwrap()
}

#[test]
fn nested_pages_follow_their_workspace_ancestor_project_across_moves() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        seed_projects(&pool).await;
        create_project_page(&pool, PAGE_A, BLOCK_A, "Project A root", None).await;
        writes::create_page(
            &pool,
            NotePageCreate {
                id: PAGE_B.to_string(),
                title: "Project B root".to_string(),
                parent: workspace_parent(),
                folder_id: None,
                project_id: Some(PROJECT_B.to_string()),
                first_block_id: BLOCK_B.to_string(),
                after_block_id: None,
                properties: None,
            },
        )
        .await
        .unwrap();
        create_nested_page(&pool, PAGE_C, BLOCK_C, PAGE_A).await;
        create_nested_page(&pool, PAGE_D, BLOCK_D, PAGE_C).await;

        assert_eq!(stored_project(&pool, PAGE_C).await, None);
        assert_eq!(stored_project(&pool, PAGE_D).await, None);
        assert_eq!(loaded_project(&pool, PAGE_D).await, PROJECT_A);
        assert_eq!(shell_page_count(&pool, PROJECT_A).await, 3);
        assert_eq!(shell_page_count(&pool, PROJECT_B).await, 1);

        writes::move_page(
            &pool,
            PAGE_C,
            NoteMovePage {
                parent: page_parent(PAGE_B),
                folder_id: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(stored_project(&pool, PAGE_C).await, None);
        assert_eq!(stored_project(&pool, PAGE_D).await, None);
        assert_eq!(loaded_project(&pool, PAGE_C).await, PROJECT_B);
        assert_eq!(loaded_project(&pool, PAGE_D).await, PROJECT_B);
        assert_eq!(shell_page_count(&pool, PROJECT_A).await, 1);
        assert_eq!(shell_page_count(&pool, PROJECT_B).await, 3);

        writes::move_page(
            &pool,
            PAGE_C,
            NoteMovePage {
                parent: workspace_parent(),
                folder_id: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            stored_project(&pool, PAGE_C).await.as_deref(),
            Some(PROJECT_B)
        );
        assert_eq!(stored_project(&pool, PAGE_D).await, None);
        assert_eq!(loaded_project(&pool, PAGE_D).await, PROJECT_B);

        writes::move_page(
            &pool,
            PAGE_C,
            NoteMovePage {
                parent: page_parent(PAGE_A),
                folder_id: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(stored_project(&pool, PAGE_C).await, None);
        assert_eq!(loaded_project(&pool, PAGE_D).await, PROJECT_A);
    });
}

#[test]
fn page_templates_place_workspace_pages_in_a_project_and_subpages_under_it() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        seed_projects(&pool).await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        create_nested_page(&pool, PAGE_B, BLOCK_B, PAGE_A).await;
        templates::create_page_template_from_page(
            &pool,
            NotePageTemplateCreateFromPage {
                id: TEMPLATE_A.to_string(),
                source_page_id: PAGE_A.to_string(),
                name: "Review".to_string(),
            },
        )
        .await
        .unwrap();

        let applied = templates::apply_page_template(
            &pool,
            TEMPLATE_A,
            NotePageTemplateApply {
                parent: workspace_parent(),
                title: None,
                project_id: Some(PROJECT_A.to_string()),
            },
        )
        .await
        .unwrap();
        let applied = serde_json::to_value(applied).unwrap();
        let applied_id = applied["page"]["id"].as_str().unwrap().to_string();
        assert_eq!(applied["page"]["project_id"], PROJECT_A);
        assert_eq!(
            stored_project(&pool, &applied_id).await.as_deref(),
            Some(PROJECT_A)
        );
        let subpages: Vec<(String, Option<String>)> =
            sqlx::query_as("SELECT id, project_id FROM notes_pages WHERE parent_page_id = ?")
                .bind(&applied_id)
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(subpages.len(), 1);
        assert_eq!(subpages[0].1, None);
        assert_eq!(loaded_project(&pool, &subpages[0].0).await, PROJECT_A);
        assert_eq!(shell_page_count(&pool, PROJECT_A).await, 2);

        let rejected = templates::apply_page_template(
            &pool,
            TEMPLATE_A,
            NotePageTemplateApply {
                parent: page_parent(&applied_id),
                title: None,
                project_id: Some(PROJECT_B.to_string()),
            },
        )
        .await;
        assert!(rejected.is_err());
        let nested = templates::apply_page_template(
            &pool,
            TEMPLATE_A,
            NotePageTemplateApply {
                parent: page_parent(&applied_id),
                title: None,
                project_id: None,
            },
        )
        .await
        .unwrap();
        let nested = serde_json::to_value(nested).unwrap();
        assert_eq!(nested["page"]["project_id"], PROJECT_A);
        assert_eq!(
            stored_project(&pool, nested["page"]["id"].as_str().unwrap()).await,
            None
        );
    });
}
