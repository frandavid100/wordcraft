use super::arrange::{MAX_OFFSET, move_object, unalign};
use super::select::{FROZEN, INK_GROUP, edit_float, holds_ink, movable_story, object_ref, object_selection, picked_objects, selected, shown_members};
use super::{CmdError, CmdResult, Float, InlineObject, Pos, Selection, Session, Spin, Value, Wrap, json, sel_result};

/// Add objects to the selection (Shift+click): the first one is selected if no object is yet;
/// one already selected is taken out again.
pub(super) fn add_object(s: &mut Session, v: &Value) -> CmdResult {
    let mut items: Vec<Value> = match v.get("objects").and_then(Value::as_array) {
        Some(a) => a.iter().take(1000).cloned().collect(),
        None => Vec::new(),
    };
    if let Some(p) = v.get("pos") {
        items.push(p.clone());
    }
    if let Some(i) = v.get("index") {
        items.push(i.clone());
    }
    if items.is_empty() {
        return Err(CmdError::Params("`pos`, `index` or `objects` required".into()));
    }
    for it in &items {
        let pos = object_ref(s, it)?;
        match object_selection(s).map(|(p, _)| p) {
            None => {
                s.also_selected.clear();
                s.sel = Selection { anchor: pos.clone(), focus: Pos { off: pos.off + wordcraft_doc::para::OBJ.len_utf8(), ..pos } };
            }
            Some(first) if first == pos => {}
            Some(_) => {
                if let Some(i) = s.also_selected.iter().position(|p| *p == pos) {
                    s.also_selected.remove(i);
                } else {
                    s.also_selected.push(pos);
                }
            }
        }
    }
    Ok(json!({"selected": picked_objects(s).iter().map(crate::cmd::pos_json).collect::<Vec<_>>()}))
}

/// Put each of the objects back at its place on `page`, where the text moving around them took
/// them from it. What keeps one off the edge of the paper still does.
fn hold(s: &mut Session, page: usize, objects: &[(Pos, f32, f32)]) -> Result<(), CmdError> {
    let float =
        |s: &Session, pos: &Pos| s.doc.para_at(pos).and_then(|p| p.object_at(pos.off)).and_then(InlineObject::frame).map(|(_, _, f)| f.clone());
    let before: Vec<Option<Float>> = objects.iter().map(|(pos, ..)| float(s, pos)).collect();
    for turn in 0..4 {
        s.touch();
        let layout = s.layout();
        let mut moved = false;
        for (pos, x, y) in objects {
            let Some(hit) = layout.object(pos, page).filter(|hit| hit.page == page) else { continue };
            let (dx, dy) = (x - hit.rect.x, y - hit.rect.y);
            if dx.abs() > 0.5 || dy.abs() > 0.5 {
                moved = true;
                edit_float(s, pos, |f| {
                    // What its paragraph doesn't let it keep, one past the foot of the paper or
                    // one that pushes its own paragraph, it keeps from the page.
                    if turn > 1 && dy.abs() > 0.5 && f.v_align.is_none() {
                        (f.v_rel, f.y) = (wordcraft_doc::para::Anchor::Page, y.clamp(-MAX_OFFSET, MAX_OFFSET));
                        return;
                    }
                    if f.h_align.is_none() {
                        f.x = (f.x + dx).clamp(-MAX_OFFSET, MAX_OFFSET);
                    }
                    if f.v_align.is_none() {
                        f.y = (f.y + dy).clamp(-MAX_OFFSET, MAX_OFFSET);
                    }
                })?;
            }
        }
        if !moved {
            break;
        }
    }
    s.touch();
    // Nearly there is better than on another page, where their paragraph can go with the change.
    let layout = s.layout();
    if objects.iter().any(|(pos, ..)| layout.object(pos, page).is_none_or(|hit| hit.page != page)) {
        for ((pos, ..), old) in objects.iter().zip(before) {
            if let Some(old) = old {
                edit_float(s, pos, |f| *f = old.clone())?;
            }
        }
        s.touch();
    }
    Ok(())
}

