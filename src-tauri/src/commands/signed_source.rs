//! Conservative saved-source protection, independent of CMS or Java verification.
use std::fs::{self, File};
use std::io::{Read, Seek};
use std::path::Path;

use lopdf::{xref::XrefEntry, Dictionary, Document, LoadOptions, Object, ObjectId};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::pdf_engine::{
    renderer::{content_uuid, document_id_from_bytes},
    DocumentHandle,
};
use crate::utils::error::{AppError, AppResult};

const MAX_SNAPSHOT_BYTES: u64 = 128 * 1024 * 1024;
const MAX_DECOMPRESSED_BYTES: usize = 8 * 1024 * 1024;
const MAX_OBJECTS: usize = 262_144;
const MAX_FIELDS: usize = 16_384;
const MAX_DEPTH: usize = 64;
const MAX_HISTORY_BYTES: usize = 256 * 1024 * 1024;
const MAX_EARLIER_REVISIONS: usize = 16;
const SCAN_CHUNK_BYTES: usize = 64 * 1024;
const NAME_OVERLAP_BYTES: usize = 64;
const PDF_HEADER_BYTES: usize = 1024;

pub(super) fn check_saved_source(handle: &DocumentHandle) -> AppResult<bool> {
    check_saved_path(Path::new(&handle.path), handle.content_id)
}

pub(super) fn check_saved_path(path: &Path, content_id: Uuid) -> AppResult<bool> {
    if !fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file()) {
        return Err(source_changed());
    }
    let mut file = File::open(path).map_err(|_| source_changed())?;
    let (observed, protect) = inspect_file(&mut file)?;
    let opened = same_file::Handle::from_file(file).map_err(|_| source_changed())?;
    if observed != content_id
        || !fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
        || same_file::Handle::from_path(path).ok().as_ref() != Some(&opened)
    {
        return Err(source_changed());
    }
    Ok(protect)
}

/// Returns the identity and rewrite flag from the same opened bytes. Leaves
/// the file at EOF, like the existing document identity helper.
pub(super) fn inspect_file(file: &mut File) -> AppResult<(Uuid, bool)> {
    file.rewind().map_err(|_| source_changed())?;
    let metadata = file.metadata().map_err(|_| source_changed())?;
    if !metadata.is_file() {
        return Err(source_changed());
    }
    let (observed, pdf, possible) = stream_identity_and_signals(file, metadata.len())?;
    if !pdf || !possible {
        return Ok((observed, false));
    }
    if metadata.len() > MAX_SNAPSHOT_BYTES {
        return Ok((observed, true));
    }
    file.rewind().map_err(|_| source_changed())?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_SNAPSHOT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| source_changed())?;
    if bytes.len() as u64 != metadata.len() || document_id_from_bytes(&bytes) != observed {
        return Err(source_changed());
    }
    Ok((observed, inspect_bytes(&bytes)))
}

fn stream_identity_and_signals(file: &mut File, expected: u64) -> AppResult<(Uuid, bool, bool)> {
    let mut hash = Sha256::new();
    let mut header = [0; PDF_HEADER_BYTES];
    let mut header_len = 0;
    let mut buffer = vec![0; SCAN_CHUNK_BYTES + NAME_OVERLAP_BYTES];
    let mut overlap = 0;
    let mut length = 0u64;
    let mut possible = false;
    loop {
        let count = file
            .read(&mut buffer[overlap..])
            .map_err(|_| source_changed())?;
        if count == 0 {
            possible |= scan_names(&buffer[..overlap], true, false).needs_parse;
            break;
        }
        length = length
            .checked_add(count as u64)
            .filter(|length| *length <= expected)
            .ok_or_else(source_changed)?;
        let end = overlap + count;
        let chunk = &buffer[overlap..end];
        let header_bytes = (PDF_HEADER_BYTES - header_len).min(count);
        header[header_len..header_len + header_bytes].copy_from_slice(&chunk[..header_bytes]);
        header_len += header_bytes;
        hash.update(chunk);
        if !possible {
            possible = scan_names(&buffer[..end], false, false).needs_parse;
            overlap = end.min(NAME_OVERLAP_BYTES);
            buffer.copy_within(end - overlap..end, 0);
        }
    }
    if length != expected {
        return Err(source_changed());
    }
    Ok((
        content_uuid(&hash.finalize()),
        looks_like_pdf(&header[..header_len]),
        possible,
    ))
}

