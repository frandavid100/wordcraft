//! The cells a command changes are no longer as Word laid them out
//! ([`wordcraft_doc::props::CellProps::laid`]), so their columns fit their words again.

use std::collections::HashSet;
use std::sync::Arc;

use wordcraft_doc::{Block, Blocks, Document};

/// Unmarks the cells of `doc` whose content isn't what it was in `before`. Blocks both share are
/// the same content, so only the tables a command touched are looked at.
pub(super) fn unmark_changed(before: &Document, doc: &mut Document) {
    unmark_story(&before.body, &mut doc.body);
    for (id, part) in &mut doc.parts {
        if let Some(old) = before.parts.get(id) {
            unmark_story(&old.blocks, &mut part.blocks);
        }
    }
}

/// As [`unmark_changed`], for the blocks of one story.
fn unmark_story(before: &Blocks, blocks: &mut Blocks) {
    let same = before.iter().zip(blocks.iter()).take_while(|(a, b)| Arc::ptr_eq(a, b)).count();
    let end = before.iter().rev().zip(blocks.iter().rev()).take_while(|(a, b)| Arc::ptr_eq(a, b)).count();
    let old = before.get(same..before.len().saturating_sub(end)).unwrap_or_default();
    let changed = same..blocks.len().saturating_sub(end);
    if !blocks.get(changed.clone()).unwrap_or_default().iter().any(|b| b.as_table().is_some()) {
        return;
    }
    let mut kept = HashSet::new();
    old.iter().for_each(|b| note(b, &mut kept));
    for (i, b) in blocks.iter_mut().enumerate().skip(changed.start).take(changed.len()) {
        unmark(b, before.get(i).map(|b| &**b), &kept);
    }
}

/// Notes the blocks in the cells of `block`, by address.
fn note(block: &Block, kept: &mut HashSet<*const Block>) {
    let Block::Table(t) = block else { return };
    for b in t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks) {
        kept.insert(Arc::as_ptr(b));
        note(b, kept);
    }
}

fn unmark(block: &mut Arc<Block>, before: Option<&Block>, kept: &HashSet<*const Block>) {
    let Block::Table(t) = &**block else { return };
    let old = |r: usize, c: usize| before.and_then(Block::as_table)?.rows.get(r)?.cells.get(c);
    let mut cells = Vec::new();
    for (r, row) in t.rows.iter().enumerate() {
        for (c, cell) in row.cells.iter().enumerate() {
            let as_it_was = cell.blocks.iter().all(|b| kept.contains(&Arc::as_ptr(b))) || old(r, c).is_some_and(|o| o.blocks == cell.blocks);
            if !as_it_was && (cell.props.laid.is_some() || cell.blocks.iter().any(|b| b.as_table().is_some())) {
                cells.push((r, c));
            }
        }
    }
    if cells.is_empty() {
        return;
    }
    let Block::Table(t) = Arc::make_mut(block) else { return };
    for (r, c) in cells {
        let Some(cell) = t.rows.get_mut(r).and_then(|row| row.cells.get_mut(c)) else { continue };
        cell.props.laid = None;
        for (i, b) in cell.blocks.iter_mut().enumerate() {
            unmark(b, old(r, c).and_then(|o| o.blocks.get(i)).map(|b| &**b), kept);
        }
    }
}
