//! Bind detached CMS inputs to reachable signature fields and exact saved revisions.
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

use lopdf::{xref::XrefEntry, Dictionary, Document, LoadOptions, Object, ObjectId, StringFormat};

use crate::commands::pdf_write::has_pdf_encryption;
use crate::utils::error::AppResult;

const MAX_PDF_BYTES: usize = 128 * 1024 * 1024;
const MAX_PREFIX_BYTES: usize = 384 * 1024 * 1024;
const MAX_DECOMPRESSED_BYTES: usize = 8 * 1024 * 1024;
const MAX_SIGNATURES: usize = 8;
const MAX_CMS_BYTES: usize = 1024 * 1024;
const MAX_HEX_BYTES: usize = 2 * MAX_CMS_BYTES + 64 * 1024;
const MAX_OBJECT_SYNTAX: usize = MAX_HEX_BYTES + 64 * 1024;
const MAX_REVISIONS: usize = 32;
const MAX_XREF_ENTRIES: usize = 262_144;
const MAX_FIELDS: usize = 4_096;
const MAX_DEPTH: usize = 32;

type Span = Range<usize>;
type RawDictionary = BTreeMap<Vec<u8>, Span>;

pub(super) enum Inspection {
    Unsigned,
    Unsupported,
    Signed(Vec<Revision>),
}

