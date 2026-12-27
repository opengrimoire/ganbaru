use super::*;
use crate::project_commands::{create_project, update_project};
use crate::structure_commands::{create_group, update_group};
use crate::validation::{validate_group_create, validate_project_create};
use ganbaru_sync::domains::projects::{IMAGE_MAX_ZOOM, IMAGE_UNIT};
use std::fs;

const IMAGE: &str =
    "project-icons/cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc.png";
const MISSING: &str =
    "project-icons/dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd.png";

fn vault_with_image(name: &str) -> std::path::PathBuf {
    let vault_root =
        std::env::temp_dir().join(format!("ganbaru-projects-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&vault_root);
    fs::create_dir_all(vault_root.join("assets/project-icons")).unwrap();
    fs::write(vault_root.join("assets").join(IMAGE), [7_u8; 12]).unwrap();
    vault_root
}

fn shown(path: &str) -> ProjectImage {
    ProjectImage {
        path: Some(path.to_string()),
        center_x: 2_500,
        center_y: 7_500,
        zoom: 20_000,
        enabled: false,
    }
}

fn group_create(image: ProjectImage, icon: ProjectPictureIcon) -> ProjectGroupCreate {
    ProjectGroupCreate {
        id: "group-image".to_string(),
        name: "Work".to_string(),
        color: Some(4),
        image,
        icon,
        placement: crate::order::OrderPlacement::End,
    }
}

fn group_update(image: ProjectImage) -> ProjectGroupUpdate {
    ProjectGroupUpdate {
        id: "group-image".to_string(),
        name: "Work".to_string(),
        color: Some(4),
        image,
        icon: no_icon(),
        placement: None,
        collapsed: false,
    }
}

/// The stored image columns of a row, in column order.
type StoredImage = (Option<String>, Option<i64>, i64, i64, i64, i64);

async fn stored_image(pool: &SqlitePool, table: &str, id: &str) -> StoredImage {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT image_path, image_byte_size, image_center_x, image_center_y, image_zoom, image_enabled
         FROM {table} WHERE id = ?"
    )))
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[test]
fn a_group_image_is_stored_with_its_size_and_crop_and_can_be_removed() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        let vault_root = vault_with_image("group-image");
        create_group(
            &pool,
            &vault_root,
            group_create(ProjectImage::default(), ProjectPictureIcon::default()),
        )
        .await
        .unwrap();
        let none = (None, None, 5_000, 5_000, 10_000, 1);
        assert_eq!(
            stored_image(&pool, "project_groups", "group-image").await,
            none
        );

        let mutation = update_group(&pool, &vault_root, group_update(shown(IMAGE)))
            .await
            .unwrap();
        assert_eq!(mutation.groups[0].image_path.as_deref(), Some(IMAGE));
        assert_eq!(mutation.groups[0].image_zoom, 20_000);
        assert_eq!(
            stored_image(&pool, "project_groups", "group-image").await,
            (Some(IMAGE.to_string()), Some(12), 2_500, 7_500, 20_000, 0)
        );

        update_group(&pool, &vault_root, group_update(no_image()))
            .await
            .unwrap();
        assert_eq!(
            stored_image(&pool, "project_groups", "group-image").await,
            none
        );
        fs::remove_dir_all(&vault_root).unwrap();
    });
}

#[test]
fn a_project_stays_editable_while_its_own_image_file_is_absent() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        let vault_root = vault_with_image("project-image");
        create_project(
            &pool,
            &vault_root,
            project_working_folders::project_create("project-image"),
        )
        .await
        .unwrap();
        let update = |name: &str, image: ProjectImage| ProjectUpdate {
            id: "project-image".to_string(),
            name: name.to_string(),
            group_id: None,
            image,
            music_assignments: None,
            music_assignments_updated_at: None,
            ..project_lifecycle::valid_project_update()
        };
        update_project(&pool, &vault_root, update("Launch", shown(IMAGE)))
            .await
            .unwrap();
        fs::remove_file(vault_root.join("assets").join(IMAGE)).unwrap();

        update_project(&pool, &vault_root, update("Renamed", shown(IMAGE)))
            .await
            .unwrap();
        assert_eq!(
            stored_image(&pool, "projects", "project-image").await.1,
            Some(12)
        );
        assert!(
            update_project(&pool, &vault_root, update("Renamed", shown(MISSING)))
                .await
                .is_err(),
            "a new image needs its file"
        );
        fs::remove_dir_all(&vault_root).unwrap();
    });
}

#[test]
fn an_image_outside_its_bounds_is_refused() {
    let refused = [
        ProjectImage {
            path: Some("project-icons/../escape.png".to_string()),
            ..no_image()
        },
        ProjectImage {
            path: Some(format!("asset:{IMAGE}")),
            ..no_image()
        },
        ProjectImage {
            center_x: -1,
            ..no_image()
        },
        ProjectImage {
            center_y: IMAGE_UNIT + 1,
            ..no_image()
        },
        ProjectImage {
            zoom: IMAGE_UNIT - 1,
            ..no_image()
        },
        ProjectImage {
            zoom: IMAGE_MAX_ZOOM + 1,
            ..no_image()
        },
    ];
    for image in refused {
        assert!(validate_group_update(&group_update(image)).is_err());
    }
    assert!(validate_group_update(&group_update(shown(IMAGE))).is_ok());
}

fn chosen(name: &str, enabled: bool) -> ProjectPictureIcon {
    ProjectPictureIcon {
        name: Some(name.to_string()),
        enabled,
    }
}

