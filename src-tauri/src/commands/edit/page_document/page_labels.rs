use std::collections::{BTreeMap, BTreeSet};

use lopdf::{dictionary, Dictionary, Object, ObjectId};

use super::Source;
use crate::utils::error::{AppError, AppResult};

fn invalid() -> AppError {
    AppError::InvalidInput("Cannot edit a PDF with malformed or unsupported page labels".into())
}

/// Resolve each original page label into a fresh output range, preserving numbering
/// even when the pages come from different sources or are reordered or duplicated.
pub(super) fn remap(
    sources: &[Source],
    pages: &[(usize, Option<u32>, ObjectId, Dictionary)],
) -> AppResult<Option<Dictionary>> {
    let mut ranges = Vec::with_capacity(sources.len());
    for source in sources {
        let mut entries = BTreeMap::new();
        let catalog = source.document.catalog().map_err(|_| invalid())?;
        if let Ok(root) = catalog.get(b"PageLabels") {
            read_tree(source, root, &mut entries, &mut BTreeSet::new(), 0)?;
            if !entries.contains_key(&0) {
                return Err(invalid());
            }
        }
        ranges.push(entries);
    }
    if ranges.iter().all(BTreeMap::is_empty) {
        return Ok(None);
    }
    let mut nums = Vec::new();
    let mut previous: Option<Dictionary> = None;
    for (output_index, (source_index, page_number, _, _)) in pages.iter().enumerate() {
        let source_page = page_number.map(|n| n - 1);
        let mut label = dictionary! { "S" => "D", "St" => (output_index + 1) as i64 };
        if let Some(page) = source_page {
            if let Some((&start, template)) = ranges[*source_index].range(..=page).next_back() {
                label = template.clone();
                if label.has(b"S") {
                    let first = label.get(b"St").and_then(Object::as_i64).unwrap_or(1);
                    let number = first
                        .checked_add(i64::from(page - start))
                        .ok_or_else(invalid)?;
                    label.set("St", number);
                }
            } else {
                label.set("St", i64::from(page) + 1);
            }
        }
        if !label.has(b"S") {
            label.remove(b"St");
        }
        let continuous = previous.as_ref().is_some_and(|prior| {
            let same_format = prior.get(b"S").ok() == label.get(b"S").ok()
                && prior.get(b"P").ok() == label.get(b"P").ok();
            same_format
                && if label.has(b"S") {
                    prior
                        .get(b"St")
                        .and_then(Object::as_i64)
                        .ok()
                        .and_then(|n| n.checked_add(1))
                        == label.get(b"St").and_then(Object::as_i64).ok()
                } else {
                    true
                }
        });
        if !continuous {
            nums.push(Object::Integer(output_index as i64));
            nums.push(Object::Dictionary(label.clone()));
        }
        previous = Some(label);
    }
    Ok(Some(dictionary! { "Nums" => nums }))
}

fn read_tree(
    source: &Source,
    node: &Object,
    entries: &mut BTreeMap<u32, Dictionary>,
    visited: &mut BTreeSet<ObjectId>,
    depth: usize,
) -> AppResult<()> {
    let (id, object) = source.document.dereference(node).map_err(|_| invalid())?;
    if depth >= 64 || id.is_some_and(|id| !visited.insert(id)) {
        return Err(invalid());
    }
    let dict = object.as_dict().map_err(|_| invalid())?;
    match (dict.get(b"Nums"), dict.get(b"Kids")) {
        (Ok(nums), Err(_)) => {
            let nums = source
                .document
                .dereference(nums)
                .map_err(|_| invalid())?
                .1
                .as_array()
                .map_err(|_| invalid())?;
            let (pairs, remainder) = nums.as_chunks::<2>();
            if !remainder.is_empty() {
                return Err(invalid());
            }
            for [index, label] in pairs {
                let index = index.as_i64().map_err(|_| invalid())?;
                let index = u32::try_from(index).map_err(|_| invalid())?;
                if index as usize >= source.pages.len() {
                    return Err(invalid());
                }
                let label = source
                    .document
                    .dereference(label)
                    .map_err(|_| invalid())?
                    .1
                    .as_dict()
                    .map_err(|_| invalid())?;
                let mut clean = Dictionary::new();
                if let Ok(style) = label.get(b"S") {
                    let style = source
                        .document
                        .dereference(style)
                        .map_err(|_| invalid())?
                        .1
                        .as_name()
                        .map_err(|_| invalid())?;
                    if ![b"D".as_slice(), b"R", b"r", b"A", b"a"].contains(&style) {
                        return Err(invalid());
                    }
                    clean.set("S", Object::Name(style.to_vec()));
                }
                if let Ok(prefix) = label.get(b"P") {
                    let prefix = source
                        .document
                        .dereference(prefix)
                        .map_err(|_| invalid())?
                        .1;
                    let bytes = prefix.as_str().map_err(|_| invalid())?;
                    if !bytes.is_empty() {
                        clean.set("P", Object::string_literal(bytes.to_vec()));
                    }
                }
                if let Ok(start) = label.get(b"St") {
                    let start = source
                        .document
                        .dereference(start)
                        .map_err(|_| invalid())?
                        .1
                        .as_i64()
                        .map_err(|_| invalid())?;
                    if start < 1 {
                        return Err(invalid());
                    }
                    clean.set("St", start);
                }
                if entries
                    .keys()
                    .next_back()
                    .is_some_and(|last| *last >= index)
                {
                    return Err(invalid());
                }
                if entries.insert(index, clean).is_some() {
                    return Err(invalid());
                }
            }
        }
        (Err(_), Ok(kids)) => {
            let kids = source
                .document
                .dereference(kids)
                .map_err(|_| invalid())?
                .1
                .as_array()
                .map_err(|_| invalid())?;
            if kids.is_empty() {
                return Err(invalid());
            }
            for kid in kids {
                read_tree(source, kid, entries, visited, depth + 1)?;
            }
        }
        _ => return Err(invalid()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::Document;

    #[test]
    fn thousand_contiguous_labels_use_one_range() {
        let mut document = Document::with_version("1.5");
        let root = document.add_object(dictionary! {
            "Type" => "Catalog",
            "PageLabels" => dictionary! { "Nums" => vec![Object::Integer(0), dictionary! { "S" => "D", "P" => Object::string_literal("Page-") }.into()] },
        });
        document.trailer.set("Root", root);
        let source = Source {
            path: "test.pdf".into(),
            document,
            pages: (1..=1000).map(|n| (n, (n + 10, 0))).collect(),
            selected: BTreeSet::new(),
        };
        let pages: Vec<_> = (1..=1000)
            .map(|n| (0, Some(n), (n + 10, 0), Dictionary::new()))
            .collect();
        let labels = remap(&[source], &pages).unwrap().unwrap();
        assert_eq!(labels.get(b"Nums").unwrap().as_array().unwrap().len(), 2);
    }
}