pub(super) struct Revision {
    pub(super) entire_file: bool,
    pub(super) first_length: u64,
    pub(super) second_offset: u64,
    pub(super) second_length: u64,
    pub(super) cms: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FieldSignature {
    field: ObjectId,
    value: ObjectId,
}

struct AnchoredSignature {
    anchor: FieldSignature,
    object_start: usize,
    ranges: [usize; 3],
    signed_end: usize,
    cms: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Entry {
    id: ObjectId,
    offset: usize,
}

struct Index {
    start: usize,
    end: usize,
    previous: Option<usize>,
    root: ObjectId,
    entries: Vec<(u32, Option<Entry>)>,
}

pub(super) fn inspect(bytes: &[u8]) -> AppResult<Inspection> {
    Ok(prove(bytes).unwrap_or(Inspection::Unsupported))
}

fn prove(bytes: &[u8]) -> Option<Inspection> {
    if !(1..=MAX_PDF_BYTES).contains(&bytes.len()) || !bytes.starts_with(b"%PDF-") {
        return None;
    }
    let (start, end) = terminal_index(bytes)?;
    if !bytes.get(start..)?.starts_with(b"xref") {
        return None;
    }
    let indices = read_indices(bytes, start, end)?;
    check_physical_objects(bytes, &indices)?;
    let current = load_snapshot(bytes, &indices)?;
    let fields = field_signatures(&current, indices.last()?)?;
    if fields.is_empty() {
        return Some(Inspection::Unsigned);
    }
    let mut signatures = fields
        .into_iter()
        .map(|anchor| anchored_signature(bytes, &current, anchor))
        .collect::<Option<Vec<_>>>()?;
    drop(current);
    signatures.sort_by_key(|signature| signature.signed_end);
    // Two holes cannot both describe the same signed revision in this subset.
    if signatures
        .windows(2)
        .any(|pair| pair[0].signed_end == pair[1].signed_end)
    {
        return None;
    }
    let mut prefix_budget = MAX_PREFIX_BYTES - bytes.len();
    let mut result = Vec::with_capacity(signatures.len());
    for signature in signatures {
        let signed_end = signature.signed_end;
        let prefix = bytes.get(..signed_end)?;
        let (prefix_start, prefix_end) = terminal_index(prefix)?;
        let revision_no = indices
            .iter()
            .position(|index| index.start == prefix_start && index.end == prefix_end)?;
        if signed_end != bytes.len() {
            // Trailing bytes alone are not a saved incremental revision.
            if prefix_start == start {
                return None;
            }
            prefix_budget = prefix_budget.checked_sub(signed_end)?;
            let earlier = load_snapshot(prefix, &indices[..=revision_no])?;
            if !field_signatures(&earlier, &indices[revision_no])?.contains(&signature.anchor) {
                return None;
            }
            let anchored = anchored_signature(prefix, &earlier, signature.anchor)?;
            if anchored.object_start != signature.object_start
                || anchored.ranges != signature.ranges
                || anchored.cms != signature.cms
            {
                return None;
            }
        }
        let [first_length, second_offset, second_length] =
            signature.ranges.map(|range| range as u64);
        result.push(Revision {
            entire_file: signed_end == bytes.len(),
            first_length,
            second_offset,
            second_length,
            cms: signature.cms,
        });
    }
    Some(Inspection::Signed(result))
}

fn load_snapshot(bytes: &[u8], indices: &[Index]) -> Option<Document> {
    let options = LoadOptions {
        strict: true,
        max_decompressed_size: Some(MAX_DECOMPRESSED_BYTES),
        ..LoadOptions::default()
    };
    let document = Document::load_mem_with_options(bytes, options).ok()?;
    if document.xref_start != indices.last()?.start
        || document.reference_table.entries.len() > MAX_XREF_ENTRIES
        || has_pdf_encryption(&document)
        || document.trailer.has(b"Encrypt")
    {
        return None;
    }
    let mut effective = BTreeMap::new();
    for index in indices {
        effective.extend(index.entries.iter().copied());
    }
    for (&id, entry) in &document.reference_table.entries {
        match (entry, effective.remove(&id).flatten()) {
            (XrefEntry::Normal { offset, generation }, Some(expected))
                if expected.id.1 == *generation && expected.offset == *offset as usize => {}
            (XrefEntry::Free | XrefEntry::UnusableFree, None) => {}
            _ => return None,
        }
    }
    effective.values().all(Option::is_none).then_some(document)
}

fn terminal_index(bytes: &[u8]) -> Option<(usize, usize)> {
    let end = trim_end(bytes).len();
    let before_eof = bytes.get(..end)?.strip_suffix(b"%%EOF")?;
    let offset_line = preceding_line(before_eof)?;
    let offset = decimal(offset_line.0)?;
    let start_line = preceding_line(offset_line.1)?;
    if start_line.0 != b"startxref" || offset >= start_line.1.len() {
        return None;
    }
    Some((offset, end))
}

fn preceding_line(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let tail = bytes
        .iter()
        .rposition(|&byte| !matches!(byte, b' ' | b'\t'))?;
    if !matches!(bytes[tail], b'\r' | b'\n') {
        return None;
    }
    let previous = trim_end(&bytes[..tail]);
    let line = previous
        .iter()
        .rposition(|&byte| matches!(byte, b'\r' | b'\n'))?
        + 1;
    Some((previous[line..].trim_ascii_start(), &previous[..line]))
}

fn read_indices(bytes: &[u8], current: usize, end: usize) -> Option<Vec<Index>> {
    let mut indices = Vec::new();
    let mut limit = end;
    let mut count = 0;
    let mut offset = Some(current);
    while let Some(start) = offset {
        if indices.len() == MAX_REVISIONS || start >= limit {
            return None;
        }
        let index = read_index(bytes, start, limit, MAX_XREF_ENTRIES - count)?;
        count += index.entries.len();
        if indices.is_empty() && index.end != end {
            return None;
        }
        limit = start;
        offset = index.previous;
        indices.push(index);
    }
    indices.reverse();
    Some(indices)
}

fn read_index(bytes: &[u8], start: usize, limit: usize, remaining: usize) -> Option<Index> {
    let mut cursor = Cursor::at(bytes.get(..limit)?, start);
    if !bytes
        .get(start.checked_sub(1)?)
        .copied()
        .is_some_and(pdf_space)
        || !cursor.take_word(b"xref")
    {
        return None;
    }
    let mut ids = HashSet::new();
    let mut entries = Vec::new();
    while !cursor.take_word(b"trailer") {
        let first = u32::try_from(decimal(cursor.word()?)?).ok()?;
        let count = u32::try_from(decimal(cursor.word()?)?).ok()?;
        if count == 0 || count as usize > remaining.checked_sub(entries.len())? {
            return None;
        }
        for id in first..first.checked_add(count)? {
            if !ids.insert(id) {
                return None;
            }
            let offset = decimal(cursor.word()?)?;
            let generation = u16::try_from(decimal(cursor.word()?)?).ok()?;
            let entry = match cursor.word()? {
                b"n" if id != 0 && offset < start => Some(Entry {
                    id: (id, generation),
                    offset,
                }),
                b"f" if id != 0 || generation == 65535 => None,
                _ => return None,
            };
            entries.push((id, entry));
        }
    }
    let trailer_limit = cursor.pos.saturating_add(64 * 1024).min(limit);
    cursor = Cursor::at(bytes.get(..trailer_limit)?, cursor.pos);
    let raw = cursor.dictionary(0)?;
    if raw.contains_key(b"Encrypt".as_slice()) || raw.contains_key(b"XRefStm".as_slice()) {
        return None;
    }
    let size = decimal(raw_value(bytes, &raw, b"Size")?)?;
    if size == 0 || size > MAX_XREF_ENTRIES || entries.iter().any(|(id, _)| *id as usize >= size) {
        return None;
    }
    let root = raw_reference(raw_value(bytes, &raw, b"Root")?)?;
    let previous = match raw.get(b"Prev".as_slice()) {
        Some(range) => Some(decimal(&bytes[range.clone()])?),
        None => None,
    };
    if previous.is_some_and(|previous| previous >= start)
        || !cursor.take_word(b"startxref")
        || decimal(cursor.word()?)? != start
    {
        return None;
    }
    cursor.whitespace();
    let end = cursor.pos.checked_add(5)?;
    if bytes.get(cursor.pos..end)? != b"%%EOF"
        || terminal_index(bytes.get(..end)?)? != (start, end)
        || end > limit
    {
        return None;
    }
    Some(Index {
        start,
        end,
        previous,
        root,
        entries,
    })
}

fn check_physical_objects(bytes: &[u8], indices: &[Index]) -> Option<()> {
    let mut live = BTreeMap::<u32, Entry>::new();
    let mut floor = 0;
    for index in indices {
        let mut new_objects = Vec::new();
        for &(id, entry) in &index.entries {
            match entry {
                Some(entry) => {
                    if live.insert(id, entry) != Some(entry) {
                        if entry.offset < floor {
                            return None;
                        }
                        new_objects.push(entry);
                    }
                }
                None => {
                    live.remove(&id);
                }
            }
        }
        new_objects.sort_by_key(|entry| entry.offset);
        let first = new_objects
            .first()
            .map_or(index.start, |entry| entry.offset);
        if !only_layout(bytes.get(floor..first)?) {
            return None;
        }
        for (i, entry) in new_objects.iter().enumerate() {
            let next = new_objects
                .get(i + 1)
                .map_or(index.start, |entry| entry.offset);
            let object = bytes.get(entry.offset..next)?;
            if !bytes
                .get(entry.offset.checked_sub(1)?)
                .copied()
                .is_some_and(pdf_space)
            {
                return None;
            }
            verify_object_extent(object, entry.id, bytes, &live)?;
        }
        floor = index.end;
    }
    Some(())
}

fn verify_object_extent(
    object: &[u8],
    id: ObjectId,
    bytes: &[u8],
    live: &BTreeMap<u32, Entry>,
) -> Option<()> {
    let syntax_limit = object.len().min(MAX_OBJECT_SYNTAX);
    let mut cursor = Cursor::at(&object[..syntax_limit], 0);
    cursor.object_header(id)?;
    cursor.layout();
    let dictionary = if cursor.tail().starts_with(b"<<") {
        Some(cursor.dictionary(0)?)
    } else {
        cursor.value(0)?;
        None
    };
    if cursor.take_word(b"stream") {
        let dictionary = dictionary?;
        if let Some(kind) = raw_value(object, &dictionary, b"Type") {
            let mut cursor = Cursor::at(kind, 0);
            let name = cursor.name()?;
            if matches!(name.as_slice(), b"ObjStm" | b"XRef") {
                return None;
            }
        }
        let length = raw_value(object, &dictionary, b"Length")?;
        let length = match decimal(length) {
            Some(length) => length,
            None => {
                let len_id = raw_reference(length)?;
                let entry = live.get(&len_id.0)?;
                if entry.id != len_id {
                    return None;
                }
                let limit = entry.offset.saturating_add(128).min(bytes.len());
                let mut len = Cursor::at(bytes.get(..limit)?, entry.offset);
                len.object_header(len_id)?;
                let length = decimal(len.word()?)?;
                if !len.take_word(b"endobj") {
                    return None;
                }
                length
            }
        };
        cursor.line_end()?;
        let end = cursor.pos.checked_add(length)?;
        object.get(end..)?;
        cursor = Cursor::at(object, end);
        if cursor.tail().starts_with(b"\r") || cursor.tail().starts_with(b"\n") {
            cursor.line_end()?;
        }
        if !cursor.tail().starts_with(b"endstream") || !cursor.take_word(b"endstream") {
            return None;
        }
    }
    if !cursor.take_word(b"endobj") || !only_layout(object.get(cursor.pos..)?) {
        return None;
    }
    Some(())
}

fn field_signatures(document: &Document, index: &Index) -> Option<Vec<FieldSignature>> {
    let root = document.trailer.get(b"Root").ok()?.as_reference().ok()?;
    if index.root != root {
        return None;
    }
    let catalog = direct_dictionary(document, root)?;
    if catalog.get(b"Type").ok()?.as_name().ok()? != b"Catalog" {
        return None;
    }
    let form = match catalog.get(b"AcroForm") {
        Err(_) | Ok(Object::Null) => return Some(Vec::new()),
        Ok(Object::Reference(id)) => direct_dictionary(document, *id)?,
        Ok(Object::Dictionary(form)) => form,
        _ => return None,
    };
    let fields = field_array(document, form.get(b"Fields").ok()?)?;
    let mut walk = FieldWalk {
        document,
        seen: HashSet::new(),
        signatures: Vec::new(),
    };
    walk.visit(fields, None, false, false, 0)?;
    Some(walk.signatures)
}

struct FieldWalk<'a> {
    document: &'a Document,
    seen: HashSet<ObjectId>,
    signatures: Vec<FieldSignature>,
}

impl FieldWalk<'_> {
    fn visit(
        &mut self,
        fields: &[Object],
        parent: Option<ObjectId>,
        inherited_sig: bool,
        inherited_value: bool,
        depth: usize,
    ) -> Option<()> {
        if depth > MAX_DEPTH || fields.len() > MAX_FIELDS {
            return None;
        }
        for field in fields {
            let id = field.as_reference().ok()?;
            // A preceding sibling can consume the remaining budget through its children.
            if self.seen.len() >= MAX_FIELDS || !self.seen.insert(id) {
                return None;
            }
            let field = direct_dictionary(self.document, id)?;
            match (parent, field.get(b"Parent").ok()) {
                (None, None) => {}
                (Some(parent), Some(Object::Reference(actual))) if parent == *actual => {}
                _ => return None,
            }
            let is_sig = match field.get(b"FT") {
                Ok(Object::Name(kind)) => kind == b"Sig",
                Err(_) => inherited_sig,
                _ => return None,
            };
            let mut has_value = inherited_value;
            if is_sig {
                match field.get(b"V") {
                    Ok(Object::Reference(value)) if !inherited_value => {
                        if self.signatures.len() == MAX_SIGNATURES
                            || self
                                .signatures
                                .iter()
                                .any(|signature| signature.value == *value)
                        {
                            return None;
                        }
                        has_value = true;
                        self.signatures.push(FieldSignature {
                            field: id,
                            value: *value,
                        });
                    }
                    Ok(Object::Null) | Err(_) => {}
                    _ => return None,
                }
            } else if inherited_value {
                return None;
            }
            if let Ok(kids) = field.get(b"Kids") {
                let kids = field_array(self.document, kids)?;
                self.visit(kids, Some(id), is_sig, has_value, depth + 1)?;
            }
        }
        Some(())
    }
}

