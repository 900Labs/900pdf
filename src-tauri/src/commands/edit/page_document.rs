use std::collections::{BTreeMap, BTreeSet};

use lopdf::{dictionary, Dictionary, Document, Object, ObjectId};

use super::{map_lopdf_error, pdf_box_object, save_lopdf_document, LopdfSource};
use crate::commands::file::PendingOutput;
use crate::utils::error::{AppError, AppResult};

mod catalog_features;
mod form_copies;
mod page_labels;
use catalog_features::CatalogFeatures;

const INHERITED_PAGE_KEYS: [&str; 4] = ["Resources", "MediaBox", "CropBox", "Rotate"];
type OutputPage = (Option<u32>, ObjectId, Dictionary);

struct Source {
    path: String,
    document: Document,
    pages: BTreeMap<u32, ObjectId>,
    selected: BTreeSet<ObjectId>,
}

pub(super) struct PageDocument {
    sources: Vec<Source>,
    pages: Vec<(usize, Option<u32>, ObjectId, Dictionary)>,
    next_id: u32,
}

impl PageDocument {
    pub(super) fn new() -> Self {
        Self {
            sources: Vec::new(),
            pages: Vec::new(),
            next_id: 1,
        }
    }

    pub(super) fn load_source(&mut self, source: LopdfSource<'_>) -> AppResult<usize> {
        if let Some(index) = self
            .sources
            .iter()
            .position(|entry| entry.path == source.path())
        {
            return Ok(index);
        }
        self.add_source(source)
    }

    pub(super) fn add_source(&mut self, source: LopdfSource<'_>) -> AppResult<usize> {
        let mut document = source.load_for_write()?;
        document.renumber_objects_with(self.next_id);
        self.next_id = document.max_id + 1;
        let pages = document.get_pages();
        let index = self.sources.len();
        self.sources.push(Source {
            path: source.path().to_owned(),
            document,
            pages,
            selected: BTreeSet::new(),
        });
        Ok(index)
    }

    pub(super) fn source_page_count(&self, source_index: usize) -> u32 {
        self.sources[source_index].pages.len() as u32
    }

    pub(super) fn source_document(&self, source_index: usize) -> &Document {
        &self.sources[source_index].document
    }

    pub(super) fn push_page(&mut self, source_index: usize, page_number: u32) -> AppResult<()> {
        let source = &mut self.sources[source_index];
        let source_id = source.pages.get(&page_number).copied().ok_or_else(|| {
            AppError::InvalidInput(format!(
                "Page {} is out of range for '{}'",
                page_number, source.path
            ))
        })?;
        let page = materialize_page(&source.document, source_id)?;
        let output_id = if source.selected.insert(source_id) {
            source_id
        } else {
            // Local destinations for a duplicated page continue to address its first instance.
            self.new_object_id()
        };
        self.pages
            .push((source_index, Some(page_number), output_id, page));
        Ok(())
    }

    pub(super) fn push_blank_page(&mut self, width: f64, height: f64) {
        let id = self.new_object_id();
        self.pages.push((
            0,
            None,
            id,
            dictionary! {
                "Type" => "Page",
                "MediaBox" => pdf_box_object([0.0, 0.0, width, height]),
                "Resources" => dictionary! {},
            },
        ));
    }

    fn new_object_id(&mut self) -> ObjectId {
        let id = (self.next_id, 0);
        self.next_id += 1;
        id
    }

    pub(super) fn save(self, pending: PendingOutput<'_>) -> AppResult<usize> {
        let (mut output, page_count) = self.into_pdf()?;
        save_lopdf_document(&mut output, pending)?;
        Ok(page_count)
    }