pub(super) fn require_rewrite_permission(
    protected: bool,
    preserves_original: bool,
    acknowledged: bool,
) -> AppResult<()> {
    if protected && !preserves_original {
        return Err(AppError::InvalidInput(
            "This PDF may contain digital signatures. Keep the original unchanged and choose a separate PDF for your changes.".into(),
        ));
    }
    if protected && !acknowledged {
        return Err(AppError::InvalidInput(
            "Acknowledge that rewriting this PDF copy can invalidate its signatures.".into(),
        ));
    }
    Ok(())
}

fn source_changed() -> AppError {
    AppError::FileSystem(
        "The PDF changed on disk or could not be checked. Reopen the document and try again."
            .into(),
    )
}

fn looks_like_pdf(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(PDF_HEADER_BYTES)]
        .windows(5)
        .any(|window| window == b"%PDF-")
}

pub(super) fn inspect_bytes(bytes: &[u8]) -> bool {
    if !looks_like_pdf(bytes) {
        return false;
    }
    let indicators = scan_names(bytes, true, true);
    if !indicators.needs_parse {
        return false;
    }
    if bytes.len() as u64 > MAX_SNAPSHOT_BYTES || indicators.unsafe_predictor {
        return true;
    }
    let Some(document) = load_snapshot(bytes) else {
        return true;
    };
    if requires_acknowledgement(&document) {
        return true;
    }
    if !indicators.history_possible {
        return false;
    }
    let xref = document.xref_start;
    drop(document);
    earlier_revision_signatures(bytes, xref).unwrap_or(true)
}

fn load_snapshot(bytes: &[u8]) -> Option<Document> {
    Document::load_mem_with_options(
        bytes,
        LoadOptions {
            strict: true,
            max_decompressed_size: Some(MAX_DECOMPRESSED_BYTES),
            ..LoadOptions::default()
        },
    )
    .ok()
}

pub(super) fn requires_acknowledgement(document: &Document) -> bool {
    if document.is_encrypted()
        || document.objects.len() > MAX_OBJECTS
        || document.reference_table.entries.len() > MAX_OBJECTS
        || document
            .reference_table
            .entries
            .iter()
            .any(|(&number, entry)| {
                let generation = match entry {
                    XrefEntry::Normal { generation, .. } => *generation,
                    XrefEntry::Compressed { .. } => 0,
                    XrefEntry::Free | XrefEntry::UnusableFree => return false,
                };
                // lopdf can skip unreadable entries even in strict mode.
                !document.objects.contains_key(&(number, generation))
            })
    {
        return true;
    }
    let mut budget = MAX_OBJECTS;
    for object in document.objects.values() {
        if object_has_signature(document, object, &mut budget, 0).unwrap_or(true) {
            return true;
        }
    }
    catalogue_signatures(document).unwrap_or(true)
}

