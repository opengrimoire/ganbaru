use super::*;

#[cfg(desktop)]
#[test]
fn default_location_uses_the_home_folder_when_the_system_names_no_documents_folder() {
    let documents = PathBuf::from("localized-documents");
    let home = PathBuf::from("home");

    assert_eq!(
        documents_or_home_folder(Some(documents.clone()), Some(home.clone())),
        Ok(documents)
    );
    assert_eq!(
        documents_or_home_folder(None, Some(home.clone())),
        Ok(home.join("Documents"))
    );
    assert!(documents_or_home_folder(None, None).is_err());
}