    pub(super) fn into_pdf(self) -> AppResult<(Document, usize)> {
        if self.pages.is_empty() {
            return Err(AppError::InvalidInput(
                "No source pages were selected".to_string(),
            ));
        }

        let primary = &self.sources[0].document;
        let catalog_id = primary
            .trailer
            .get(b"Root")
            .and_then(Object::as_reference)
            .map_err(|error| {
                map_lopdf_error("Failed to read the document catalog reference", error)
            })?;
        let mut catalog = primary
            .catalog()
            .map_err(|error| map_lopdf_error("Failed to read the document catalog", error))?
            .clone();
        let mut names = primary
            .get_dict_in_dict(&catalog, b"Names")
            .cloned()
            .unwrap_or_default();
        let pages_id = catalog
            .get(b"Pages")
            .and_then(Object::as_reference)
            .map_err(|error| map_lopdf_error("Failed to read the page tree reference", error))?;

        let version = self
            .sources
            .iter()
            .flat_map(|source| {
                let document = &source.document;
                let catalog_version = document
                    .catalog()
                    .and_then(|catalog| catalog.get_deref(b"Version", document))
                    .and_then(Object::as_name)
                    .ok()
                    .and_then(|name| std::str::from_utf8(name).ok());
                [Some(document.version.as_str()), catalog_version]
                    .into_iter()
                    .flatten()
            })
            .fold("1.5", std::cmp::max);
        let mut output = Document::with_version(version);
        output.max_id = self.next_id - 1;
        output.trailer.set("Root", catalog_id);
        if let Ok(info) = primary.trailer.get(b"Info") {
            output.trailer.set("Info", info.clone());
        }

        let labels = page_labels::remap(&self.sources, &self.pages)?;
        if let Some(labels) = labels {
            catalog.set("PageLabels", labels);
        } else {
            catalog.remove(b"PageLabels");
        }
        let page_count = self.pages.len();
        let mut output_pages = self.pages;
        let mut kids = Vec::with_capacity(page_count);
        for (_, _, page_id, page) in &mut output_pages {
            page.set("Parent", pages_id);
            kids.push(Object::Reference(*page_id));
        }

        let mut named = BTreeMap::new();
        let mut outlines = Vec::new();
        let mut features = CatalogFeatures::default();
        let mut output_pages_by_source = vec![Vec::new(); self.sources.len()];
        for (index, page_number, id, page) in output_pages {
            output_pages_by_source[index].push((page_number, id, page));
        }
        for (index, mut source) in self.sources.into_iter().enumerate() {
            let source_pages = &mut output_pages_by_source[index];
            features.collect(
                &mut source.document,
                &source.selected,
                source_pages,
                &mut output,
            )?;
            let navigation = Navigation::new(&source);
            outlines.extend(read_outlines(&source.document, &navigation));
            for (name, destination) in &navigation.named {
                named
                    .entry(name.clone())
                    .or_insert_with(|| destination.clone());
            }
            if index == 0 {
                navigation.rewrite_open_action(&mut catalog);
                navigation.rewrite_dictionary(&mut catalog);
            }
            for (_, id, mut page) in source_pages.drain(..) {
                navigation.rewrite_dictionary(&mut page);
                output.objects.insert(id, page.into());
            }
            for (id, mut object) in source.document.objects {
                if matches!(
                    object.type_name(),
                    Ok(b"Page" | b"Pages" | b"Catalog" | b"Outlines")
                ) {
                    continue;
                }
                navigation.rewrite_object(&mut object);
                output.objects.insert(id, object);
            }
        }
        features.write(&output, &mut catalog)?;

        catalog.remove(b"Dests");
        names.remove(b"Dests");
        if !named.is_empty() {
            let pairs: Vec<_> = named
                .into_iter()
                .flat_map(|(name, destination)| [Object::string_literal(name), destination])
                .collect();
            names.set("Dests", dictionary! { "Names" => pairs });
        }
        if names.is_empty() {
            catalog.remove(b"Names");
        } else {
            catalog.set("Names", names);
        }

        catalog.remove(b"Outlines");
        if !outlines.is_empty() {
            let root = output.new_object_id();
            let children = write_outline_children(&mut output, root, outlines);
            let mut outline_root = dictionary! { "Type" => "Outlines" };
            children.set_links(&mut outline_root, false);
            output.objects.insert(root, outline_root.into());
            catalog.set("Outlines", root);
        }
        output.objects.insert(catalog_id, catalog.into());
        output.objects.insert(
            pages_id,
            dictionary! {
                "Type" => "Pages",
                "Count" => page_count as u32,
                "Kids" => kids,
            }
            .into(),
        );

        output.prune_objects();
        output.renumber_objects();
        output.compress();
        Ok((output, page_count))
    }
}