fn object_has_signature(
    document: &Document,
    object: &Object,
    budget: &mut usize,
    depth: usize,
) -> Option<bool> {
    *budget = budget.checked_sub(1)?;
    if depth > MAX_DEPTH {
        return None;
    }
    let dictionary = match object {
        Object::Dictionary(dictionary) => dictionary,
        Object::Stream(stream) => &stream.dict,
        Object::Array(array) => {
            for object in array {
                if object_has_signature(document, object, budget, depth + 1)? {
                    return Some(true);
                }
            }
            return Some(false);
        }
        _ => return Some(false),
    };
    let kind = dictionary.get(b"Type").and_then(Object::as_name).ok();
    let is_signature = matches!(kind, Some(b"Sig" | b"DocTimeStamp"))
        || dictionary.has(b"ByteRange")
        || (dictionary.has(b"SubFilter") && dictionary.has(b"Contents"));
    if is_signature && !empty_signature_placeholder(document, dictionary) {
        return Some(true);
    }
    if dictionary
        .get(b"FT")
        .and_then(Object::as_name)
        .is_ok_and(|kind| kind == b"Sig")
        && populated_value(document, dictionary.get(b"V").ok())?
    {
        return Some(true);
    }
    for (_, value) in dictionary.iter() {
        if object_has_signature(document, value, budget, depth + 1)? {
            return Some(true);
        }
    }
    Some(false)
}

fn catalogue_signatures(document: &Document) -> Option<bool> {
    let catalog = document.catalog().ok()?;
    if let Some(perms) = nullable_entry(document, catalog, b"Perms")? {
        let perms = perms.as_dict().ok()?;
        for key in [b"DocMDP".as_slice(), b"UR", b"UR3"] {
            if populated_value(document, perms.get(key).ok())? {
                return Some(true);
            }
        }
    }
    let Some(form) = nullable_entry(document, catalog, b"AcroForm")? else {
        return Some(false);
    };
    let form = form.as_dict().ok()?;
    let Some(fields) = nullable_entry(document, form, b"Fields")? else {
        return Some(false);
    };
    let mut walk = FieldWalk {
        document,
        seen: std::collections::HashSet::new(),
        remaining: MAX_FIELDS,
    };
    walk.check(fields.as_array().ok()?, false, None, 0)
}

struct FieldWalk<'a> {
    document: &'a Document,
    seen: std::collections::HashSet<ObjectId>,
    remaining: usize,
}

impl<'a> FieldWalk<'a> {
    fn check(
        &mut self,
        fields: &'a [Object],
        inherited_sig: bool,
        inherited_value: Option<&'a Object>,
        depth: usize,
    ) -> Option<bool> {
        self.remaining = self.remaining.checked_sub(fields.len())?;
        if depth > MAX_DEPTH {
            return None;
        }
        for field in fields {
            let (id, field) = self.document.dereference(field).ok()?;
            if id.is_some_and(|id| !self.seen.insert(id)) {
                return None;
            }
            let field = field.as_dict().ok()?;
            let kind = nullable_entry(self.document, field, b"FT")?;
            let signature = match kind {
                Some(kind) => kind.as_name().ok()? == b"Sig",
                None => inherited_sig,
            };
            let value = field.get(b"V").ok().or(inherited_value);
            if signature && populated_value(self.document, value)? {
                return Some(true);
            }
            if let Some(kids) = nullable_entry(self.document, field, b"Kids")? {
                if self.check(kids.as_array().ok()?, signature, value, depth + 1)? {
                    return Some(true);
                }
            }
        }
        Some(false)
    }
}

fn nullable_entry<'a>(
    document: &'a Document,
    dictionary: &'a Dictionary,
    key: &[u8],
) -> Option<Option<&'a Object>> {
    match dictionary.get(key) {
        Ok(value) => {
            let value = document.dereference(value).ok()?.1;
            Some((!matches!(value, Object::Null)).then_some(value))
        }
        Err(_) => Some(None),
    }
}

fn populated_value(document: &Document, value: Option<&Object>) -> Option<bool> {
    let Some(value) = value else {
        return Some(false);
    };
    let value = document.dereference(value).ok()?.1;
    Some(match value {
        Object::Null => false,
        Object::String(bytes, _) => !bytes.is_empty(),
        Object::Dictionary(dictionary) => {
            !dictionary.is_empty() && !empty_signature_placeholder(document, dictionary)
        }
        _ => true,
    })
}

