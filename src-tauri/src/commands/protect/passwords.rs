//! Only these copy operations can rewrite an encrypted input. A document
//! unlocked for viewing still requires a separate owner authorization here.
use std::collections::BTreeMap;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::encryption::{decrypt_object, encrypt_object, PasswordAlgorithm};
use lopdf::{
    dictionary, Document, EncryptionState, EncryptionVersion, LoadOptions, Object, Permissions,
    StringFormat,
};

use super::{
    check_copy_destination, visit_pdf_objects, PasswordProtectionOptions, SecurityOperationResult,
};
use crate::commands::file::{get_open_document, PendingOutput};
use crate::commands::output_safety::guard_outputs;
use crate::commands::pdf_write::{
    has_pdf_encryption, read_open_pdf_bytes, reject_pending_redactions,
};
use crate::commands::policy::{enforce_path_allowed, enforce_resolved_path_allowed};
use crate::pdf_engine::{metadata::is_protected, renderer::document_id_from_file, PdfEngine};
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

pub(super) enum Action<'a> {
    Protect(&'a PasswordProtectionOptions),
    Change(Option<&'a str>, &'a PasswordProtectionOptions),
    Remove(Option<&'a str>),
}

fn unsupported() -> AppError {
    AppError::InvalidInput("This PDF cannot be processed safely. Changing or removing passwords requires a standard AES-256 revision 6 PDF with verifiable owner access.".into())
}

fn invalid_password() -> AppError {
    AppError::InvalidInput("Use distinct, non-blank passwords of at most 127 UTF-8 bytes without control characters or characters that require normalization.".into())
}

fn owner_required() -> AppError {
    AppError::Unauthorized("Could not verify the current owner password.".into())
}

fn changed_source() -> AppError {
    AppError::FileSystem(
        "The source PDF changed on disk or was removed. Reopen it before continuing.".into(),
    )
}

pub(super) fn write_copy(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
    action: Action<'_>,
    output_path: String,
) -> AppResult<SecurityOperationResult> {
    let output = PathBuf::from(&output_path);
    let guard = guard_outputs(Some(state), std::slice::from_ref(&output), &[])?;
    let target = guard.output(0);
    for path in [output.as_path(), target] {
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
        {
            return Err(AppError::InvalidInput(
                "Choose a separate .pdf file.".into(),
            ));
        }
    }
    let handle = get_open_document(state, doc_id)?;
    let source = Path::new(&handle.path);
    let check_paths = || {
        check_copy_destination(source, target)?;
        enforce_path_allowed(&state.app_data_dir, &handle.path, "PDF source")?;
        enforce_resolved_path_allowed(&state.app_data_dir, target, "PDF copy")
    };
    check_paths()?;
    let pending = PendingOutput::capture(target)?;
    let bytes = read_open_pdf_bytes(&handle).map_err(|_| changed_source())?;
    let (mut document, options) = match action {
        Action::Protect(options) => {
            let document = Document::load_mem(&bytes).map_err(|_| unsupported())?;
            let plain = handle.with_document(|doc| Ok(!is_protected(doc)))?;
            if !plain || has_pdf_encryption(&document) || document.trailer.has(b"Encrypt") {
                return Err(AppError::InvalidInput(
                    "This PDF is already protected or its protection cannot be verified.".into(),
                ));
            }
            (document, Some(options))
        }
        Action::Change(owner, options) => (unlock_as_owner(&bytes, owner)?, Some(options)),
        Action::Remove(owner) => (unlock_as_owner(&bytes, owner)?, None),
    };
    drop(bytes);

    let page_count = handle.page_count()?;
    if page_count == 0 || document.page_iter().count() != page_count as usize {
        return Err(unsupported());
    }
    reject_pending_redactions(state, &handle, Some(&document))?;
    prepare_copy(&mut document)?;
    if let Some(options) = options {
        protect(&mut document, options)?;
    }

    // Encrypt entirely in memory. The staging file contains only the requested
    // output, and a failed verification leaves the previous destination intact.
    pending.write(|stage| {
        document
            .save(stage)
            .map_err(|_| AppError::FileSystem("Could not save the PDF copy.".into()))?;
        drop(document);
        verify_copy(&state.engine, stage, page_count, options)?;
        if document_id_from_file(source).ok() != Some(handle.content_id)
            || get_open_document(state, doc_id)?.content_id != handle.content_id
        {
            return Err(changed_source());
        }
        check_paths()?;
        reject_pending_redactions(state, &handle, None)
    })?;
    Ok(SecurityOperationResult {
        output_path,
        supported: true,
    })
}

fn verify_copy(
    engine: &PdfEngine,
    stage: &Path,
    pages: u32,
    options: Option<&PasswordProtectionOptions>,
) -> AppResult<()> {
    let failed = || {
        AppError::PdfEngine(
            "Could not verify the PDF copy. The destination was left unchanged.".into(),
        )
    };
    let path = stage.to_str().ok_or_else(failed)?;
    let verify = |password| {
        let handle = engine.open_document(path, password).map_err(|_| failed())?;
        if handle.page_count()? != pages
            || handle.with_document(|doc| Ok(is_protected(doc)))? != password.is_some()
        {
            return Err(failed());
        }
        Ok(())
    };
    if let Some(options) = options {
        if engine.open_document(path, None).is_ok() {
            return Err(failed());
        }
        verify(options.user_password.as_deref())?;
        verify(options.owner_password.as_deref())
    } else {
        verify(None)
    }
}

fn password(value: Option<&str>) -> AppResult<&str> {
    value
        .filter(|s| !s.trim().is_empty() && s.len() <= 127 && !s.chars().any(char::is_control))
        .ok_or_else(invalid_password)
}

fn permissions(options: &PasswordProtectionOptions) -> Permissions {
    let mut flags = Permissions::COPYABLE_FOR_ACCESSIBILITY;
    if options.allow_printing {
        flags |= Permissions::PRINTABLE | Permissions::PRINTABLE_IN_HIGH_QUALITY;
    }
    if options.allow_copying {
        flags |= Permissions::COPYABLE;
    }
    if options.allow_modification {
        flags |= Permissions::MODIFIABLE
            | Permissions::ANNOTABLE
            | Permissions::FILLABLE
            | Permissions::ASSEMBLABLE;
    }
    flags
}

fn protect(document: &mut Document, options: &PasswordProtectionOptions) -> AppResult<()> {
    let user = password(options.user_password.as_deref())?;
    let owner = password(options.owner_password.as_deref())?;
    if user == owner {
        return Err(invalid_password());
    }
    let mut key = [0; 32];
    getrandom::fill(&mut key)
        .map_err(|_| AppError::PdfEngine("System randomness is unavailable.".into()))?;
    let filter: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
    let state = EncryptionState::try_from(EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), filter)]),
        file_encryption_key: &key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: owner,
        user_password: user,
        permissions: permissions(options),
    })
    .map_err(|_| invalid_password())?;
    document.version = "2.0".into();
    stream_dictionaries(document, &state, true)?;
    document.encrypt(&state).map_err(|_| unsupported())?;

    // Declare the key size in both units. Some readers assume a legacy
    // length if the encryption dictionary or crypt filter omits it.
    let encryption_id = document
        .trailer
        .get(b"Encrypt")
        .and_then(Object::as_reference)
        .map_err(|_| unsupported())?;
    let encryption = document
        .get_dictionary_mut(encryption_id)
        .map_err(|_| unsupported())?;
    encryption.set("Length", 256);
    let standard = encryption
        .get_mut(b"CF")
        .and_then(Object::as_dict_mut)
        .and_then(|filters| filters.get_mut(b"StdCF"))
        .and_then(Object::as_dict_mut)
        .map_err(|_| unsupported())?;
    standard.set("Length", 32);
    standard.set("AuthEvent", "DocOpen");

    // lopdf applies SASLprep before encryption. Reject input that would be
    // changed or collapsed instead of silently assigning a different password.
    let algorithm = PasswordAlgorithm::try_from(&*document).map_err(|_| unsupported())?;
    for value in [user, owner] {
        if algorithm
            .sanitize_password(value)
            .map_err(|_| invalid_password())?
            != value.as_bytes()
        {
            return Err(invalid_password());
        }
    }
    document
        .authenticate_raw_user_password(user)
        .map_err(|_| unsupported())?;
    document
        .authenticate_raw_owner_password(owner)
        .map_err(|_| unsupported())?;
    Ok(())
}

