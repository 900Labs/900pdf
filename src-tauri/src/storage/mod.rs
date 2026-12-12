//! Storage layer for 900PDF — SQLite-backed persistence.
//!
//! This module aggregates all persistence concerns for the application:
//!
//! | Sub-module    | Responsibility |
//! |---------------|----------------|
//! | [`db`]          | Database initialization, connection setup, schema migrations |
//! | [`annotations`] | CRUD operations for user-created page annotations |
//! | [`bookmarks`]   | CRUD operations for user-created page bookmarks |
//! | [`settings`]    | Key-value application preferences store |
//!
//! All sub-modules share a single [`db::Database`] connection that is held in
//! [`crate::AppState`] behind a `Mutex`.  Functions in each sub-module accept
//! `&Database` rather than creating their own connections, ensuring that all
//! writes go through the same SQLite WAL journal.
//!
//! # Recent Files
//!
//! The `recent_files` table (schema in [`db`]) is managed directly by the
//! [`crate::commands::file`] command layer using raw SQL calls rather than a
//! dedicated module, because its logic is tightly coupled to the file-open
//! lifecycle.

use std::collections::BTreeMap;

use rusqlite::params;
use uuid::Uuid;

use crate::utils::error::AppResult;

pub mod annotations;
pub mod bookmarks;
pub mod db;
pub mod settings;

// Re-export the most commonly used types.
pub use annotations::{
    Annotation, AnnotationBounds, AnnotationInput, AnnotationType, AnnotationUpdate,
};
pub use bookmarks::Bookmark;
pub use db::Database;

// ─────────────────────────────────────────────────────────────────────────────
// Document-identity migration
// ─────────────────────────────────────────────────────────────────────────────

/// Migrates annotations and bookmarks from one `doc_id` to another when an
/// in-place page edit produces a new file with different bytes (and therefore a
/// new content-hash document id).
///
/// `index_map` is indexed by **new** page index.  `index_map[i] = Some(old)`
/// means new page `i` corresponds to old page `old`; `index_map[i] = None`
/// means new page `i` is a freshly inserted page with no prior identity.  Old
/// pages that have no surviving new slot (e.g. deleted pages) have their
/// annotations and bookmarks removed.
///
/// When a single old page maps to multiple new pages (e.g. page duplication),
/// the first new slot reuses the existing row (re-keyed) and each additional
/// slot is inserted as a copy with a fresh id.
pub fn migrate_doc_identity(
    db: &Database,
    old_doc_id: &str,
    new_doc_id: &str,
    index_map: &[Option<usize>],
) -> AppResult<()> {
    transfer_doc_identity(db, old_doc_id, new_doc_id, index_map, false)
}

/// Clone metadata when an identical copy of the previous PDF remains open.
pub(crate) fn fork_doc_identity(
    db: &Database,
    old_doc_id: &str,
    new_doc_id: &str,
    index_map: &[Option<usize>],
) -> AppResult<()> {
    transfer_doc_identity(db, old_doc_id, new_doc_id, index_map, true)
}

fn transfer_doc_identity(
    db: &Database,
    old_doc_id: &str,
    new_doc_id: &str,
    index_map: &[Option<usize>],
    keep_source: bool,
) -> AppResult<()> {
    if old_doc_id == new_doc_id {
        return Ok(());
    }

    let mut old_to_new: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (new_index, maybe_old) in index_map.iter().enumerate() {
        if let Some(old_index) = maybe_old {
            old_to_new.entry(*old_index).or_default().push(new_index);
        }
    }

    migrate_annotations_doc_identity(db, old_doc_id, new_doc_id, &old_to_new, keep_source)?;
    migrate_bookmarks_doc_identity(db, old_doc_id, new_doc_id, &old_to_new, keep_source)?;
    annotations::transfer_embedded_annotation_ids(db, old_doc_id, new_doc_id, keep_source)?;

    Ok(())
}