fn empty_signature_placeholder(document: &Document, dictionary: &Dictionary) -> bool {
    let allowed = [
        b"Type".as_slice(),
        b"Filter",
        b"SubFilter",
        b"Contents",
        b"ByteRange",
    ];
    if dictionary
        .iter()
        .any(|(key, _)| !allowed.contains(&key.as_slice()))
    {
        return false;
    }
    let Some(Some(Object::Array(ranges))) = nullable_entry(document, dictionary, b"ByteRange")
    else {
        return false;
    };
    if ranges.len() != 4
        || !ranges
            .iter()
            .all(|range| matches!(range, Object::Integer(0)))
    {
        return false;
    }
    matches!(nullable_entry(document, dictionary, b"Contents"), Some(Some(Object::String(bytes, _))) if bytes.iter().all(|&byte| byte == 0))
}

#[derive(Default)]
struct Indicators {
    needs_parse: bool,
    history_possible: bool,
    unsafe_predictor: bool,
}

fn scan_names(bytes: &[u8], complete: bool, validate_parameters: bool) -> Indicators {
    let mut indicators = Indicators::default();
    for (offset, _) in bytes.iter().enumerate().filter(|(_, byte)| **byte == b'/') {
        let tail = &bytes[offset + 1..];
        let Some((name, length, consumed)) = short_name(tail, complete) else {
            continue;
        };
        match &name[..length] {
            b"Sig" | b"DocTimeStamp" | b"ByteRange" | b"SubFilter" | b"DocMDP" | b"UR3"
            | b"ObjStm" => {
                indicators.needs_parse = true;
                indicators.history_possible = true;
            }
            b"AcroForm" | b"Perms" => indicators.needs_parse = true,
            key @ (b"Columns" | b"Colors" | b"BitsPerComponent") if validate_parameters => {
                // lopdf's eager structural-stream predictor sizes its row before
                // applying the decoded-output limit. Ordinary PDF image sizes
                // remain admissible; extreme declared row dimensions do not.
                let ceiling = if key == b"Columns" { 65_536 } else { 32 };
                indicators.unsafe_predictor |= too_large_integer(&tail[consumed..], ceiling);
            }
            _ => {}
        }
    }
    indicators
}

fn short_name(bytes: &[u8], complete: bool) -> Option<([u8; 16], usize, usize)> {
    let mut name = [0; 16];
    let mut length = 0;
    let mut consumed = 0;
    while let Some(&byte) = bytes.get(consumed) {
        if pdf_delimiter(byte) {
            break;
        }
        let byte = if byte == b'#' {
            let high = char::from(*bytes.get(consumed + 1)?).to_digit(16)?;
            let low = char::from(*bytes.get(consumed + 2)?).to_digit(16)?;
            consumed += 2;
            (high * 16 + low) as u8
        } else {
            byte
        };
        *name.get_mut(length)? = byte;
        length += 1;
        consumed += 1;
    }
    (complete || consumed < bytes.len()).then_some((name, length, consumed))
}

fn pdf_whitespace(byte: u8) -> bool {
    matches!(byte, 0 | b'\t' | b'\n' | 12 | b'\r' | b' ')
}

fn too_large_integer(bytes: &[u8], maximum: u32) -> bool {
    // Avoid repeatedly traversing the same long comment after a PDF name.
    let truncated = bytes.len() > 1024;
    let mut bytes = &bytes[..bytes.len().min(1024)];
    loop {
        bytes = &bytes[bytes
            .iter()
            .take_while(|&&byte| pdf_whitespace(byte))
            .count()..];
        if bytes.is_empty() {
            return truncated;
        }
        if !bytes.starts_with(b"%") {
            break;
        }
        let Some(end) = bytes.iter().position(|&byte| matches!(byte, b'\r' | b'\n')) else {
            return truncated;
        };
        bytes = &bytes[end..];
    }
    bytes = bytes.strip_prefix(b"+").unwrap_or(bytes);
    let mut value = 0;
    for &byte in bytes.iter().take_while(|byte| byte.is_ascii_digit()) {
        value = value * 10 + u32::from(byte - b'0');
        if value > maximum {
            return true;
        }
    }
    false
}

