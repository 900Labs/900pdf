use super::*;
use lopdf::Permissions;
use protect::{PasswordProtectionOptions, SecurityOperationResult};

const TEXT: [&str; 2] = ["Printed invoice", "Second sheet"];

// The independent Poppler reader generates the same synthetic labels.
pub(super) fn options(revision: u8) -> PasswordProtectionOptions {
    PasswordProtectionOptions {
        user_password: Some(format!("reader fixture {revision}")),
        owner_password: Some(format!("owner fixture {revision}")),
        allow_printing: revision == 1,
        allow_copying: revision == 2,
        allow_modification: revision == 3,
    }
}

fn check_copy(result: AppResult<SecurityOperationResult>, path: &Path) {
    let written = result
        .unwrap_or_else(|error| panic!("Failed to write {:?}: {error}", path.file_name().unwrap()));
    assert!(written.supported);
    assert_eq!(written.output_path, path_string(path));
    assert!(path.is_file());
}

fn check_permissions(path: &Path, revision: u8) {
    let pdf = LopdfDocument::load(path).unwrap();
    let encryption = pdf.get_encrypted().unwrap();
    let number = |name| encryption.get(name).unwrap().as_i64().unwrap();
    assert_eq!(number(b"R"), 6);
    assert_eq!(number(b"V"), 5);
    // Poppler can identify the cipher yet render blank pages if lengths are omitted.
    assert_eq!(number(b"Length"), 256);
    let crypt = encryption.get(b"CF").unwrap().as_dict().unwrap();
    let filters = pdf.get_crypt_filters();
    for field in [b"StmF", b"StrF"] {
        let name = encryption.get(field).unwrap().as_name().unwrap();
        assert_eq!(filters[name].method(), b"AESV3");
        let settings = crypt.get(name).unwrap().as_dict().unwrap();
        assert_eq!(settings.get(b"Length").unwrap().as_i64().unwrap(), 32);
    }
    let allowed = match revision {
        1 => Permissions::PRINTABLE | Permissions::PRINTABLE_IN_HIGH_QUALITY,
        2 => Permissions::COPYABLE,
        3 => {
            Permissions::MODIFIABLE
                | Permissions::FILLABLE
                | Permissions::ANNOTABLE
                | Permissions::ASSEMBLABLE
        }
        _ => unreachable!(),
    };
    assert_eq!(
        Permissions::from_bits_truncate(number(b"P") as u64),
        allowed | Permissions::COPYABLE_FOR_ACCESSIBILITY
    );
    let owner = options(revision).owner_password.unwrap();
    pdf.authenticate_owner_password(&owner).unwrap();
    let complete =
        LopdfDocument::load_with_options(path, lopdf::LoadOptions::with_password(owner.as_str()))
            .unwrap();
    assert_eq!(complete.page_iter().count(), TEXT.len());
}

fn check_text(state: tauri::State<'_, AppState>, id: &str) {
    for (index, line) in TEXT.iter().enumerate() {
        let text = search::extract_page_text(state.clone(), id.into(), index as u32).unwrap();
        assert_eq!(text.trim(), *line);
    }
}

