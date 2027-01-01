use super::select::picked_objects;
use super::{CmdError, InlineObject, Pos, Selection, Session};
use wordcraft_doc::Block;
use wordcraft_doc::edit::Fragment;

fn end_of(pos: &Pos) -> Pos {
    Pos { off: pos.off + wordcraft_doc::para::OBJ.len_utf8(), ..pos.clone() }
}

/// The objects selected together, in the order of the text; none when it is one or none.
fn together(s: &Session) -> Option<Vec<Pos>> {
    if s.also_selected.is_empty() {
        return None;
    }
    let mut picks = picked_objects(s);
    picks.sort();
    (picks.len() > 1).then_some(picks)
}

/// A copy of all the objects selected together, in one paragraph, so they are pasted as far
/// from each other as they are now.
pub(crate) fn copy_together(s: &mut Session) -> Option<Fragment> {
    let picks = together(s)?;
    let layout = s.layout();
    let places: Vec<_> = picks.iter().map(|p| layout.object(p, s.page_hint).map(|hit| (hit.page, hit.rect))).collect();
    let mut copies = picks.iter().map(|p| s.doc.copy_range(p, &end_of(p)));
    let mut all = copies.next()?;
    let Some(Block::Para(line)) = all.blocks.first_mut() else { return None };
    let lead = line.objects.first().and_then(InlineObject::frame).map(|(_, _, f)| f.clone());
    for (i, mut copy) in copies.enumerate() {
        let Some(Block::Para(mut next)) = copy.blocks.drain(..).next() else { continue };
        if let (Some(lead), Some(&Some((page, from))), Some(&Some((at, rect)))) = (&lead, places.first(), places.get(i + 1))
            && page == at
            && lead.wrap != wordcraft_doc::para::Wrap::Inline
            && let Some(f) = next.objects.first_mut().and_then(InlineObject::float_mut)
            && f.wrap != wordcraft_doc::para::Wrap::Inline
        {
            if lead.h_align.is_none() && f.h_align.is_none() {
                (f.h_rel, f.x) = (lead.h_rel, lead.x + rect.x - from.x);
            }
            if lead.v_align.is_none() && f.v_align.is_none() {
                (f.v_rel, f.y) = (lead.v_rel, lead.y + rect.y - from.y);
            }
        }
        line.append(next);
        all.parts.extend(copy.parts);
        all.media.extend(copy.media);
    }
    Some(s.doc.with_link_marks(all))
}

/// Delete all the objects selected together. False when it is one or none.
pub(crate) fn delete_together(s: &mut Session) -> Result<bool, CmdError> {
    let Some(picks) = together(s) else { return Ok(false) };
    s.also_selected.clear();
    // The last one first, so the places of the others hold.
    for pos in picks.iter().rev() {
        s.sel = Selection { anchor: pos.clone(), focus: end_of(pos) };
        crate::cmd::delete_selection_effect(s)?;
    }
    Ok(true)
}