fn earlier_revision_signatures(bytes: &[u8], mut xref: usize) -> Option<bool> {
    let mut remaining = MAX_HISTORY_BYTES;
    let mut revisions = 0;
    while let Some(previous) = previous_xref(bytes, xref)? {
        if previous >= xref || revisions == MAX_EARLIER_REVISIONS {
            return None;
        }
        let earlier = bytes.get(previous..xref)?;
        let end = earlier
            .windows(5)
            .enumerate()
            .find_map(|(offset, window)| {
                if window != b"%%EOF"
                    || offset == 0
                    || !matches!(earlier[offset - 1], b'\r' | b'\n')
                {
                    return None;
                }
                let end = previous + offset + 5;
                (footer_startxref(&bytes[..end])? == previous).then_some(end)
            })?;
        let prefix = &bytes[..end];
        remaining = remaining.checked_sub(prefix.len())?;
        let document = load_snapshot(prefix)?;
        if document.xref_start != previous {
            return None;
        }
        if requires_acknowledgement(&document) {
            return Some(true);
        }
        xref = previous;
        revisions += 1;
    }
    Some(false)
}

fn previous_xref(bytes: &[u8], xref: usize) -> Option<Option<usize>> {
    let xref = bytes.get(xref..)?;
    let dictionary = if xref.starts_with(b"xref") {
        xref.split_inclusive(|&byte| matches!(byte, b'\r' | b'\n'))
            .scan(0, |offset, line| {
                let start = *offset;
                *offset += line.len();
                Some((start, line.trim_ascii_start()))
            })
            .find_map(|(start, line)| {
                let after = line.strip_prefix(b"trailer")?;
                let leading = xref[start..]
                    .iter()
                    .take_while(|&&byte| pdf_whitespace(byte) && !matches!(byte, b'\r' | b'\n'))
                    .count();
                if after
                    .first()
                    .copied()
                    .is_none_or(|byte| pdf_whitespace(byte) || byte == b'<')
                {
                    xref.get(start + leading + b"trailer".len()..)
                } else {
                    None
                }
            })?
    } else {
        let syntax = &xref[..xref.len().min(128)];
        let begin = syntax.windows(2).position(|token| token == b"<<")?;
        &xref[begin..]
    };
    trailer_previous(&dictionary[..dictionary.len().min(64 * 1024)])
}

fn trailer_previous(bytes: &[u8]) -> Option<Option<usize>> {
    let mut bytes = skip_layout(bytes).strip_prefix(b"<<")?;
    let mut depth = 1u32;
    let mut previous = None;
    loop {
        bytes = skip_layout(bytes);
        if let Some(tail) = bytes.strip_prefix(b"<<") {
            depth = depth.checked_add(1)?;
            bytes = tail;
        } else if let Some(tail) = bytes.strip_prefix(b">>") {
            depth -= 1;
            if depth == 0 {
                return Some(previous);
            }
            bytes = tail;
        } else if let Some(tail) = bytes.strip_prefix(b"(") {
            bytes = after_literal(tail)?;
        } else if let Some(tail) = bytes.strip_prefix(b"<") {
            let end = tail.iter().position(|&byte| byte == b'>')?;
            bytes = &tail[end + 1..];
        } else if let Some(tail) = bytes.strip_prefix(b"/") {
            let end = tail
                .iter()
                .position(|&byte| pdf_delimiter(byte))
                .unwrap_or(tail.len());
            bytes = &tail[end..];
            if depth != 1 {
                continue;
            }
            let Some((name, length, _)) = short_name(&tail[..end], true) else {
                continue;
            };
            if &name[..length] != b"Prev" {
                continue;
            }
            bytes = skip_layout(bytes);
            let end = bytes
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count();
            if previous.is_some() || !bytes.get(end).copied().is_some_and(pdf_delimiter) {
                return None;
            }
            previous = Some(std::str::from_utf8(&bytes[..end]).ok()?.parse().ok()?);
            bytes = &bytes[end..];
        } else {
            bytes = bytes.get(1..)?;
        }
    }
}