fn materialize_page(document: &Document, page_id: ObjectId) -> AppResult<Dictionary> {
    let mut page = document
        .get_dictionary(page_id)
        .map_err(|error| map_lopdf_error("Failed to read the selected page", error))?
        .clone();
    let mut parent_id = page.get(b"Parent").and_then(Object::as_reference);
    let mut visited = BTreeSet::from([page_id]);
    while let Ok(id) = parent_id {
        if !visited.insert(id) {
            break;
        }
        let parent = document
            .get_dictionary(id)
            .map_err(|error| map_lopdf_error("Failed to read inherited page attributes", error))?;
        for key in INHERITED_PAGE_KEYS {
            let has_value = page
                .get_deref(key.as_bytes(), document)
                .is_ok_and(|value| !matches!(value, Object::Null));
            if !has_value {
                if let Ok(value) = parent.get(key.as_bytes()) {
                    page.set(key, value.clone());
                }
            }
        }
        parent_id = parent.get(b"Parent").and_then(Object::as_reference);
    }
    Ok(page)
}

// A merged document has one destination name space. Resolve local links before combining sources
// so a name used by two PDFs still leads to the correct page in each PDF's links and outline.
struct Navigation {
    selected: BTreeSet<ObjectId>,
    named: BTreeMap<Vec<u8>, Object>,
    indirect: BTreeMap<ObjectId, Option<Object>>,
    removed_goto_actions: BTreeSet<ObjectId>,
}

impl Navigation {
    fn new(source: &Source) -> Self {
        let document = &source.document;
        let mut navigation = Self {
            selected: source.selected.clone(),
            named: BTreeMap::new(),
            indirect: BTreeMap::new(),
            removed_goto_actions: BTreeSet::new(),
        };
        for (&id, reference) in &document.objects {
            let Ok((_, object)) = document.dereference(reference) else {
                continue;
            };
            if let Some(destination) = explicit_destination(object) {
                let destination = navigation
                    .keeps_destination(destination)
                    .then(|| destination.clone());
                navigation.indirect.insert(id, destination);
            }
        }

        if let Ok(catalog) = document.catalog() {
            if let Ok(legacy) = document.get_dict_in_dict(catalog, b"Dests") {
                for (key, value) in legacy.iter() {
                    navigation.add_named(key, value);
                }
            }
            if let Ok(names) = document.get_dict_in_dict(catalog, b"Names") {
                if let Ok(destinations) = names.get(b"Dests") {
                    navigation.read_name_tree(document, destinations, &mut BTreeSet::new(), 0);
                }
            }
        }
        navigation.removed_goto_actions = document
            .objects
            .iter()
            .filter_map(|(&id, object)| {
                object
                    .as_dict()
                    .is_ok_and(|action| navigation.has_removed_goto(action))
                    .then_some(id)
            })
            .collect();
        navigation
    }

    fn add_named(&mut self, name: &[u8], destination: &Object) {
        let value = match destination {
            Object::Reference(id) => self.indirect.get(id).and_then(Option::as_ref),
            object => explicit_destination(object).filter(|value| self.keeps_destination(value)),
        };
        if let Some(value) = value {
            self.named.insert(name.to_vec(), value.clone());
        }
    }