async fn stored_icon(pool: &SqlitePool, table: &str, id: &str) -> (Option<String>, i64) {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT icon_name, icon_enabled FROM {table} WHERE id = ?"
    )))
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[test]
fn an_icon_stays_chosen_next_to_the_image_while_either_is_switched_off() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        let vault_root = vault_with_image("picture-icon");
        create_group(
            &pool,
            &vault_root,
            group_create(ProjectImage::default(), ProjectPictureIcon::default()),
        )
        .await
        .unwrap();
        let mut created = project_working_folders::project_create("project-icon");
        created.group_id = None;
        create_project(&pool, &vault_root, created).await.unwrap();
        assert_eq!(
            stored_icon(&pool, "project_groups", "group-image").await,
            (None, 0)
        );

        for enabled in [true, false] {
            let group = update_group(
                &pool,
                &vault_root,
                ProjectGroupUpdate {
                    icon: chosen("rocket", enabled),
                    ..group_update(shown(IMAGE))
                },
            )
            .await
            .unwrap();
            assert_eq!(group.groups[0].icon_name.as_deref(), Some("rocket"));
            assert_eq!(group.groups[0].icon_enabled, i64::from(enabled));
            assert_eq!(group.groups[0].image_path.as_deref(), Some(IMAGE));

            let project = update_project(
                &pool,
                &vault_root,
                ProjectUpdate {
                    id: "project-icon".to_string(),
                    group_id: None,
                    icon: chosen("book-open", enabled),
                    music_assignments: None,
                    music_assignments_updated_at: None,
                    ..project_lifecycle::valid_project_update()
                },
            )
            .await
            .unwrap();
            assert_eq!(project.projects[0].icon_name.as_deref(), Some("book-open"));
            assert_eq!(project.projects[0].icon_enabled, i64::from(enabled));
        }

        update_group(&pool, &vault_root, group_update(shown(IMAGE)))
            .await
            .unwrap();
        assert_eq!(
            stored_icon(&pool, "project_groups", "group-image").await,
            (None, 0)
        );
        fs::remove_dir_all(&vault_root).unwrap();
    });
}

#[test]
fn an_icon_name_that_is_neither_a_lucide_name_nor_an_emoji_is_refused() {
    for name in ["emoji:🎧", "emoji:1️⃣", "emoji:👩🏽‍🚀", "emoji:🇲🇽"] {
        let update = ProjectGroupUpdate {
            icon: chosen(name, true),
            ..group_update(no_image())
        };
        assert!(validate_group_update(&update).is_ok(), "{name:?}");
    }
    for name in [
        "",
        "Rocket",
        "lucide:rocket",
        "-rocket",
        "🎧",
        "emoji:",
        "emoji:7",
        "emoji:hi 🎧",
        &"a".repeat(65),
        &format!("emoji:{}", "🎧".repeat(60)),
    ] {
        let update = ProjectGroupUpdate {
            icon: chosen(name, true),
            ..group_update(no_image())
        };
        assert!(validate_group_update(&update).is_err(), "{name:?}");
    }
}

#[test]
fn a_group_and_a_project_are_created_with_their_picture() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        let vault_root = vault_with_image("created-picture");
        let group = create_group(
            &pool,
            &vault_root,
            group_create(shown(IMAGE), chosen("rocket", true)),
        )
        .await
        .unwrap();
        assert_eq!(group.groups[0].image_path.as_deref(), Some(IMAGE));
        let project = |id: &str, image: ProjectImage| ProjectCreate {
            name: id.to_string(),
            image,
            icon: chosen("emoji:🎧", true),
            ..project_working_folders::project_create(id)
        };
        create_project(&pool, &vault_root, project("project-image", shown(IMAGE)))
            .await
            .unwrap();

        let stored = (Some(IMAGE.to_string()), Some(12), 2_500, 7_500, 20_000, 0);
        assert_eq!(
            stored_image(&pool, "project_groups", "group-image").await,
            stored
        );
        assert_eq!(
            stored_image(&pool, "projects", "project-image").await,
            stored
        );
        assert_eq!(
            stored_icon(&pool, "project_groups", "group-image").await,
            (Some("rocket".to_string()), 1)
        );
        assert_eq!(
            stored_icon(&pool, "projects", "project-image").await,
            (Some("emoji:🎧".to_string()), 1)
        );

        assert!(
            create_project(
                &pool,
                &vault_root,
                project("project-missing", shown(MISSING))
            )
            .await
            .is_err(),
            "a new image needs its file"
        );
        let projects: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM projects WHERE id = ?")
            .bind("project-missing")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(projects, 0);
        fs::remove_dir_all(&vault_root).unwrap();
    });
}

#[test]
fn a_picture_that_an_update_refuses_is_refused_on_creation() {
    let escaping = || ProjectImage {
        path: Some("project-icons/../escape.png".to_string()),
        ..no_image()
    };
    assert!(validate_group_create(&group_create(escaping(), no_icon())).is_err());
    assert!(validate_group_create(&group_create(no_image(), chosen("Rocket", true))).is_err());
    let project = |image: ProjectImage, icon: ProjectPictureIcon| ProjectCreate {
        image,
        icon,
        ..project_working_folders::project_create("project-image")
    };
    assert!(validate_project_create(&project(escaping(), no_icon())).is_err());
    assert!(validate_project_create(&project(no_image(), chosen("Rocket", true))).is_err());
    assert!(validate_project_create(&project(shown(IMAGE), chosen("rocket", true))).is_ok());
}

#[test]
fn a_creation_that_names_no_picture_has_none() {
    let group: ProjectGroupCreate =
        serde_json::from_str(r#"{"id":"group","name":"Work","color":4}"#).unwrap();
    assert_eq!(group.image.path, None);
    assert_eq!(group.image.zoom, IMAGE_UNIT);
    assert_eq!(group.icon.name, None);
    assert!(validate_group_create(&group).is_ok());
}