fn skip_layout(mut bytes: &[u8]) -> &[u8] {
    loop {
        bytes = &bytes[bytes
            .iter()
            .take_while(|&&byte| pdf_whitespace(byte))
            .count()..];
        if !bytes.starts_with(b"%") {
            return bytes;
        }
        let end = bytes
            .iter()
            .position(|&byte| matches!(byte, b'\r' | b'\n'))
            .unwrap_or(bytes.len());
        bytes = &bytes[end..];
    }
}

fn after_literal(bytes: &[u8]) -> Option<&[u8]> {
    let mut depth = 1u32;
    let mut escaped = false;
    for (index, &byte) in bytes.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        match byte {
            b'\\' => escaped = true,
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return bytes.get(index + 1..);
        }
    }
    None
}

fn pdf_delimiter(byte: u8) -> bool {
    pdf_whitespace(byte)
        || matches!(
            byte,
            b'/' | b'%' | b'<' | b'>' | b'[' | b']' | b'(' | b')' | b'{' | b'}'
        )
}

fn footer_startxref(prefix: &[u8]) -> Option<usize> {
    let before = prefix.strip_suffix(b"%%EOF")?;
    let mut lines = before
        .trim_ascii_end()
        .rsplit(|&byte| matches!(byte, b'\r' | b'\n'))
        .filter(|line| !line.is_empty());
    let offset = std::str::from_utf8(lines.next()?.trim_ascii())
        .ok()?
        .parse()
        .ok()?;
    (lines.next()?.trim_ascii() == b"startxref").then_some(offset)
}

#[cfg(test)]
mod tests {
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::path::PathBuf;

    use lopdf::{dictionary, Stream, StringFormat};