fn field_array<'a>(document: &'a Document, entry: &'a Object) -> Option<&'a [Object]> {
    let value = match entry {
        Object::Reference(id) => document.objects.get(id)?,
        value => value,
    };
    Some(value.as_array().ok()?.as_slice())
}

fn direct_dictionary(document: &Document, id: ObjectId) -> Option<&Dictionary> {
    document.objects.get(&id)?.as_dict().ok()
}

fn object_offset(document: &Document, id: ObjectId) -> Option<usize> {
    match document.reference_table.get(id.0)? {
        XrefEntry::Normal { offset, generation } if *generation == id.1 => Some(*offset as usize),
        _ => None,
    }
}

fn object_dictionary(bytes: &[u8], document: &Document, id: ObjectId) -> Option<RawDictionary> {
    let offset = object_offset(document, id)?;
    let limit = offset.saturating_add(MAX_OBJECT_SYNTAX).min(bytes.len());
    let mut cursor = Cursor::at(bytes.get(..limit)?, offset);
    cursor.object_header(id)?;
    let raw = cursor.dictionary(0)?;
    cursor.take_word(b"endobj").then_some(raw)
}

fn anchored_signature(
    bytes: &[u8],
    document: &Document,
    anchor: FieldSignature,
) -> Option<AnchoredSignature> {
    let dictionary = direct_dictionary(document, anchor.value)?;
    if dictionary.get(b"SubFilter").ok()?.as_name().ok()? != b"adbe.pkcs7.detached"
        || dictionary.get(b"Filter").ok()?.as_name().ok()? != b"Adobe.PPKLite"
        || dictionary
            .get(b"Type")
            .is_ok_and(|kind| !kind.as_name().is_ok_and(|name| name == b"Sig"))
    {
        return None;
    }
    let array = dictionary.get(b"ByteRange").ok()?.as_array().ok()?;
    let [a, b, c, d] = array.as_slice() else {
        return None;
    };
    let value = |entry: &Object| usize::try_from(entry.as_i64().ok()?).ok();
    let ranges = [value(a)?, value(b)?, value(c)?, value(d)?];
    let [start, first, second, length] = ranges;
    let signed_end = second.checked_add(length)?;
    if start != 0 || first == 0 || first >= second || length == 0 || signed_end > bytes.len() {
        return None;
    }
    let raw = object_dictionary(bytes, document, anchor.value)?;
    let object_start = object_offset(document, anchor.value)?;
    let contents = raw.get(b"Contents".as_slice())?;
    let ranges_value = raw_value(bytes, &raw, b"ByteRange")?;
    if *contents != (first..second)
        || ranges_value.len() > 128
        || raw_byte_range(ranges_value)? != ranges
    {
        return None;
    }
    let cms_buffer = decode_hex(bytes.get(contents.clone())?)?;
    let Object::String(parsed, StringFormat::Hexadecimal) = dictionary.get(b"Contents").ok()?
    else {
        return None;
    };
    if *parsed != cms_buffer {
        return None;
    }
    let cms = der_without_padding(cms_buffer)?;
    Some(AnchoredSignature {
        anchor,
        object_start,
        ranges: [first, second, length],
        signed_end,
        cms,
    })
}

