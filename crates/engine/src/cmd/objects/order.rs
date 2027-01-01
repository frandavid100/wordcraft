//! Stacking order: which floating object is drawn over which.

use std::collections::HashMap;

use super::select::{FROZEN, edit_float, has_placeable, object_selection, picked_objects};
use super::{CmdError, CmdResult, InlineObject, Pos, Session, StoryRef, Value, json, p};

/// Where the stacking orders (`relativeHeight`) Word gives its own objects start.
const FIRST_Z: u32 = 251_658_240;

/// Where the selected objects can go in the stacking order of their page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OrderMoves {
    /// Something is drawn over one of them.
    pub up: bool,
    /// Something is drawn under one of them.
    pub down: bool,
}

/// The floating objects of a page that share a layer, bottom first.
struct Layer {
    page: usize,
    /// Each object, the area it covers, and its stacking order (0: none).
    objects: Vec<(Pos, wordcraft_geom::Rect, u32)>,
}

/// The objects drawn in the same layer as the one at `pos` on its page: those behind the text and
/// those over it never mix. In a header or footer, those of its paragraph, which are the ones
/// layout stacks there.
fn layer_of(s: &mut Session, pos: &Pos) -> Option<Layer> {
    let layout = s.layout();
    let page = layout.object(pos, s.page_hint)?.page;
    let under = object(s, pos)?.frame()?.2.is_under();
    let pg = layout.pages.get(page)?;
    let mut seen = std::collections::HashSet::new();
    let mut objects = Vec::new();
    for it in pg.items.iter().chain(&pg.header).chain(&pg.footer) {
        let wordcraft_layout::Placed::Object { rect, spin, story, path, off, .. } = it else { continue };
        if *story != pos.story || (pos.story != StoryRef::Body && *path != pos.path) {
            continue;
        }
        let at = Pos { story: *story, path: path.clone(), off: *off };
        let Some((_, _, float)) = object(s, &at).filter(|o| o.is_floating()).and_then(InlineObject::frame) else { continue };
        if float.is_under() == under && seen.insert(at.clone()) {
            objects.push((at, spin.bounds(*rect), float.z));
        }
    }
    Some(Layer { page, objects })
}

fn object<'a>(s: &'a Session, pos: &Pos) -> Option<&'a InlineObject> {
    s.doc.para_at(pos)?.object_at(pos.off)
}

/// Give each of `objects` its order in `slots`; those that have it already stay as they are.
fn write(s: &mut Session, slots: &[u32], objects: &[(Pos, wordcraft_geom::Rect, u32)]) -> Result<(), CmdError> {
    for ((pos, _, old), z) in objects.iter().zip(slots) {
        if old != z {
            edit_float(s, pos, |f| f.z = *z)?;
        }
    }
    Ok(())
}

/// The stacking orders `layer` is drawn with, each higher than the one below. Objects that have
/// none, or the same as another, get one between their neighbours'.
fn slots(layer: &Layer) -> Vec<u32> {
    let first = layer.objects.first().map_or(0, |(_, _, z)| *z);
    let mut last = if first == 0 { FIRST_Z } else { first - 1 };
    let mut out = Vec::with_capacity(layer.objects.len());
    for (_, _, z) in &layer.objects {
        last = (*z).max(last.saturating_add(1));
        out.push(last);
    }
    // One less than the most: a file's orders are kept one higher than it has them.
    if last >= u32::MAX - 1 { (FIRST_Z..).skip(1).take(out.len()).collect() } else { out }
}

/// Keep apart the orders of the objects drawn with the one at `pos`, so every reader stacks them
/// as they are drawn now. Objects without any need none while only `picks` are there.
pub(super) fn settle(s: &mut Session, pos: &Pos, picks: &[Pos]) -> Result<(), CmdError> {
    s.touch();
    if let Some(layer) = layer_of(s, pos)
        && (layer.objects.iter().any(|(_, _, z)| *z > 0) || (!picks.is_empty() && layer.objects.iter().any(|(p, _, _)| !picks.contains(p))))
    {
        write(s, &slots(&layer), &layer.objects)?;
        s.touch();
    }
    Ok(())
}

/// `positions` as they are drawn, bottom first.
pub(super) fn drawn_order(s: &mut Session, positions: &[Pos]) -> Vec<Pos> {
    let layout = s.layout();
    let Some(page) = positions.first().and_then(|p| layout.object(p, s.page_hint)).and_then(|hit| layout.pages.get(hit.page)) else {
        return positions.to_vec();
    };
    let mut turn: HashMap<Pos, usize> = HashMap::new();
    for (i, it) in page.items.iter().chain(&page.header).chain(&page.footer).enumerate() {
        if let wordcraft_layout::Placed::Object { story, path, off, .. } = it {
            turn.entry(Pos { story: *story, path: path.clone(), off: *off }).or_insert(i);
        }
    }
    let mut out = positions.to_vec();
    out.sort_by_key(|p| turn.get(p).copied().unwrap_or(usize::MAX));
    out
}