    use super::*;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("900pdf-signed-source-{}", Uuid::new_v4()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn file(&self, name: &str) -> File {
            OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(self.0.join(name))
                .unwrap()
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn document_with_fields(fields: Vec<Object>) -> Document {
        let mut document = Document::new();
        let pages = document.add_object(
            dictionary! { "Type" => "Pages", "Kids" => Vec::<Object>::new(), "Count" => 0 },
        );
        let root = document.add_object(dictionary! {
            "Type" => "Catalog", "Pages" => pages, "AcroForm" => dictionary! { "SigFlags" => 3, "Fields" => fields },
        });
        document.trailer.set("Root", root);
        document
    }

    #[test]
    fn unsigned_fields_and_ordinary_annotations_leave_rewrites_available() {
        let mut document = document_with_fields(vec![
            dictionary! { "FT" => "Sig", "T" => Object::string_literal("Blank") }.into(),
            dictionary! { "FT" => "Sig", "V" => Object::Null }.into(),
            dictionary! { "FT" => "Tx", "V" => Object::string_literal("Ordinary value") }.into(),
            dictionary! { "FT" => "Sig", "V" => dictionary! { "Type" => "Sig", "ByteRange" => vec![0.into(); 4], "Contents" => Object::String(vec![0; 24], StringFormat::Hexadecimal) } }.into(),
        ]);
        document.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Text", "Contents" => Object::string_literal("A note about /ByteRange and digital signatures") });
        document.add_object(Stream::new(
            Dictionary::new(),
            b"An embedded text stream with /Type /Sig words".to_vec(),
        ));
        assert!(!requires_acknowledgement(&document));
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        assert!(!inspect_bytes(&bytes));
    }

    #[test]
    fn reads_empty_and_set_signature_fields_in_compressed_object_streams() {
        let empty = Object::Null;
        let set = Object::string_literal("Unverifiable signature value");
        for (value, protected) in [(empty, false), (set, true)] {
            let mut document =
                document_with_fields(vec![dictionary! { "FT" => "Sig", "V" => value }.into()]);
            document.version = "1.7".into();
            let mut bytes = Vec::new();
            document.save_modern(&mut bytes).unwrap();
            let document = load_snapshot(&bytes).unwrap();
            assert!(document
                .reference_table
                .entries
                .values()
                .any(|entry| matches!(entry, XrefEntry::Compressed { .. })));
            assert_eq!(inspect_bytes(&bytes), protected);
        }
    }

    #[test]
    fn guarded_even_for_unknown_subfilters_malformed_ranges_and_invalid_cms() {
        for value in [
            dictionary! { "Type" => "Sig", "SubFilter" => "ETSI.CAdES.detached", "Contents" => Object::string_literal("invalid cms") }.into(),
            dictionary! { "ByteRange" => Object::string_literal("broken offsets") }.into(),
            dictionary! { "Type" => "Sig", "Contents" => Object::String(vec![0; 24], StringFormat::Hexadecimal), "ByteRange" => vec![0.into(), 12.into(), 45.into(), 21.into()] }.into(),
            dictionary! { "SubFilter" => "Private.Handler", "Contents" => Object::string_literal("Unknown payload") }.into(),
            Object::Reference((41, 0)),
        ] {
            let document = document_with_fields(vec![dictionary! { "FT" => "Sig", "V" => value }.into()]);
            assert!(requires_acknowledgement(&document));
        }
        let mut document = document_with_fields(Vec::new());
        document
            .add_object(dictionary! { "Type" => "DocTimeStamp", "SubFilter" => "ETSI.RFC3161" });
        assert!(requires_acknowledgement(&document));
    }

    #[test]
    fn walks_inherited_fields_and_catalogue_signature_permissions() {
        let mut document = document_with_fields(vec![dictionary! {
            "FT" => "Sig", "Kids" => vec![Object::Reference((17, 0))],
        }
        .into()]);
        document.objects.insert(
            (17, 0),
            dictionary! { "Subtype" => "Widget", "V" => Object::Null }.into(),
        );
        assert!(!requires_acknowledgement(&document));
        document
            .get_dictionary_mut((17, 0))
            .unwrap()
            .set("V", Object::string_literal("invalid signature data"));
        assert!(requires_acknowledgement(&document));
        let mut document = document_with_fields(Vec::new());
        document.catalog_mut().unwrap().set(
            "Perms",
            dictionary! { "DocMDP" => Object::Reference((23, 0)) },
        );
        assert!(requires_acknowledgement(&document));
    }

    fn classic_file() -> (Vec<u8>, usize) {
        let mut bytes = b"%PDF-1.6\n".to_vec();
        let objects = [
            b"<< /Type /Catalog /Pages 2 0 R /AcroForm 3 0 R >>".as_slice(),
            b"<< /Type /Pages /Kids [] /Count 0 >>",
            b"<< /Fields [4 0 R] >>",
            b"<< /FT /Sig /V 5 0 R >>",
            b"<< /Type /Sig /SubFilter /Example.Unsupported /ByteRange [0 20 80 40] /Contents <deadbeef> >>",
        ];
        let mut offsets = Vec::new();
        for (number, object) in (1..).zip(objects) {
            offsets.push(bytes.len());
            writeln!(bytes, "{number} 0 obj").unwrap();
            bytes.extend_from_slice(object);
            bytes.extend_from_slice(b"\nendobj\n");
        }
        let xref = bytes.len();
        bytes.extend_from_slice(b"xref\n0 6\n0000000000 65535 f \n");
        for offset in offsets {
            writeln!(bytes, "{offset:010} 00000 n ").unwrap();
        }
        writeln!(
            bytes,
            "trailer\n<< /Root 1 0 R /Size 6 >>\nstartxref\n{xref}\n%%EOF"
        )
        .unwrap();
        (bytes, xref)
    }

    #[test]
    fn guards_history_when_both_current_field_and_signature_objects_were_replaced() {
        let (mut bytes, previous) = classic_file();
        assert!(inspect_bytes(&bytes));
        let field = bytes.len();
        bytes.extend_from_slice(b"4 0 obj\n<< /FT /Sig /V null >>\nendobj\n");
        let value = bytes.len();
        bytes.extend_from_slice(b"5 0 obj\nnull\nendobj\n");
        let xref = bytes.len();
        writeln!(bytes, "xref\n4 2\n{field:010} 00000 n \n{value:010} 00000 n \ntrailer\n<< /Root 1 0 R /Size 6 /Custom (quoted startxref /Prev 17) % commented startxref\n/Prev {previous} >>\nstartxref\n{xref}\n%%EOF").unwrap();
        let current = load_snapshot(&bytes).unwrap();
        assert!(!requires_acknowledgement(&current));
        assert!(inspect_bytes(&bytes));
    }

    #[test]
    fn saved_file_identity_is_bound_and_non_pdf_destination_stays_ordinary() {
        let directory = TestDirectory::new();
        let path = directory.0.join("fixture.pdf");
        let (bytes, _) = classic_file();
        fs::write(&path, &bytes).unwrap();
        let id = document_id_from_bytes(&bytes);
        assert!(check_saved_path(&path, id).unwrap());
        let mut file = File::open(&path).unwrap();
        assert_eq!(inspect_file(&mut file).unwrap(), (id, true));
        assert_eq!(file.stream_position().unwrap(), bytes.len() as u64);
        let replacement = b"Ordinary destination sentinel";
        fs::write(&path, replacement).unwrap();
        let error = check_saved_path(&path, id).unwrap_err();
        assert!(error.to_string().contains("changed on disk"));
        assert!(!check_saved_path(&path, document_id_from_bytes(replacement)).unwrap());
    }

    #[test]
    fn bounded_streaming_prefilter_survives_escaped_names_at_chunk_boundaries() {
        let directory = TestDirectory::new();
        let mut file = directory.file("escaped.pdf");
        let mut data = b"%PDF-1.6\n".to_vec();
        data.resize(SCAN_CHUNK_BYTES - 3, b' ');
        data.extend_from_slice(b"/#42yteRange [0 1 2 3]");
        file.write_all(&data).unwrap();
        file.rewind().unwrap();
        assert_eq!(
            stream_identity_and_signals(&mut file, data.len() as u64).unwrap(),
            (document_id_from_bytes(&data), true, true)
        );
        let mut file = directory.file("ordinary.pdf");
        data.truncate(SCAN_CHUNK_BYTES - 3);
        data.extend_from_slice(b"/SignatureAppearance");
        file.write_all(&data).unwrap();
        file.rewind().unwrap();
        assert_eq!(
            stream_identity_and_signals(&mut file, data.len() as u64).unwrap(),
            (document_id_from_bytes(&data), true, false)
        );
    }

    #[test]
    fn missing_indexed_objects_do_not_establish_that_a_pdf_is_unsigned() {
        let mut document = document_with_fields(Vec::new());
        assert!(!requires_acknowledgement(&document));
        document.reference_table.insert(
            21,
            XrefEntry::Normal {
                offset: 100,
                generation: 1,
            },
        );
        assert!(requires_acknowledgement(&document));
    }

    #[test]
    fn consent_cannot_override_the_original_file_guard() {
        assert!(require_rewrite_permission(true, false, true).is_err());
        assert!(require_rewrite_permission(true, true, false).is_err());
        assert!(require_rewrite_permission(true, true, true).is_ok());
        assert!(require_rewrite_permission(false, false, false).is_ok());
    }
}