fn raw_byte_range(bytes: &[u8]) -> Option<[usize; 4]> {
    let mut cursor = Cursor::at(bytes, 0);
    cursor.consume(b"[")?;
    let result = [
        decimal(cursor.word()?)?,
        decimal(cursor.word()?)?,
        decimal(cursor.word()?)?,
        decimal(cursor.word()?)?,
    ];
    cursor.layout();
    (cursor.tail() == b"]").then_some(result)
}

fn decode_hex(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() > MAX_HEX_BYTES {
        return None;
    }
    let digits = bytes.strip_prefix(b"<")?.strip_suffix(b">")?;
    let mut decoded = Vec::with_capacity(digits.len().min(2 * MAX_CMS_BYTES) / 2);
    let mut first = None;
    for &byte in digits.iter().filter(|&&byte| !pdf_space(byte)) {
        let nibble = hex(byte)?;
        if let Some(first) = first.take() {
            if decoded.len() == MAX_CMS_BYTES {
                return None;
            }
            decoded.push(first << 4 | nibble);
        } else {
            first = Some(nibble);
        }
    }
    first.is_none().then_some(decoded)
}

fn der_without_padding(mut bytes: Vec<u8>) -> Option<Vec<u8>> {
    if bytes.first() != Some(&0x30) {
        return None;
    }
    let marker = *bytes.get(1)?;
    let (header, length) = if marker < 0x80 {
        (2, usize::from(marker))
    } else {
        let count = usize::from(marker & 0x7f);
        if !(1..=4).contains(&count) || *bytes.get(2)? == 0 {
            return None;
        }
        let length = bytes
            .get(2..2 + count)?
            .iter()
            .fold(0usize, |length, &byte| (length << 8) | usize::from(byte));
        if length < 128 {
            return None;
        }
        (2 + count, length)
    };
    let end = header.checked_add(length)?;
    if length == 0 || bytes.get(end..)?.iter().any(|&byte| byte != 0) {
        return None;
    }
    bytes.truncate(end);
    Some(bytes)
}