/// Group the selected objects (Layout › Arrange › Group): one floating group object, anchored
/// where the first of them was, in the box around them all; they keep their places and sizes.
/// A group among them is merged in (its members join the new group).
pub(super) fn group(s: &mut Session, _: &Value) -> CmdResult {
    use wordcraft_doc::para::GroupChild;
    let mut picks = picked_objects(s);
    if picks.len() < 2 {
        return Err(CmdError::Disabled("select two or more pictures or shapes first".into()));
    }
    picks.sort();
    // Among other objects, each gets an order of its own, which the group can then take.
    for pos in &picks {
        super::order::settle(s, pos, &picks)?;
    }
    // As they are drawn, so the group's members cover each other as before.
    let drawn = super::order::drawn_order(s, &picks);
    let layout = s.layout();
    let mut found = Vec::new();
    let story = picks.first().cloned().map(|p| p.story).ok_or_else(|| CmdError::Failed("nothing to group".into()))?;
    if picks.iter().any(|p| p.story != story) {
        return Err(CmdError::Disabled("objects in different stories (body, header, footer) can't be grouped".into()));
    }
    for pos in &drawn {
        if pos.path.depth() > 0 || !movable_story(s, pos.story) {
            return Err(CmdError::Disabled("only objects in the body text, headers and footers (not in tables) can be grouped".into()));
        }
        let obj = s.doc.para_at(pos).and_then(|p| p.object_at(pos.off)).cloned().ok_or_else(|| CmdError::Failed("object vanished".into()))?;
        if matches!(obj, InlineObject::Graphic { .. }) {
            return Err(CmdError::Disabled(FROZEN.into()));
        }
        if obj.is_canvas() {
            return Err(CmdError::Disabled("a drawing canvas can't be grouped".into()));
        }
        if !obj.is_floating() {
            return Err(CmdError::Disabled("objects in line with text can't be grouped: choose a text wrapping for them first".into()));
        }
        let hit = layout.object(pos, s.page_hint).ok_or_else(|| CmdError::Failed("the object isn't laid out".into()))?;
        found.push((obj, hit));
    }
    let page = found.first().map(|(_, h)| h.page).unwrap_or(0);
    if found.iter().any(|(_, h)| h.page != page) {
        return Err(CmdError::Disabled("objects on different pages can't be grouped".into()));
    }
    // The members as they show on the page: each one's unturned frame and turn (a group among
    // them gives its members, its turn taken into theirs).
    let mut shown: Vec<([f32; 4], Spin, &InlineObject)> = Vec::new();
    for (obj, hit) in &found {
        let r = hit.rect;
        match obj {
            InlineObject::Group { .. } => shown.extend(shown_members(obj, [r.x, r.y, r.w, r.h])),
            _ => shown.push(([r.x, r.y, r.w, r.h], hit.spin, obj)),
        }
    }
    // The group's box takes in what they cover, turned.
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for ([x, y, w, h], spin, _) in &shown {
        let b = spin.bounds(wordcraft_geom::Rect::new(*x, *y, *w, *h));
        (x0, y0) = (x0.min(b.x), y0.min(b.y));
        (x1, y1) = (x1.max(b.right()), y1.max(b.bottom()));
    }
    if shown.is_empty() {
        return Err(CmdError::Failed("nothing to group".into()));
    }
    // `shown` already has the members of any picked group merged in, so this counts the
    // flattened members. Readers stop at the cap and would drop the rest.
    if shown.len() > wordcraft_doc::para::MAX_GROUP_CHILDREN {
        return Err(CmdError::Disabled(format!("too many objects to group (at most {})", wordcraft_doc::para::MAX_GROUP_CHILDREN)));
    }
    let (w, h) = ((x1 - x0).clamp(1.0, MAX_OFFSET), (y1 - y0).clamp(1.0, MAX_OFFSET));
    // Each member keeps its turn: the group itself starts unturned.
    let children: Vec<GroupChild> = shown
        .into_iter()
        .map(|([x, y, cw, ch], spin, obj)| {
            let mut obj = obj.clone();
            obj.set_size(cw, ch);
            if let Some(f) = obj.float_mut() {
                // Each member keeps its own alt text.
                let alt = std::mem::take(&mut f.alt);
                *f = Float { alt, ..Float::default() };
                f.set_spin(spin);
            }
            GroupChild { x: x - x0, y: y - y0, obj }
        })
        .collect();
    // The group takes the first member's placement, not its size as a share of the page or a
    // margin (the group's box is the one around its members); its members keep their own alt text.
    // One behind the text gives way to one that isn't, which would otherwise go under the text.
    // It goes where the topmost was: what was over them all still is.
    let floats =
        || picks.iter().filter_map(|p| found.iter().zip(&drawn).find(|(_, d)| *d == p)).filter_map(|((o, _), _)| o.frame()).map(|(_, _, f)| f);
    let z = floats().map(|f| f.z).max().unwrap_or(0);
    let mut float = floats()
        .find(|f| !f.is_under())
        .or_else(|| floats().next())
        .map(|f| Float { alt: Default::default(), rel_w: None, rel_h: None, z, ..f.clone() })
        .unwrap_or_default();
    float.set_spin(Spin::default());
    let grouped = InlineObject::Group { w, h, float, ch_w: w, ch_h: h, children, canvas: None };
    let first = picks.first().cloned().ok_or_else(|| CmdError::Failed("nothing to group".into()))?;
    // Its line stays as high: the first one's text formatting is the group's.
    let props = s.doc.para_at(&first).map(|p| p.props_of_char(first.off).clone()).unwrap_or_default();
    // Take the members out, last first so the earlier positions hold, and put the group where
    // the first one was.
    let len = wordcraft_doc::para::OBJ.len_utf8();
    for pos in picks.iter().rev() {
        s.doc.delete_range(pos, &Pos { off: pos.off + len, ..pos.clone() })?;
    }
    let at = s.doc.clamp(&first);
    s.doc.insert_object(&at, grouped, &props)?;
    s.touch();
    let pos = move_object(s, at, Some(page as u64), x0, y0, (w, h))?;
    hold(s, page, &[(pos.clone(), x0, y0)])?;
    // Text going around all of it can push its paragraph, and the group with it, to another page:
    // then it goes over the text, where its members were.
    if s.layout().object(&pos, page).is_none_or(|hit| hit.page != page) {
        edit_float(s, &pos, |f| f.wrap = Wrap::InFrontOfText)?;
        s.touch();
        hold(s, page, &[(pos.clone(), x0, y0)])?;
    }
    s.also_selected.clear();
    s.sel = Selection { anchor: pos.clone(), focus: Pos { off: pos.off + len, ..pos.clone() } };
    let o = s.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)).cloned();
    Ok(json!({"object": serde_json::to_value(o).unwrap_or(Value::Null), "pos": crate::cmd::pos_json(&pos)}))
}