pub(super) fn run(state: tauri::State<'_, AppState>, dir: &Path) {
    let source = dir.join("password-source.pdf");
    let kept = dir.join("password-existing.pdf");
    let alias = dir.join("password-alias.pdf");
    let copy = |revision| dir.join(format!("password-copy-{revision}.pdf"));
    let plain = dir.join("password-removed.pdf");
    write_text_pdf(&source, &TEXT);
    write_text_pdf(&kept, &["Existing destination"]);
    let original = fs::read(&source).unwrap();
    let sentinel = fs::read(&kept).unwrap();
    let open = |path: &Path, password| file::open_file(state.clone(), path_string(path), password);
    let source_tab = open(&source, None).unwrap();
    let protect = |options, path: &Path| {
        protect::password_protect_pdf(
            state.clone(),
            source_tab.doc_id.clone(),
            options,
            path_string(path),
        )
    };
    fs::hard_link(&source, &alias).unwrap();
    assert!(protect(options(1), &source).is_err());
    assert!(protect(options(1), &alias).is_err());
    assert!(same_file::is_same_file(&source, &alias).unwrap());

    for invalid in [
        PasswordProtectionOptions::default(),
        PasswordProtectionOptions {
            user_password: Some(String::new()),
            ..options(1)
        },
        PasswordProtectionOptions {
            owner_password: Some(String::new()),
            ..options(1)
        },
        PasswordProtectionOptions {
            owner_password: options(1).user_password,
            ..options(1)
        },
    ] {
        assert!(protect(invalid, &kept).is_err());
    }
    assert_eq!(fs::read(&kept).unwrap(), sentinel);
    fs::write(copy(1), &sentinel).unwrap();
    check_copy(protect(options(1), &copy(1)), &copy(1));
    for revision in 1..=3 {
        let path = copy(revision);
        let before = fs::read(&path).unwrap();
        check_permissions(&path, revision);
        let current = options(revision);
        let previous = options(revision - 1);
        for invalid in [
            None,
            previous.user_password,
            previous.owner_password.clone(),
        ] {
            assert!(open(&path, invalid).is_err());
        }
        let owner = open(&path, current.owner_password.clone()).unwrap();
        assert!(owner.is_encrypted);
        check_text(state.clone(), &owner.doc_id);
        file::close_document(state.clone(), owner.doc_id).unwrap();

        let reader = open(&path, current.user_password.clone()).unwrap();
        assert!(reader.is_encrypted);
        check_text(state.clone(), &reader.doc_id);
        let saved = dir.join(format!("password-saved-{revision}.pdf"));
        file::save_file(state.clone(), reader.doc_id.clone(), path_string(&saved)).unwrap();
        assert!(
            fs::read(&saved).unwrap() == before,
            "Save As rewrote an encrypted input"
        );
        let change = |password, output: &Path| {
            protect::change_pdf_password(
                state.clone(),
                reader.doc_id.clone(),
                password,
                options(revision + 1),
                path_string(output),
            )
        };
        let remove = |password, output: &Path| {
            protect::remove_pdf_password(
                state.clone(),
                reader.doc_id.clone(),
                password,
                path_string(output),
            )
        };
        for invalid in [current.user_password, previous.owner_password] {
            assert!(matches!(
                change(invalid.clone(), &kept),
                Err(AppError::Unauthorized(_))
            ));
            assert!(matches!(
                remove(invalid, &kept),
                Err(AppError::Unauthorized(_))
            ));
        }
        assert!(change(None, &plain).is_err());
        assert!(remove(None, &plain).is_err());
        assert!(!plain.exists());
        assert!(protect::change_pdf_password(
            state.clone(),
            reader.doc_id.clone(),
            current.owner_password.clone(),
            PasswordProtectionOptions::default(),
            path_string(&kept),
        )
        .is_err());
        assert!(protect::password_protect_pdf(
            state.clone(),
            reader.doc_id.clone(),
            options(1),
            path_string(&kept)
        )
        .is_err());
        assert!(edit::rotate_pages(
            state.clone(),
            reader.doc_id.clone(),
            vec![0],
            90,
            path_string(&kept)
        )
        .is_err());
        let link = dir.join(format!("password-link-{revision}.pdf"));
        fs::hard_link(&path, &link).unwrap();
        for output in [&link, &source] {
            assert!(change(current.owner_password.clone(), output).is_err());
            assert!(remove(current.owner_password.clone(), output).is_err());
        }
        assert!(same_file::is_same_file(&path, &link).unwrap());
        assert_eq!(fs::read(&kept).unwrap(), sentinel);
        if revision < 3 {
            let next = copy(revision + 1);
            check_copy(change(current.owner_password, &next), &next);
        } else {
            check_copy(remove(current.owner_password.clone(), &plain), &plain);
            mark_redaction(state.clone(), reader.doc_id.clone());
            assert!(change(current.owner_password.clone(), &kept)
                .unwrap_err()
                .to_string()
                .contains("redaction"));
            assert!(remove(current.owner_password, &kept)
                .unwrap_err()
                .to_string()
                .contains("redaction"));
            assert!(
                file::save_file(state.clone(), reader.doc_id.clone(), path_string(&kept)).is_err()
            );
        }
        assert!(
            fs::read(&path).unwrap() == before,
            "Changed encrypted source"
        );
        file::close_document(state.clone(), reader.doc_id).unwrap();
    }
    let restored = open(&plain, None).unwrap();
    assert!(!restored.is_encrypted);
    check_text(state.clone(), &restored.doc_id);
    file::close_document(state.clone(), restored.doc_id).unwrap();
    assert_eq!(fs::read(&source).unwrap(), original);

    mark_redaction(state.clone(), source_tab.doc_id.clone());
    assert!(protect(options(1), &kept)
        .unwrap_err()
        .to_string()
        .contains("redaction"));
    file::close_document(state.clone(), source_tab.doc_id).unwrap();

    check_stale_revisions(state, dir, &kept, &sentinel);
}

fn mark_redaction(state: tauri::State<'_, AppState>, id: String) {
    annotate::create_annotation(
        state,
        id,
        AnnotationInput {
            page_index: 0,
            annotation_type: AnnotationType::Redaction,
            color: None,
            bounds: AnnotationBounds {
                x: 70.,
                y: 715.,
                width: 110.,
                height: 25.,
            },
            content: None,
            status: None,
            stroke: None,
        },
    )
    .unwrap();
}

fn check_stale_revisions(
    state: tauri::State<'_, AppState>,
    dir: &Path,
    kept: &Path,
    sentinel: &[u8],
) {
    let open = |path: &Path, password| file::open_file(state.clone(), path_string(path), password);
    let stale = dir.join("password-stale.pdf");
    let updated = dir.join("password-newer.pdf");
    write_text_pdf(&stale, &["Original revision"]);
    let old = open(&stale, None).unwrap();
    write_text_pdf(&updated, &["New revision"]);
    fs::rename(&updated, &stale).unwrap();
    let error = protect::password_protect_pdf(
        state.clone(),
        old.doc_id.clone(),
        options(1),
        path_string(kept),
    )
    .unwrap_err();
    assert!(error.to_string().contains("changed on disk"));
    file::close_document(state.clone(), old.doc_id).unwrap();

    fs::copy(dir.join("password-copy-1.pdf"), &stale).unwrap();
    let old = open(&stale, options(1).user_password).unwrap();
    fs::copy(dir.join("password-copy-2.pdf"), &updated).unwrap();
    fs::rename(updated, &stale).unwrap();
    let error = file::save_file(state.clone(), old.doc_id.clone(), path_string(kept)).unwrap_err();
    assert!(error.to_string().contains("changed on disk"));
    for result in [
        protect::remove_pdf_password(
            state.clone(),
            old.doc_id.clone(),
            options(1).owner_password,
            path_string(kept),
        ),
        protect::change_pdf_password(
            state.clone(),
            old.doc_id.clone(),
            options(1).owner_password,
            options(3),
            path_string(kept),
        ),
    ] {
        assert!(result.unwrap_err().to_string().contains("changed on disk"));
    }
    assert_eq!(fs::read(kept).unwrap(), sentinel);
    assert!(fs::read(&stale).unwrap() == fs::read(dir.join("password-copy-2.pdf")).unwrap());
    file::close_document(state, old.doc_id).unwrap();
}
