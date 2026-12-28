//! Carries the markup kept from a file ([`craft_wordmodel::kept`]) between the shared model and
//! WordCraft's. The format's reader and writer work on the shared model: without this, what the
//! reader kept is gone at the save, and the whole file is written from the model.
//!
//! The fingerprints are the shared model's both ways, so the writer compares like with like. The
//! paragraphs are new ones after each conversion, so the few entries that name a paragraph by its
//! `rev` follow it by its place in the document.

use std::collections::HashMap;

/// For one crate's model: the `rev` of every paragraph of a document, in document order.
macro_rules! paragraph_revs {
    ($name:ident, $model:ident) => {
        pub(crate) fn $name(doc: &$model::Document) -> Vec<u64> {
            fn walk(blocks: &$model::Blocks, out: &mut Vec<u64>) {
                for block in blocks {
                    match &**block {
                        $model::Block::Para(p) => out.push(p.rev),
                        $model::Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).for_each(|c| walk(&c.blocks, out)),
                    }
                }
            }
            let mut out = Vec::new();
            walk(&doc.body, &mut out);
            doc.parts.values().for_each(|part| walk(&part.blocks, &mut out));
            out
        }
    };
}

paragraph_revs!(shared_revs, craft_wordmodel);
paragraph_revs!(app_revs, wordcraft_doc);

/// What one crate's model keeps, as the other's; `$revs` gives the paragraphs' revs before and after.
macro_rules! convert_kept {
    ($name:ident, $from:ident, $to:ident) => {
        pub(crate) fn $name(kept: &$from::kept::Kept, revs: impl FnOnce() -> (Vec<u64>, Vec<u64>)) -> $to::kept::Kept {
            let Some(k) = kept.get() else { return Default::default() };
            let mut k = k.clone();
            if !k.twin_wraps.is_empty() {
                let (before, after) = revs();
                let moved: HashMap<u64, u64> = if before.len() == after.len() { before.into_iter().zip(after).collect() } else { HashMap::new() };
                k.twin_wraps = k.twin_wraps.into_iter().filter_map(|((fp, rev), w)| Some(((fp, *moved.get(&rev)?), w))).collect();
            }
            $to::kept::Kept::new($to::kept::KeptXml {
                format: k.format,
                paras: k.paras,
                tables: k.tables,
                pending_tables: k.pending_tables,
                wraps: k.wraps,
                pending_wraps: k.pending_wraps,
                twin_wraps: k.twin_wraps,
                table_wraps: k.table_wraps,
                pending_table_wraps: k.pending_table_wraps,
                indexes: k.indexes,
                pending_indexes: k.pending_indexes,
                groups: k.groups,
                pending_groups: k.pending_groups,
                story_fps: k.story_fps,
                comment_fps: k.comment_fps,
                defs: k.defs,
                pending: k.pending,
                bytes: k.bytes,
                order: k.order,
                files: k.files,
                style_prints: k.style_prints,
                style_ids: k.style_ids,
                pages_fp: k.pages_fp,
                section_masters: k.section_masters,
            })
        }
    };
}

convert_kept!(from_shared, craft_wordmodel, wordcraft_doc);
convert_kept!(to_shared, wordcraft_doc, craft_wordmodel);