fn unlock_as_owner(bytes: &[u8], owner: Option<&str>) -> AppResult<Document> {
    let document = Document::load_mem(bytes).map_err(|_| unsupported())?;
    // When lopdf already decrypted using an empty user password, the original
    // owner data is no longer available for an independent owner check.
    let encrypted = document.get_encrypted().map_err(|_| unsupported())?;
    let filters = document.get_crypt_filters();
    let aes = |key| {
        encrypted
            .get(key)
            .and_then(Object::as_name)
            .is_ok_and(|name| filters.get(name).is_some_and(|f| f.method() == b"AESV3"))
    };
    if encrypted.get(b"Filter").and_then(Object::as_name).ok() != Some(b"Standard")
        || encrypted.get(b"V").and_then(Object::as_i64).ok() != Some(5)
        || encrypted.get(b"R").and_then(Object::as_i64).ok() != Some(6)
        || !aes(b"StmF")
        || !aes(b"StrF")
        || (encrypted.has(b"EFF") && !aes(b"EFF"))
    {
        return Err(unsupported());
    }
    let owner = password(owner).map_err(|_| owner_required())?;
    let algorithm = PasswordAlgorithm::try_from(&document).map_err(|_| unsupported())?;
    if algorithm
        .sanitize_password(owner)
        .map_err(|_| owner_required())?
        != owner.as_bytes()
        || document.authenticate_raw_owner_password(owner).is_err()
        || document.authenticate_raw_user_password(owner).is_ok()
    {
        return Err(owner_required());
    }
    // A passwordless parse of a locked file loads just the encryption
    // dictionary. Re-read all objects from the very same verified bytes.
    let mut document = Document::load_mem_with_options(bytes, LoadOptions::with_password(owner))
        .map_err(|_| unsupported())?;
    let state = document.encryption_state.take().ok_or_else(unsupported)?;
    stream_dictionaries(&mut document, &state, false)?;
    Ok(document)
}