fn migrate_annotations_doc_identity(
    db: &Database,
    old_doc_id: &str,
    new_doc_id: &str,
    old_to_new: &BTreeMap<usize, Vec<usize>>,
    keep_source: bool,
) -> AppResult<()> {
    let mut stmt = db
        .conn
        .prepare("SELECT id, page_index FROM annotations WHERE doc_id = ?1")?;
    let rows: Vec<(String, u32)> = stmt
        .query_map(params![old_doc_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    for (annotation_id, old_page_u32) in rows {
        let old_page = old_page_u32 as usize;
        if keep_source {
            if let Some(positions) = old_to_new.get(&old_page) {
                for &page in positions {
                    copy_annotation_to(db, &annotation_id, new_doc_id, page as u32)?;
                }
            }
            continue;
        }
        match old_to_new.get(&old_page).map(Vec::as_slice) {
            None | Some([]) => {
                db.conn.execute(
                    "DELETE FROM annotations WHERE id = ?1",
                    params![annotation_id],
                )?;
                log::debug!(
                    "migrate_doc_identity: dropped annotation {} (old page {} deleted)",
                    annotation_id,
                    old_page
                );
            }
            Some(positions) => {
                let first = positions[0] as u32;
                db.conn.execute(
                    "UPDATE annotations SET doc_id = ?1, page_index = ?2 WHERE id = ?3",
                    params![new_doc_id, first, annotation_id],
                )?;
                for &extra in &positions[1..] {
                    copy_annotation_to(db, &annotation_id, new_doc_id, extra as u32)?;
                }
            }
        }
    }

    Ok(())
}

fn copy_annotation_to(
    db: &Database,
    source_id: &str,
    new_doc_id: &str,
    new_page: u32,
) -> AppResult<()> {
    let new_id = Uuid::new_v4().to_string();
    db.conn.execute(
        r#"
        INSERT INTO annotations (
            id, doc_id, page_index, annotation_type, status, color, content,
            bounds_x, bounds_y, bounds_width, bounds_height, created_at, updated_at, stroke
        )
        SELECT ?1, ?2, ?3, annotation_type, status, color, content,
               bounds_x, bounds_y, bounds_width, bounds_height, created_at, updated_at, stroke
        FROM annotations WHERE id = ?4
        "#,
        params![new_id, new_doc_id, new_page, source_id],
    )?;

    let mut stmt = db.conn.prepare(
        "SELECT author, content, created_at FROM annotation_replies WHERE annotation_id = ?1",
    )?;
    let replies: Vec<(String, String, String)> = stmt
        .query_map(params![source_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    for (author, content, created_at) in replies {
        let reply_id = Uuid::new_v4().to_string();
        db.conn.execute(
            r#"
            INSERT INTO annotation_replies (id, annotation_id, author, content, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5)
            "#,
            params![reply_id, new_id, author, content, created_at],
        )?;
    }

    Ok(())
}

fn migrate_bookmarks_doc_identity(
    db: &Database,
    old_doc_id: &str,
    new_doc_id: &str,
    old_to_new: &BTreeMap<usize, Vec<usize>>,
    keep_source: bool,
) -> AppResult<()> {
    let mut stmt = db
        .conn
        .prepare("SELECT id, page_index FROM bookmarks WHERE doc_id = ?1")?;
    let rows: Vec<(String, u32)> = stmt
        .query_map(params![old_doc_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    for (bookmark_id, old_page_u32) in rows {
        let old_page = old_page_u32 as usize;
        let positions = old_to_new.get(&old_page).map(Vec::as_slice);
        match positions {
            None | Some([]) if keep_source => {}
            None | Some([]) => {
                db.conn
                    .execute("DELETE FROM bookmarks WHERE id = ?1", params![bookmark_id])?;
                log::debug!(
                    "migrate_doc_identity: dropped bookmark {} (old page {} deleted)",
                    bookmark_id,
                    old_page
                );
            }
            Some(positions) => {
                let to_copy = if keep_source {
                    positions
                } else {
                    let first = positions[0] as u32;
                    db.conn.execute(
                        "UPDATE bookmarks SET doc_id = ?1, page_index = ?2 WHERE id = ?3",
                        params![new_doc_id, first, bookmark_id],
                    )?;
                    &positions[1..]
                };
                for &extra in to_copy {
                    let new_id = Uuid::new_v4().to_string();
                    db.conn.execute(
                        r#"
                        INSERT INTO bookmarks (id, doc_id, page_index, label, created_at)
                        SELECT ?1, ?2, ?3, label, created_at FROM bookmarks WHERE id = ?4
                        "#,
                        params![new_id, new_doc_id, extra as u32, bookmark_id],
                    )?;
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::annotations::{
        self, Annotation, AnnotationBounds, AnnotationStatus, AnnotationType,
    };
    use crate::storage::bookmarks;
    use rusqlite::Connection;

    fn in_memory_db() -> Database {
        let mut db = Database {
            conn: Connection::open_in_memory().expect("in-memory db should open"),
        };
        db.run_migrations().expect("migrations should run");
        db
    }

    fn sample_annotation(doc_id: &str, page_index: u32, color: &str) -> Annotation {
        Annotation {
            stroke: None,
            id: Uuid::new_v4().to_string(),
            doc_id: doc_id.to_string(),
            page_index,
            annotation_type: AnnotationType::Highlight,
            status: AnnotationStatus::Open,
            color: color.to_string(),
            content: Some(format!("note page {page_index}")),
            bounds: AnnotationBounds {
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
            },
            replies: Vec::new(),
            created_at: "2026-08-03T00:00:00Z".to_string(),
            updated_at: "2026-08-03T00:00:00Z".to_string(),
        }
    }

    fn annotation_pages(db: &Database, doc_id: &str) -> Vec<u32> {
        let mut pages = annotations::get_annotations(db, doc_id, None)
            .expect("annotations should load")
            .into_iter()
            .map(|annotation| annotation.page_index)
            .collect::<Vec<_>>();
        pages.sort_unstable();
        pages
    }

    fn bookmark_pages(db: &Database, doc_id: &str) -> Vec<u32> {
        let mut pages = bookmarks::get_bookmarks(db, doc_id)
            .expect("bookmarks should load")
            .into_iter()
            .map(|bookmark| bookmark.page_index)
            .collect::<Vec<_>>();
        pages.sort_unstable();
        pages
    }

    #[test]
    fn delete_pages_shifts_survivors_and_drops_deleted_page_rows() {
        let db = in_memory_db();
        let old = "old-doc";
        let new = "new-doc";
        for page in 0..3 {
            annotations::save_annotation(&db, &sample_annotation(old, page, "#FFFF00"))
                .expect("annotation should save");
            bookmarks::add_bookmark(&db, old, page, "label").expect("bookmark should save");
        }

        // Delete old page 1: survivors old 0, old 2 -> new 0, new 1.
        let index_map = vec![Some(0usize), Some(2usize)];
        migrate_doc_identity(&db, old, new, &index_map).expect("migration should succeed");

        assert!(annotations::get_annotations(&db, old, None)
            .unwrap()
            .is_empty());
        assert!(bookmarks::get_bookmarks(&db, old).unwrap().is_empty());

        assert_eq!(annotation_pages(&db, new), vec![0, 1]);
        assert_eq!(bookmark_pages(&db, new), vec![0, 1]);
        assert_eq!(
            annotations::get_annotations(&db, new, None).unwrap().len(),
            2
        );
    }

    #[test]
    fn reorder_pages_permutes_indices_under_new_doc_id() {
        let db = in_memory_db();
        let old = "old-doc";
        let new = "new-doc";
        for page in 0..3 {
            annotations::save_annotation(&db, &sample_annotation(old, page, "#FFFF00"))
                .expect("annotation should save");
        }

        // new_order = [2, 0, 1]: new page i was old page new_order[i].
        let index_map = vec![Some(2usize), Some(0usize), Some(1usize)];
        migrate_doc_identity(&db, old, new, &index_map).expect("migration should succeed");

        let by_new_page = annotations::get_annotations(&db, new, None)
            .expect("annotations should load")
            .into_iter()
            .map(|annotation| (annotation.page_index, annotation.content))
            .collect::<std::collections::BTreeMap<_, _>>();

        // old page 2 -> new 0, old page 0 -> new 1, old page 1 -> new 2.
        assert_eq!(
            by_new_page.get(&0).and_then(|c| c.as_deref()),
            Some("note page 2")
        );
        assert_eq!(
            by_new_page.get(&1).and_then(|c| c.as_deref()),
            Some("note page 0")
        );
        assert_eq!(
            by_new_page.get(&2).and_then(|c| c.as_deref()),
            Some("note page 1")
        );
    }

    #[test]
    fn identity_map_preserves_annotations_and_bookmarks_rekeyed() {
        let db = in_memory_db();
        let old = "old-doc";
        let new = "new-doc";
        for page in 0..3 {
            annotations::save_annotation(&db, &sample_annotation(old, page, "#aBcDeF"))
                .expect("annotation should save");
            bookmarks::add_bookmark(&db, old, page, "label").expect("bookmark should save");
        }

        // rotate/crop/direct-edit/redact: page count and order unchanged.
        let index_map = vec![Some(0usize), Some(1usize), Some(2usize)];
        migrate_doc_identity(&db, old, new, &index_map).expect("migration should succeed");

        assert_eq!(annotation_pages(&db, new), vec![0, 1, 2]);
        assert_eq!(bookmark_pages(&db, new), vec![0, 1, 2]);
        for annotation in annotations::get_annotations(&db, new, None).unwrap() {
            assert_eq!(annotation.doc_id, new);
            assert_eq!(annotation.color, "#aBcDeF");
        }
    }

    #[test]
    fn duplicate_pages_copies_rows_to_each_new_position() {
        let db = in_memory_db();
        let old = "old-doc";
        let new = "new-doc";
        annotations::save_annotation(&db, &sample_annotation(old, 1, "#FFFF00"))
            .expect("annotation should save");

        // Duplicate old page 1: new positions are 1 and 2.
        let index_map = vec![Some(0usize), Some(1usize), Some(1usize)];
        migrate_doc_identity(&db, old, new, &index_map).expect("migration should succeed");

        assert_eq!(annotation_pages(&db, new), vec![1, 2]);
    }

    #[test]
    fn migrate_doc_identity_is_noop_when_ids_match() {
        let db = in_memory_db();
        let doc = "same-doc";
        annotations::save_annotation(&db, &sample_annotation(doc, 0, "#FFFF00"))
            .expect("annotation should save");

        migrate_doc_identity(&db, doc, doc, &[Some(0usize)]).expect("noop migration");

        assert_eq!(annotation_pages(&db, doc), vec![0]);
    }
}