    fn read_name_tree(
        &mut self,
        document: &Document,
        node: &Object,
        visited: &mut BTreeSet<ObjectId>,
        depth: usize,
    ) {
        if depth >= 64 {
            return;
        }
        let Ok((id, node)) = document.dereference(node) else {
            return;
        };
        if id.is_some_and(|id| !visited.insert(id)) {
            return;
        }
        let Ok(node) = node.as_dict() else { return };
        if let Ok(pairs) = node
            .get_deref(b"Names", document)
            .and_then(Object::as_array)
        {
            let (pairs, _) = pairs.as_chunks::<2>();
            for [name, destination] in pairs {
                if let Ok(name) = name.as_str() {
                    self.add_named(name, destination);
                }
            }
        }
        if let Ok(kids) = node.get_deref(b"Kids", document).and_then(Object::as_array) {
            for kid in kids {
                self.read_name_tree(document, kid, visited, depth + 1);
            }
        }
    }

    fn keeps_destination(&self, destination: &Object) -> bool {
        destination
            .as_array()
            .ok()
            .and_then(|array| array.first())
            .and_then(|page| page.as_reference().ok())
            .is_some_and(|page| self.selected.contains(&page))
    }

    fn destination<'a>(&'a self, destination: &'a Object) -> Option<&'a Object> {
        let resolved = match destination {
            Object::Reference(id) => self.indirect.get(id).and_then(Option::as_ref),
            Object::Name(name) | Object::String(name, _) => self.named.get(name),
            _ => None,
        };
        resolved.or_else(|| {
            explicit_destination(destination).filter(|value| self.keeps_destination(value))
        })
    }

    fn rewrite_open_action(&self, catalog: &mut Dictionary) {
        let Ok(action) = catalog.get_mut(b"OpenAction") else {
            return;
        };
        match action {
            Object::Dictionary(_) => {
                self.rewrite_object(action);
                if matches!(action, Object::Null) {
                    catalog.remove(b"OpenAction");
                }
            }
            Object::Reference(id) if self.removed_goto_actions.contains(id) => {
                catalog.remove(b"OpenAction");
            }
            _ => {
                if let Some(destination) = self.destination(action) {
                    *action = destination.clone();
                } else if !matches!(action, Object::Reference(id) if !self.indirect.contains_key(id))
                {
                    catalog.remove(b"OpenAction");
                }
            }
        }
    }

    fn rewrite_object(&self, object: &mut Object) {
        match object {
            Object::Dictionary(dictionary) if self.has_removed_goto(dictionary) => {
                *object = Object::Null;
            }
            Object::Dictionary(dictionary) => self.rewrite_dictionary(dictionary),
            Object::Array(array) => {
                for child in array {
                    self.rewrite_object(child);
                }
            }
            Object::Stream(stream) => self.rewrite_dictionary(&mut stream.dict),
            _ => {}
        }
    }

    fn rewrite_dictionary(&self, dictionary: &mut Dictionary) {
        if let Ok(dest) = dictionary.get_mut(b"Dest") {
            if let Some(resolved) = self.destination(dest) {
                *dest = resolved.clone();
            } else {
                dictionary.remove(b"Dest");
            }
        }
        if is_local_goto(dictionary) {
            if let Some(destination) = dictionary
                .get(b"D")
                .ok()
                .and_then(|dest| self.destination(dest))
            {
                dictionary.set("D", destination.clone());
            }
        }
        for (_, child) in dictionary.iter_mut() {
            self.rewrite_object(child);
        }
    }

    fn has_removed_goto(&self, action: &Dictionary) -> bool {
        is_local_goto(action)
            && action
                .get(b"D")
                .ok()
                .and_then(|dest| self.destination(dest))
                .is_none()
    }
}

fn explicit_destination(object: &Object) -> Option<&Object> {
    let candidate = match object {
        Object::Dictionary(dictionary) if !dictionary.has(b"S") => dictionary.get(b"D").ok()?,
        _ => object,
    };
    let array = candidate.as_array().ok()?;
    if array.len() >= 2 && array[0].as_reference().is_ok() && array[1].as_name().is_ok() {
        Some(candidate)
    } else {
        None
    }
}