// lopdf processes stream payloads but not strings within their dictionaries.
// Use its own string encryption for those entries as well, including nested
// strings. Cross-reference streams are never encrypted and are regenerated.
fn stream_dictionaries(
    document: &mut Document,
    state: &EncryptionState,
    encrypt: bool,
) -> AppResult<()> {
    for (&id, object) in &mut document.objects {
        let Object::Stream(stream) = object else {
            continue;
        };
        if stream.dict.has_type(b"XRef")
            || (!state.encrypt_metadata() && stream.dict.has_type(b"Metadata"))
        {
            continue;
        }
        let mut dictionary = Object::Dictionary(mem::take(&mut stream.dict));
        if encrypt {
            encrypt_object(state, id, &mut dictionary)
        } else {
            decrypt_object(state, id, &mut dictionary)
        }
        .map_err(|_| unsupported())?;
        stream.dict = dictionary
            .as_dict_mut()
            .map(mem::take)
            .map_err(|_| unsupported())?;
    }
    Ok(())
}

fn prepare_copy(document: &mut Document) -> AppResult<()> {
    // A trailer is always visible. Keep document information indirect and
    // generate a fresh file ID instead of carrying arbitrary trailer strings.
    let root = document
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|_| unsupported())?;
    let id = Object::String(
        uuid::Uuid::new_v4().as_bytes().to_vec(),
        StringFormat::Hexadecimal,
    );
    let mut trailer = dictionary! {"Root" => root, "ID" => vec![id.clone(), id]};
    if let Ok(info) = document.trailer.get(b"Info") {
        let id = info.as_reference().map_err(|_| unsupported())?;
        trailer.set("Info", id);
    }
    document.trailer = trailer;

    // Reject incomplete parses and unsupported streams. Only carry objects
    // reachable from the new trailer into the rewritten file.
    let roots = document.trailer.iter().map(|(_, object)| object);
    let reachable = visit_pdf_objects(document, roots, |object| {
        match object {
            Object::Reference(id) if !document.objects.contains_key(id) => {
                return Err(unsupported())
            }
            Object::Stream(stream) => {
                if stream.dict.has(b"F")
                    || stream.dict.has_type(b"XRef")
                    || stream.dict.has_type(b"ObjStm")
                {
                    return Err(unsupported());
                }
                if stream.dict.has(b"Filter")
                    && stream
                        .filters()
                        .map_err(|_| unsupported())?
                        .contains(&b"Crypt".as_slice())
                {
                    return Err(unsupported());
                }
            }
            Object::Dictionary(dictionary)
                if dictionary.has(b"ByteRange")
                    || dictionary.has_type(b"Sig")
                    || dictionary.has_type(b"DocTimeStamp") =>
            {
                return Err(AppError::InvalidInput(
                    "Rewriting a digitally signed PDF would invalidate its signatures.".into(),
                ));
            }
            _ => {}
        }
        Ok(())
    })?;
    document.objects.retain(|id, _| reachable.contains(id));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{Dictionary, Stream};

    fn new_options() -> PasswordProtectionOptions {
        PasswordProtectionOptions {
            user_password: Some(uuid::Uuid::new_v4().simple().to_string()),
            owner_password: Some(uuid::Uuid::new_v4().simple().to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn rejects_blank_identical_truncated_and_normalized_values() {
        let options = new_options();
        let owner = options.owner_password.as_deref().unwrap();
        for user in [
            None,
            Some(" ".into()),
            Some(owner.to_owned()),
            Some(format!("{owner}\0")),
            Some("Ö".repeat(64)),
            Some(format!("{owner}\u{00ad}")),
        ] {
            let input = PasswordProtectionOptions {
                user_password: user,
                ..options.clone()
            };
            let error = protect(&mut Document::new(), &input).unwrap_err();
            assert!(matches!(error, AppError::InvalidInput(_)));
            assert!(!error.to_string().contains(owner));
        }
        assert!(password(Some(&"a".repeat(127))).is_ok());
    }

    #[test]
    fn owner_required_and_stream_dictionary_strings_round_trip() {
        let options = new_options();
        let mut document = Document::new();
        let root = document.add_object(dictionary! { "Type" => "Catalog" });
        document.trailer.set("Root", root);
        document
            .trailer
            .set("Extra", Object::string_literal("fixture trailer"));
        let stream = document.add_object(Stream::new(
            dictionary! { "Details" => dictionary! { "Value" => Object::string_literal("fixture annotation") }},
            b"fixture content".to_vec(),
        ));
        document
            .get_dictionary_mut(root)
            .unwrap()
            .set("Metadata", stream);
        prepare_copy(&mut document).unwrap();
        protect(&mut document, &options).unwrap();
        let mut bytes = vec![];
        document.save_to(&mut bytes).unwrap();
        assert!(!bytes.windows(7).any(|s| s == b"fixture"));
        assert!(matches!(
            unlock_as_owner(&bytes, options.user_password.as_deref()),
            Err(AppError::Unauthorized(_))
        ));
        let parsed = unlock_as_owner(&bytes, options.owner_password.as_deref()).unwrap();
        let content = parsed.get_object(stream).unwrap().as_stream().unwrap();
        assert_eq!(content.content, b"fixture content");
        let details = content.dict.get(b"Details").unwrap().as_dict().unwrap();
        assert_eq!(
            details.get(b"Value").unwrap().as_str().unwrap(),
            b"fixture annotation"
        );
    }

    #[test]
    fn fresh_file_keys_for_identical_inputs_and_passwords() {
        let options = new_options();
        let encrypt = || {
            let mut document = Document::new();
            protect(&mut document, &options).unwrap();
            EncryptionState::decode(&document, options.user_password.as_ref().unwrap()).unwrap()
        };
        let first = encrypt();
        let second = encrypt();
        assert_eq!(first.revision(), 6);
        assert!(first.encrypt_metadata());
        assert_eq!(first.file_encryption_key().len(), 32);
        assert!(first.file_encryption_key() != second.file_encryption_key());
        assert_eq!(
            first.permissions() & Permissions::all(),
            Permissions::COPYABLE_FOR_ACCESSIBILITY
        );
    }

    #[test]
    fn rejects_signed_pdfs_and_explicit_stream_crypt_filters() {
        for object in [
            Object::Reference((99, 0)),
            Object::Dictionary(dictionary! { "Type" => "Sig" }),
            Object::Stream(Stream::new(dictionary! { "Filter" => "Crypt" }, vec![])),
            Object::Stream(Stream::new(
                dictionary! { "F" => Object::string_literal("source.bin") },
                vec![],
            )),
        ] {
            let mut document = Document::new();
            let root = document.add_object(Dictionary::new());
            document.trailer.set("Root", root);
            let related = document.add_object(object);
            document
                .get_dictionary_mut(root)
                .unwrap()
                .set("Related", related);
            assert!(prepare_copy(&mut document).is_err());
        }
    }
}