/// The layer of the selected objects and which of it they are. They must share one.
fn picked_layer(s: &mut Session) -> Result<(Layer, Vec<bool>), CmdError> {
    if let Some(why) = has_placeable(s) {
        return Err(CmdError::Disabled(why.into()));
    }
    let picks = match picked_objects(s) {
        picks if picks.is_empty() => super::selected(s).map(|(p, _)| vec![p]).unwrap_or_default(),
        picks => picks,
    };
    let first = picks.first().ok_or_else(|| CmdError::Disabled("select a picture or shape first".into()))?;
    for pos in &picks {
        match object(s, pos) {
            Some(InlineObject::Graphic { .. }) => return Err(CmdError::Disabled(FROZEN.into())),
            Some(o) if o.is_floating() => {}
            _ => return Err(CmdError::Disabled("objects in line with text have no order: choose a text wrapping for them first".into())),
        }
    }
    let layer = layer_of(s, first).ok_or_else(|| CmdError::Failed("the object isn't laid out".into()))?;
    let marks: Vec<bool> = layer.objects.iter().map(|(p, _, _)| picks.contains(p)).collect();
    if marks.iter().filter(|m| **m).count() != picks.len() {
        return Err(CmdError::Disabled("objects on different pages, or behind and in front of the text, aren't ordered together".into()));
    }
    Ok((layer, marks))
}

/// Where the selected objects can go: what the commands of a menu can do now.
pub fn order_moves(s: &mut Session) -> OrderMoves {
    if crate::cmd::protect::enforced(&s.doc) {
        return OrderMoves::default();
    }
    let Ok((_, marks)) = picked_layer(s) else { return OrderMoves::default() };
    let (first, last) = (marks.iter().position(|m| *m), marks.iter().rposition(|m| *m));
    OrderMoves { up: first.is_some_and(|i| marks.iter().skip(i).any(|m| !m)), down: last.is_some_and(|i| marks.iter().take(i).any(|m| !m)) }
}

/// Bring to Front, Bring Forward, Send Backward and Send to Back among the objects of the page.
/// One step goes past the next object that touches them, so it always shows; with none, past the
/// next one. Several objects stay in their order.
pub(super) fn order(s: &mut Session, v: &Value) -> CmdResult {
    let to = p::str(v, "to").unwrap_or("front");
    let (up, all) = match to {
        "front" => (true, true),
        "forward" => (true, false),
        "backward" => (false, false),
        "back" => (false, true),
        _ => return Err(CmdError::Params("`to` is front, forward, backward or back".into())),
    };
    let (mut layer, mut marks) = picked_layer(s)?;
    let slots = slots(&layer);
    // Going down is going up in the list turned round.
    if !up {
        layer.objects.reverse();
        marks.reverse();
    }
    let (Some(first), Some(last)) = (marks.iter().position(|m| *m), marks.iter().rposition(|m| *m)) else {
        return Err(CmdError::Failed("the object isn't laid out".into()));
    };
    let touches = |i: usize| {
        let area = layer.objects.get(i).map(|(_, r, _)| *r);
        layer.objects.iter().zip(&marks).any(|((_, r, _), m)| *m && area.is_some_and(|a| overlap(&a, r)))
    };
    let others = |from: usize| (from..marks.len()).filter(|i| marks.get(*i) == Some(&false));
    let past = if all {
        others(first).next_back()
    } else {
        others(last).find(|i| touches(*i)).or_else(|| others(last).next()).or_else(|| others(first).next_back())
    };
    let Some(past) = past else {
        return Err(CmdError::Disabled(if up { "nothing is over it" } else { "nothing is under it" }.into()));
    };
    let (mut before, mut picked, mut after) = (Vec::new(), Vec::new(), Vec::new());
    for (i, (o, m)) in std::mem::take(&mut layer.objects).into_iter().zip(&marks).enumerate() {
        match (*m, i <= past) {
            (true, _) => picked.push(o),
            (_, true) => before.push(o),
            _ => after.push(o),
        }
    }
    before.append(&mut picked);
    before.append(&mut after);
    if !up {
        before.reverse();
    }
    write(s, &slots, &before)?;
    s.touch();
    s.page_hint = layer.page;
    let pos = object_selection(s).map(|(p, _)| crate::cmd::pos_json(&p));
    Ok(json!({"pos": pos}))
}

fn overlap(a: &wordcraft_geom::Rect, b: &wordcraft_geom::Rect) -> bool {
    // A level line has no height, and still covers something.
    let room = 0.5;
    a.x < b.right() + room && b.x < a.right() + room && a.y < b.bottom() + room && b.y < a.bottom() + room
}