fn is_local_goto(action: &Dictionary) -> bool {
    action
        .get(b"S")
        .and_then(Object::as_name)
        .is_ok_and(|name| name == b"GoTo")
}

struct OutlineItem {
    dictionary: Dictionary,
    children: Vec<OutlineItem>,
    closed: bool,
}

fn read_outlines(document: &Document, navigation: &Navigation) -> Vec<OutlineItem> {
    let Some(root) = document
        .catalog()
        .ok()
        .and_then(|catalog| document.get_dict_in_dict(catalog, b"Outlines").ok())
    else {
        return Vec::new();
    };
    read_outline_children(document, navigation, root, &mut BTreeSet::new(), 0)
}

fn read_outline_children(
    document: &Document,
    navigation: &Navigation,
    parent: &Dictionary,
    visited: &mut BTreeSet<ObjectId>,
    depth: usize,
) -> Vec<OutlineItem> {
    let mut children = Vec::new();
    if depth >= 64 {
        return children;
    }

    let mut next = parent.get(b"First").and_then(Object::as_reference);
    while let Ok(id) = next {
        if !visited.insert(id) {
            break;
        }
        let Ok(item) = document.get_dictionary(id) else {
            break;
        };
        next = item.get(b"Next").and_then(Object::as_reference);
        let descendants = read_outline_children(document, navigation, item, visited, depth + 1);
        let mut dictionary = item.clone();
        let targeted_removed_page = item
            .get(b"Dest")
            .is_ok_and(|dest| navigation.destination(dest).is_none());
        let action_for_removed_page = item
            .get_deref(b"A", document)
            .and_then(Object::as_dict)
            .is_ok_and(|action| navigation.has_removed_goto(action));
        if descendants.is_empty() && (targeted_removed_page || action_for_removed_page) {
            continue;
        }
        for key in [
            b"Parent".as_slice(),
            b"Prev",
            b"Next",
            b"First",
            b"Last",
            b"Count",
        ] {
            dictionary.remove(key);
        }
        if action_for_removed_page {
            dictionary.remove(b"A");
        }
        navigation.rewrite_dictionary(&mut dictionary);
        let closed = item
            .get(b"Count")
            .and_then(Object::as_i64)
            .is_ok_and(|count| count < 0);
        children.push(OutlineItem {
            dictionary,
            children: descendants,
            closed,
        });
    }
    children
}

struct OutlineChildren {
    first: ObjectId,
    last: ObjectId,
    visible_count: i64,
}

impl OutlineChildren {
    fn set_links(self, dictionary: &mut Dictionary, closed: bool) {
        dictionary.set("First", self.first);
        dictionary.set("Last", self.last);
        let count = if closed {
            -self.visible_count
        } else {
            self.visible_count
        };
        dictionary.set("Count", count);
    }
}

fn write_outline_children(
    output: &mut Document,
    parent: ObjectId,
    children: Vec<OutlineItem>,
) -> OutlineChildren {
    let ids: Vec<_> = (0..children.len())
        .map(|_| output.new_object_id())
        .collect();
    let mut visible_count = children.len() as i64;
    for (index, mut child) in children.into_iter().enumerate() {
        let id = ids[index];
        child.dictionary.set("Parent", parent);
        if index > 0 {
            child.dictionary.set("Prev", ids[index - 1]);
        }
        if let Some(&next) = ids.get(index + 1) {
            child.dictionary.set("Next", next);
        }
        if !child.children.is_empty() {
            let links = write_outline_children(output, id, child.children);
            if !child.closed {
                visible_count += links.visible_count;
            }
            links.set_links(&mut child.dictionary, child.closed);
        }
        output.objects.insert(id, child.dictionary.into());
    }
    OutlineChildren {
        first: ids[0],
        last: ids[ids.len() - 1],
        visible_count,
    }
}