/// Split the selected group back into its pictures and shapes (Layout › Arrange › Ungroup), in
/// the places and sizes the group shows them, anchored where the group was. They stay
/// selected, so Group puts them back together.
pub(super) fn ungroup(s: &mut Session, _: &Value) -> CmdResult {
    let (pos, obj) = selected(s).ok_or_else(|| CmdError::Disabled("select a group first".into()))?;
    let InlineObject::Group { w, h, float, .. } = &obj else { return Err(CmdError::Disabled("select a group first".into())) };
    if holds_ink(&obj) {
        return Err(CmdError::Disabled(INK_GROUP.into()));
    }
    // Its offsets, explicit: the members are placed from the same anchor.
    // In line with text it is drawn at its own size, whatever share it holds.
    let was_inline = float.wrap == Wrap::Inline;
    let pos = if was_inline {
        if pos.path.depth() > 0 || !movable_story(s, pos.story) {
            return Err(CmdError::Disabled("only groups in the body text, headers and footers can be ungrouped in line with text".into()));
        }
        let hit = s.layout().object(&pos, s.page_hint).ok_or_else(|| CmdError::Failed("the object isn't laid out".into()))?;
        move_object(s, pos, Some(hit.page as u64), hit.rect.x, hit.rect.y, (*w, *h))?
    } else {
        unalign(s)?;
        pos
    };
    let obj = s.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)).cloned().ok_or_else(|| CmdError::Failed("object vanished".into()))?;
    let Some((w, h, float)) = obj.frame() else { return Err(CmdError::Failed("object vanished".into())) };
    // A floating group sized as a share of the page or a margin shows its members at the size it
    // is drawn at; they take their places and sizes there, not the share (each would be all of it).
    // One that was in line with text was drawn at its own size.
    let shared = !was_inline && (float.rel_w.is_some() || float.rel_h.is_some());
    // Where the group is drawn: its size there, and the page whose width, height or margin its
    // share is a share of.
    let lay = shared.then(|| s.layout());
    let drawn = lay.as_ref().and_then(|lay| {
        let hit = lay.object(&pos, s.page_hint)?;
        Some((hit.rect.w, hit.rect.h, lay.pages.get(hit.page)?))
    });
    let (w, h) = drawn.map_or((w, h), |(dw, dh, _)| (dw, dh));
    let group_share = (float.rel_w, float.rel_h);
    let float = Float { rel_w: None, rel_h: None, ..float.clone() };
    // What the group's share is of on each axis, as layout placed it on that page: in the
    // section its anchor is in (a header's or footer's goes with the page's), on the page that
    // section is laid out on in the view (as wide as the window in the continuous views, on its
    // side in a turned section).
    let anchor_block = (pos.story == wordcraft_doc::StoryRef::Body).then(|| pos.path.0.first().copied()).flatten();
    let si = anchor_block.and_then(|b| s.doc.sections().iter().position(|(end, _)| b as usize <= *end));
    let view = s.view_layout_options();
    let base_of = |share: Option<wordcraft_doc::para::RelSize>, across: bool| {
        let (r, (_, _, page)) = (share?, drawn?);
        Some(wordcraft_layout::share_base_on(&s.doc, page, si, &view, r.from, across))
    };
    let bases = (base_of(group_share.0, true), base_of(group_share.1, false));
    // A member drawn past the 4000 pt an object's own size stops at keeps the size it showed as a
    // share of what the group's share is of (its drawn length over that length); a smaller one
    // takes its size outright.
    let part = |share: Option<wordcraft_doc::para::RelSize>, member: f32, across: bool| {
        let r = share.filter(|_| member > MAX_OFFSET)?;
        let base = if across { bases.0 } else { bases.1 }?;
        (base > 0.0).then(|| wordcraft_doc::para::RelSize {
            pct: (f64::from(member) / f64::from(base) * 100_000.0).round().clamp(1.0, f64::from(u32::MAX)) as u32,
            ..r
        })
    }; // Each member where the group shows it: the group's turn moves its centre about the group's
    // centre and adds to its own turn.
    // Where the group is on its page, which its members keep.
    s.touch();
    let drawn_at = s.layout().object(&pos, s.page_hint).map(|hit| (hit.page, hit.rect.x, hit.rect.y));
    let mut corners = Vec::new();
    let members: Vec<InlineObject> = shown_members(&obj, [0.0, 0.0, w, h])
        .into_iter()
        .map(|([x, y, cw, ch], spin, c)| {
            let mut c = c.clone();
            // A line, or a rectangle as thin as one, is as thin after.
            c.set_size(cw, ch);
            corners.push((x, y));
            if let Some(f) = c.float_mut() {
                // Each member keeps its own alt text; the group's placement is shared out.
                let alt = std::mem::take(&mut f.alt);
                *f = Float { x: (float.x + x).clamp(-MAX_OFFSET, MAX_OFFSET), y: (float.y + y).clamp(-MAX_OFFSET, MAX_OFFSET), alt, ..float.clone() };
                f.set_spin(spin);
                (f.rel_w, f.rel_h) = (part(group_share.0, cw, true), part(group_share.1, ch, false));
            }
            c
        })
        .collect();
    if members.is_empty() {
        return Err(CmdError::Failed("the group is empty".into()));
    }
    let len = wordcraft_doc::para::OBJ.len_utf8();
    let props = s.doc.para_at(&pos).map(|p| p.props_of_char(pos.off).clone()).unwrap_or_default();
    s.doc.delete_range(&pos, &Pos { off: pos.off + len, ..pos.clone() })?;
    let mut at = s.doc.clamp(&pos);
    let mut placed = Vec::new();
    for m in members {
        placed.push(at.clone());
        at = s.doc.insert_object(&at, m, &props)?;
    }
    let first = placed.first().cloned().unwrap_or(pos);
    s.sel = Selection { anchor: first.clone(), focus: Pos { off: first.off + len, ..first } };
    s.also_selected = placed.iter().skip(1).cloned().collect();
    if let Some((page, left, top)) = drawn_at {
        let places: Vec<(Pos, f32, f32)> = placed.iter().zip(corners).map(|(p, (x, y))| (p.clone(), left + x, top + y)).collect();
        hold(s, page, &places)?;
    }
    // They all have the group's order: keep them as it showed them.
    if let Some(pos) = object_selection(s).map(|(p, _)| p) {
        super::order::settle(s, &pos, &[])?;
    }
    sel_result(s)
}
