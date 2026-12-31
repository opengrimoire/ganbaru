use super::{
    NoteDataSourceAttach, NoteDataSourceCreate, NoteDataSourcePropertyAction,
    NoteDataSourceSchemaDto, NoteDatabaseReferenceDto, connect_notes, history_timer,
    project_history,
};
use ganbaru_notes::guarded;
use tauri::{AppHandle, Runtime};

#[tauri::command]
pub async fn notes_set_database_editing_lock<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    database_id: String,
    locked: bool,
) -> Result<project_history::NotesMutationResultDto<NoteDatabaseReferenceDto>, String> {
    let pool = connect_notes(app.clone(), db_url).await?;
    history_timer::follow(
        &app,
        guarded::databases::set_database_editing_lock(&pool, &database_id, locked).await,
    )
}

#[tauri::command]
pub async fn notes_create_data_source<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteDataSourceCreate,
) -> Result<project_history::NotesMutationResultDto<NoteDataSourceSchemaDto>, String> {
    let pool = connect_notes(app.clone(), db_url).await?;
    history_timer::follow(
        &app,
        guarded::databases::create_data_source(&pool, request).await,
    )
}

#[tauri::command]
pub async fn notes_attach_data_source<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteDataSourceAttach,
) -> Result<project_history::NotesMutationResultDto<NoteDataSourceSchemaDto>, String> {
    let pool = connect_notes(app.clone(), db_url).await?;
    history_timer::follow(
        &app,
        guarded::databases::attach_data_source(&pool, request).await,
    )
}

#[tauri::command]
pub async fn notes_apply_data_source_property_action<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    data_source_id: String,
    database_id: String,
    view_id: String,
    action: NoteDataSourcePropertyAction,
) -> Result<
    project_history::NotesMutationResultDto<
        ganbaru_notes::data_sources::property_actions::NoteDataSourcePropertyActionDto,
    >,
    String,
> {
    let pool = connect_notes(app.clone(), db_url).await?;
    history_timer::follow(
        &app,
        guarded::databases::apply_data_source_property_action(
            &pool,
            &data_source_id,
            &database_id,
            &view_id,
            action,
        )
        .await,
    )
}