fn raw_value<'a>(bytes: &'a [u8], dictionary: &RawDictionary, key: &[u8]) -> Option<&'a [u8]> {
    bytes.get(dictionary.get(key)?.clone())
}

fn raw_reference(bytes: &[u8]) -> Option<ObjectId> {
    let mut cursor = Cursor::at(bytes, 0);
    let number = u32::try_from(decimal(cursor.word()?)?).ok()?;
    let generation = u16::try_from(decimal(cursor.word()?)?).ok()?;
    (cursor.take_word(b"R") && cursor.tail().is_empty()).then_some((number, generation))
}

fn decimal(bytes: &[u8]) -> Option<usize> {
    if bytes.is_empty() || bytes.len() > 20 {
        return None;
    }
    bytes.iter().try_fold(0usize, |value, &byte| {
        byte.is_ascii_digit().then_some(())?;
        value.checked_mul(10)?.checked_add(usize::from(byte - b'0'))
    })
}

fn pdf_space(byte: u8) -> bool {
    matches!(byte, 0 | b'\t' | b'\n' | 12 | b'\r' | b' ')
}

fn delimiter(byte: u8) -> bool {
    pdf_space(byte)
        || matches!(
            byte,
            b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
        )
}

fn trim_end(bytes: &[u8]) -> &[u8] {
    bytes
        .iter()
        .rposition(|&byte| !pdf_space(byte))
        .map_or(&[], |end| &bytes[..end + 1])
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn only_layout(bytes: &[u8]) -> bool {
    let mut cursor = Cursor::at(bytes, 0);
    loop {
        cursor.whitespace();
        if cursor.tail().is_empty() {
            return true;
        }
        if !cursor.tail().starts_with(b"%") {
            return false;
        }
        let Some(end) = cursor
            .tail()
            .iter()
            .position(|&byte| matches!(byte, b'\r' | b'\n'))
        else {
            // A comment may not consume the next indexed object or xref token.
            return false;
        };
        cursor.pos += end;
    }
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn at(bytes: &'a [u8], pos: usize) -> Self {
        Self { bytes, pos }
    }

    fn tail(&self) -> &'a [u8] {
        self.bytes.get(self.pos..).unwrap_or_default()
    }

    fn whitespace(&mut self) {
        self.pos += self
            .tail()
            .iter()
            .take_while(|&&byte| pdf_space(byte))
            .count();
    }

    fn layout(&mut self) {
        loop {
            self.whitespace();
            if !self.tail().starts_with(b"%") {
                break;
            }
            self.pos += self
                .tail()
                .iter()
                .take_while(|&&byte| !matches!(byte, b'\r' | b'\n'))
                .count();
        }
    }

    fn consume(&mut self, expected: &[u8]) -> Option<()> {
        self.tail().starts_with(expected).then_some(())?;
        self.pos += expected.len();
        Some(())
    }

    fn line_end(&mut self) -> Option<()> {
        if self.consume(b"\r\n").is_some() || self.consume(b"\r").is_some() {
            Some(())
        } else {
            self.consume(b"\n")
        }
    }

    fn word(&mut self) -> Option<&'a [u8]> {
        self.layout();
        let start = self.pos;
        self.pos += self
            .tail()
            .iter()
            .take_while(|&&byte| !delimiter(byte))
            .count();
        self.bytes
            .get(start..self.pos)
            .filter(|word| !word.is_empty())
    }

    fn take_word(&mut self, expected: &[u8]) -> bool {
        let position = self.pos;
        if self.word() == Some(expected) {
            true
        } else {
            self.pos = position;
            false
        }
    }

    fn object_header(&mut self, id: ObjectId) -> Option<()> {
        if !self.tail().first()?.is_ascii_digit() {
            return None;
        }
        let number = decimal(self.word()?)?;
        let generation = decimal(self.word()?)?;
        (number == id.0 as usize && generation == id.1 as usize && self.take_word(b"obj"))
            .then_some(())
    }

    fn dictionary(&mut self, depth: usize) -> Option<RawDictionary> {
        self.layout();
        self.consume(b"<<")?;
        let mut result = BTreeMap::new();
        loop {
            self.layout();
            if self.consume(b">>").is_some() {
                return Some(result);
            }
            let key = self.name()?;
            let value = self.value(depth + 1)?;
            if result.len() >= 4_096 || result.insert(key, value).is_some() {
                return None;
            }
        }
    }

    fn name(&mut self) -> Option<Vec<u8>> {
        self.consume(b"/")?;
        let count = self
            .tail()
            .iter()
            .take_while(|&&byte| !delimiter(byte))
            .count();
        if count == 0 || count > 256 {
            return None;
        }
        let mut raw = self.tail()[..count].iter().copied();
        self.pos += count;
        let mut name = Vec::with_capacity(count);
        while let Some(byte) = raw.next() {
            let byte = if byte == b'#' {
                hex(raw.next()?)? << 4 | hex(raw.next()?)?
            } else {
                byte
            };
            if byte == 0 {
                return None;
            }
            name.push(byte);
        }
        Some(name)
    }

    fn value(&mut self, depth: usize) -> Option<Span> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.layout();
        let start = self.pos;
        match self.tail().first()? {
            b'<' if self.tail().starts_with(b"<<") => {
                self.dictionary(depth)?;
            }
            b'<' => {
                self.pos += 1;
                let length = self.tail().iter().position(|&byte| byte == b'>')?;
                if length + 2 > MAX_HEX_BYTES {
                    return None;
                }
                self.pos += length + 1;
            }
            b'(' => self.literal()?,
            b'/' => {
                self.name()?;
            }
            b'[' => {
                self.pos += 1;
                loop {
                    self.layout();
                    if self.consume(b"]").is_some() {
                        break;
                    }
                    self.value(depth + 1)?;
                }
            }
            _ => {
                let word = self.word()?;
                if !matches!(word, b"true" | b"false" | b"null") {
                    if !word
                        .iter()
                        .all(|&byte| byte.is_ascii_digit() || matches!(byte, b'+' | b'-' | b'.'))
                    {
                        return None;
                    }
                    let end = self.pos;
                    if decimal(word).is_none()
                        || self.word().and_then(decimal).is_none()
                        || !self.take_word(b"R")
                    {
                        self.pos = end;
                    }
                }
            }
        }
        Some(start..self.pos)
    }

    fn literal(&mut self) -> Option<()> {
        self.consume(b"(")?;
        let mut nested = 1u32;
        let mut escaped = false;
        for &byte in self.tail() {
            self.pos += 1;
            if escaped {
                escaped = false;
                continue;
            }
            match byte {
                b'\\' => escaped = true,
                b'(' => nested = nested.checked_add(1)?,
                b')' => nested -= 1,
                _ => {}
            }
            if nested == 0 {
                return Some(());
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    const CMS: &[u8] = &[0x30, 0x03, 0x02, 0x01, 0x01];
    const HEX: &[u8] = b"<3003020101000000>";
    const PLACEHOLDER: &[u8] = b"0000000000 0000000000 0000000000 0000000000";

    fn locate(bytes: &[u8], pattern: &[u8]) -> usize {
        bytes
            .windows(pattern.len())
            .position(|window| window == pattern)
            .unwrap()
    }

    fn synthetic_pdf(field: &[u8], value: &[u8], widget: Option<&[u8]>) -> Vec<u8> {
        let mut bytes = b"%PDF-1.6\n".to_vec();
        let objects = [
            b"<< /Type /Catalog /Pages 2 0 R /AcroForm 3 0 R >>".as_slice(),
            b"<< /Type /Pages /Kids [] /Count 0 >>",
            b"<< /Fields [4 0 R] /SigFlags 3 >>",
            field,
            value,
            widget.unwrap_or(b"(Unused)"),
        ];
        let mut offsets = Vec::new();
        for (index, object) in objects.into_iter().enumerate() {
            offsets.push(bytes.len());
            writeln!(bytes, "{} 0 obj", index + 1).unwrap();
            bytes.extend_from_slice(object);
            bytes.extend_from_slice(b"\nendobj\n");
        }
        let xref = bytes.len();
        write!(bytes, "xref\n0 7\n0000000000 65535 f \n").unwrap();
        for offset in offsets {
            writeln!(bytes, "{offset:010} 00000 n ").unwrap();
        }
        writeln!(
            bytes,
            "trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF"
        )
        .unwrap();
        bytes
    }

    fn signature(extended: &[u8]) -> Vec<u8> {
        [
            b"<< /Type /Sig /Filter /Adobe.PPKLite /SubFilter /adbe.pkcs7.detached /ByteRange ["
                .as_slice(),
            PLACEHOLDER,
            b"] /Contents ",
            HEX,
            b" ",
            extended,
            b" >>",
        ]
        .concat()
    }

    fn signable(field: &[u8], extra: &[u8], widget: Option<&[u8]>) -> Vec<u8> {
        let mut bytes = synthetic_pdf(field, &signature(extra), widget);
        let gap = locate(&bytes, HEX);
        let second = gap + HEX.len();
        let last = bytes.len() - second;
        let at = locate(&bytes, PLACEHOLDER);
        let ranges = format!("0000000000 {gap:010} {second:010} {last:010}");
        bytes[at..at + PLACEHOLDER.len()].copy_from_slice(ranges.as_bytes());
        bytes
    }

    fn append_info(bytes: &mut Vec<u8>, previous: usize) {
        let info = bytes.len();
        bytes.extend_from_slice(b"7 0 obj\n<< /Subject (Later synthetic revision) >>\nendobj\n");
        let xref = bytes.len();
        writeln!(bytes, "xref\n7 1\n{info:010} 00000 n \ntrailer\n<< /Size 8 /Root 1 0 R /Info 7 0 R /Prev {previous} >>\nstartxref\n{xref}\n%%EOF").unwrap();
    }

    fn unsupported(bytes: &[u8]) -> bool {
        matches!(inspect(bytes).unwrap(), Inspection::Unsupported)
    }

    #[test]
    fn binds_exact_cms_hole_and_distinguishes_a_real_incremental_revision() {
        let mut bytes = signable(
            b"<< /FT /Sig /V 5 0 R >>",
            b"/Reason (Synthetic \\(example\\))",
            None,
        );
        let gap = locate(&bytes, HEX);
        let signed_end = bytes.len();
        let Inspection::Signed(records) = inspect(&bytes).unwrap() else {
            panic!("expected whole-file proof")
        };
        assert_eq!(records.len(), 1);
        let record = &records[0];
        assert!(record.entire_file);
        assert_eq!(record.cms, CMS);
        assert_eq!(record.first_length, gap as u64);
        assert_eq!(
            record.second_offset + record.second_length,
            signed_end as u64
        );
        let previous = terminal_index(&bytes).unwrap().0;
        append_info(&mut bytes, previous);
        let Inspection::Signed(records) = inspect(&bytes).unwrap() else {
            panic!("expected historic proof")
        };
        assert!(!records[0].entire_file);
        assert_eq!(
            records[0].second_offset + records[0].second_length,
            signed_end as u64
        );
    }

    #[test]
    fn orders_distinct_signatures_by_their_proven_saved_revisions() {
        let mut bytes = signable(b"<< /FT /Sig /V 5 0 R >>", b"", None);
        let prior_end = bytes.len();
        let previous = terminal_index(&bytes).unwrap().0;
        let form = bytes.len();
        bytes.extend_from_slice(b"3 0 obj\n<< /Fields [4 0 R 7 0 R] >>\nendobj\n");
        let field = bytes.len();
        bytes.extend_from_slice(b"7 0 obj\n<< /FT /Sig /V 8 0 R >>\nendobj\n");
        let sig = bytes.len();
        bytes.extend_from_slice(b"8 0 obj\n");
        bytes.extend_from_slice(&signature(b""));
        bytes.extend_from_slice(b"\nendobj\n");
        let xref = bytes.len();
        writeln!(bytes, "xref\n3 1\n{form:010} 00000 n \n7 2\n{field:010} 00000 n \n{sig:010} 00000 n \ntrailer\n<< /Size 9 /Root 1 0 R /Prev {previous} >>\nstartxref\n{xref}\n%%EOF").unwrap();
        let gap = sig + locate(&bytes[sig..], HEX);
        let tail = gap + HEX.len();
        let last = bytes.len() - tail;
        let at = sig + locate(&bytes[sig..], PLACEHOLDER);
        bytes[at..at + PLACEHOLDER.len()]
            .copy_from_slice(format!("0000000000 {gap:010} {tail:010} {last:010}").as_bytes());
        let Inspection::Signed(records) = inspect(&bytes).unwrap() else {
            panic!("expected both revisions")
        };
        assert_eq!(records.len(), 2);
        assert!(!records[0].entire_file);
        assert_eq!(
            records[0].second_offset + records[0].second_length,
            prior_end as u64
        );
        assert!(records[1].entire_file);
    }

    #[test]
    fn follows_inherited_signature_type_and_ignores_unreachable_values() {
        let field = b"<< /FT /Sig /Kids [6 0 R] >>";
        let child = b"<< /Parent 4 0 R /V 5 0 R >>";
        let bytes = signable(field, b"", Some(child));
        assert!(matches!(inspect(&bytes).unwrap(), Inspection::Signed(_)));
        let bytes = signable(b"<< /FT /Sig /V null >>", b"", None);
        assert!(matches!(inspect(&bytes).unwrap(), Inspection::Unsigned));
        let bytes = signable(field, b"", Some(b"<< /Parent 2 0 R /V 5 0 R >>"));
        assert!(unsupported(&bytes));
        let bytes = signable(field, b"", Some(b"<< /Parent 4 0 R /Kids [4 0 R] >>"));
        assert!(unsupported(&bytes));
    }

    #[test]
    fn counts_nested_fields_before_visiting_the_next_sibling() {
        let bytes = synthetic_pdf(
            b"<< /Kids [6 0 R] >>",
            b"<< /FT /Tx >>",
            Some(b"<< /Parent 4 0 R >>"),
        );
        let document = Document::load_mem(&bytes).unwrap();
        let mut walk = FieldWalk {
            document: &document,
            seen: (0..MAX_FIELDS - 2).map(|i| (i as u32 + 10, 0)).collect(),
            signatures: Vec::new(),
        };
        let fields = [Object::Reference((4, 0)), Object::Reference((5, 0))];
        assert!(walk.visit(&fields, None, false, false, 0).is_none());
        assert_eq!(walk.seen.len(), MAX_FIELDS);
    }

    #[test]
    fn refuses_excluded_bytes_outside_contents_wrong_filter_and_duplicate_keys() {
        let good = signable(b"<< /FT /Sig /V 5 0 R >>", b"", None);
        let mut changed = good.clone();
        let at = locate(&changed, b"/ByteRange [") + b"/ByteRange [".len() + 11;
        let gap = locate(&changed, HEX);
        changed[at..at + 10].copy_from_slice(format!("{:010}", gap - 1).as_bytes());
        assert!(unsupported(&changed));
        let mut changed = good;
        let at = locate(&changed, b"adbe.pkcs7.detached");
        changed[at] = b'x';
        assert!(unsupported(&changed));
        let alternate = signable(
            b"<< /FT /Sig /V 5 0 R >>",
            b"/Cont#65nts <3003020101>",
            None,
        );
        assert!(unsupported(&alternate));
        let duplicate_anchor = signable(b"<< /FT /Sig /V 5 0 R /#56 5 0 R >>", b"", None);
        assert!(unsupported(&duplicate_anchor));
    }

    #[test]
    fn refuses_appended_junk_or_rewritten_anchor_missing_in_signed_prefix() {
        let mut bytes = signable(b"<< /FT /Sig /V 5 0 R >>", b"", None);
        bytes.extend_from_slice(b" \t\n");
        assert!(unsupported(&bytes));
        let mut bytes = signable(b"<< /FT /Sig /V null >>", b"", None);
        let previous = terminal_index(&bytes).unwrap().0;
        let field = bytes.len();
        bytes.extend_from_slice(b"4 0 obj\n<< /FT /Sig /V 5 0 R >>\nendobj\n");
        let xref = bytes.len();
        writeln!(bytes, "xref\n4 1\n{field:010} 00000 n \ntrailer\n<< /Size 7 /Root 1 0 R /Prev {previous} >>\nstartxref\n{xref}\n%%EOF").unwrap();
        assert!(unsupported(&bytes));
    }

    #[test]
    fn classifies_removed_signature_fields_by_current_reachability_only() {
        let mut bytes = signable(b"<< /FT /Sig /V 5 0 R >>", b"", None);
        assert!(matches!(inspect(&bytes).unwrap(), Inspection::Signed(_)));
        let previous = terminal_index(&bytes).unwrap().0;
        let form = bytes.len();
        bytes.extend_from_slice(b"3 0 obj\n<< /Fields [] >>\nendobj\n");
        let xref = bytes.len();
        writeln!(bytes, "xref\n3 1\n{form:010} 00000 n \ntrailer\n<< /Size 7 /Root 1 0 R /Prev {previous} >>\nstartxref\n{xref}\n%%EOF").unwrap();
        assert!(matches!(inspect(&bytes).unwrap(), Inspection::Unsigned));
    }

    #[test]
    fn rejects_fake_object_headers_in_comments_and_invalid_stream_extent() {
        let mut bytes = signable(b"<< /FT /Sig /V 5 0 R >>", b"", None);
        let offset = locate(&bytes, b"5 0 obj");
        bytes[offset - 1] = b'%';
        assert!(unsupported(&bytes));
        let bytes = synthetic_pdf(
            b"<< /FT /Sig /V null >>",
            b"<< /Length 999 >>\nstream\nA\nendstream",
            None,
        );
        assert!(unsupported(&bytes));
        let bytes = synthetic_pdf(
            b"<< /FT /Sig /V null >>",
            b"<< /Type /Obj#53tm /Length 1 >>\nstream\nA\nendstream",
            None,
        );
        assert!(unsupported(&bytes));
    }

    #[test]
    fn trims_only_zero_padding_after_one_definite_der_sequence() {
        assert_eq!(der_without_padding(decode_hex(HEX).unwrap()).unwrap(), CMS);
        assert!(decode_hex(b"<123>").is_none());
        assert!(der_without_padding(decode_hex(b"<300302010101>").unwrap()).is_none());
        assert!(der_without_padding(decode_hex(b"<30800201010000>").unwrap()).is_none());
        assert!(der_without_padding(decode_hex(b"<308103020101>").unwrap()).is_none());
    }
}
