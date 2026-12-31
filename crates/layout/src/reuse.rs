//! Laying out again only what an edit changes. Each layout keeps the state of pagination at the
//! first block that starts on each page. The next one goes on from the last of those states that
//! can't depend on the changed blocks, and stops at the first one after them that comes out as it
//! was: the pages before and after are the ones already made. Anything this doesn't cover (an
//! edit that adds or removes blocks, a changed header, page totals in the text...) is laid out
//! whole, with the same result.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Weak};

use super::cache::{Totals, has_total_fields};
use super::ctx::Ctx;
use super::fields::NoteNum;
use super::floats::EarlyFloats;
use super::headers::{begins_section, headers_footers_refer_to_pages};
use super::line_index::PageLines;
use super::page::PageBuilder;
use super::placed::Placed;
use super::{
    Block, Blocks, Counters, DocLayout, Document, LayoutCache, LayoutOptions, Page, Paragraph, SectionProps, StoryRef, TypingWord, contour, para,
    styleref,
};
use wordcraft_doc::{NoteSeparators, PartKind, Settings, TextBody};

/// Paragraph layouts added since the last whole layout after which the next one is whole, so the
/// cache is emptied of those no longer used.
const MAX_NEW_LAYOUTS: u64 = 256;

static NO_SECTION: LazyLock<SectionProps> = LazyLock::new(SectionProps::default);
static NO_FLOATS: LazyLock<EarlyFloats> = LazyLock::new(EarlyFloats::new);

/// The page fields' state while paginating: page, its format, pages, section and its pages.
type PageFields = (u32, wordcraft_doc::section::NumFormat, u32, u32, u32);

/// The state of pagination where a body block starts.
pub(crate) struct Checkpoint {
    /// The block about to be placed, its section and the body's top on that section's pages.
    pub(crate) block: usize,
    pub(crate) section: usize,
    pub(crate) body_top: f32,
    /// The index of the page it is reached on.
    page: usize,
    /// The builder, with that page only and no references to the document.
    pb: PageBuilder<'static>,
    counters: Counters,
    chain_start: Option<(usize, Counters)>,
    eq_count: u32,
    fields: PageFields,
    grid: para::Grid,
    header_repeats: usize,
    pub(crate) endnotes: VecDeque<(u32, usize)>,
}

fn page_fields(ctx: &Ctx) -> PageFields {
    let f = &ctx.fields;
    (f.page, f.page_format, f.pages, f.section, f.section_pages)
}

impl Checkpoint {
    fn take(ctx: &Ctx, pb: &PageBuilder, (block, section, body_top): (usize, usize, f32), endnotes: &VecDeque<(u32, usize)>) -> Option<Self> {
        Some(Checkpoint {
            block,
            section,
            body_top,
            page: pb.pages.len().checked_sub(1)?,
            pb: pb.detached(&NO_SECTION, &NO_FLOATS)?,
            counters: ctx.counters.clone(),
            chain_start: ctx.chain_start.clone(),
            eq_count: ctx.eq_count,
            fields: page_fields(ctx),
            grid: ctx.grid,
            header_repeats: ctx.header_repeats,
            endnotes: endnotes.clone(),
        })
    }

    /// Whether pagination has reached the block this was taken at in the same state.
    fn reached(&self, ctx: &Ctx, pb: &PageBuilder, (block, section, body_top): (usize, usize, f32), endnotes: &VecDeque<(u32, usize)>) -> bool {
        (self.block, self.section, self.body_top) == (block, section, body_top)
            && self.page + 1 == pb.pages.len()
            && (self.eq_count, self.header_repeats) == (ctx.eq_count, ctx.header_repeats)
            && self.fields == page_fields(ctx)
            && self.grid == ctx.grid
            && self.endnotes == *endnotes
            && self.counters == ctx.counters
            && self.chain_start == ctx.chain_start
            && self.pb.same_state(pb)
    }

    /// Go on from here: the pages before are left empty but the last (`before`), which tells
    /// where the section on this one began.
    pub(crate) fn restore<'p>(&self, ctx: &mut Ctx, pb: &mut PageBuilder<'p>, before: Option<&Arc<Page>>) {
        let (sect, early) = (pb.sect, pb.early);
        let mut state: PageBuilder<'p> = self.pb.clone();
        (state.sect, state.early) = (sect, early);
        let mut pages: Vec<Page> = (1..self.page).map(|_| Page::default()).collect();
        pages.extend(before.map(|p| Page::clone(p)));
        pages.append(&mut state.pages);
        let mut behind = vec![0; self.page];
        behind.append(&mut state.behind);
        let mut front = vec![Vec::new(); self.page];
        front.append(&mut state.front);
        (state.pages, state.behind, state.front) = (pages, behind, front);
        *pb = state;
        ctx.counters = self.counters.clone();
        ctx.chain_start = self.chain_start.clone();
        ctx.eq_count = self.eq_count;
        let f = &mut ctx.fields;
        (f.page, f.page_format, f.pages, f.section, f.section_pages) = self.fields;
        ctx.grid = self.grid;
        ctx.header_repeats = self.header_repeats;
    }
}

/// The checkpoints of a layout being made and, when it goes on from another, those of that one
/// it can stop at.
#[derive(Default)]
pub(crate) struct Recorder<'k> {
    on: bool,
    /// How many pages there were at the last checkpoint.
    pages: usize,
    marks: Vec<Checkpoint>,
    /// The layout before, and the first block from which its checkpoints can be met.
    before: Option<(&'k Previous, usize)>,
    /// The checkpoint of the layout before that was met: all is as it was from there on.
    pub(crate) met: Option<&'k Checkpoint>,
}

impl<'k> Recorder<'k> {
    pub(crate) fn whole(on: bool) -> Self {
        Recorder { on, ..Default::default() }
    }

    fn resumed(before: &'k Previous, from: &Checkpoint, meet: usize) -> Self {
        Recorder { on: true, pages: from.page + 1, before: Some((before, meet)), ..Default::default() }
    }

    /// Block `at` (with its section and that one's body top) is about to be placed. True when
    /// the layout before was in the same state there: nothing more needs to be laid out.
    pub(crate) fn at_block(&mut self, ctx: &Ctx, pb: &PageBuilder, at: (usize, usize, f32), endnotes: &VecDeque<(u32, usize)>) -> bool {
        if !self.on || pb.pages.len() <= self.pages {
            return false;
        }
        self.pages = pb.pages.len();
        if let Some((before, _)) = self.before.filter(|(_, meet)| at.0 >= *meet)
            && let Some(mark) = before.marks.iter().find(|m| m.block == at.0 && m.reached(ctx, pb, at, endnotes))
            && before.continues(ctx, pb, mark)
        {
            self.met = Some(mark);
            return true;
        }
        self.marks.extend(Checkpoint::take(ctx, pb, at, endnotes));
        false
    }
}

/// A part of the document as it was laid out: its kind, text body and blocks.
type PartBefore = (u32, PartKind, TextBody, Vec<Weak<Block>>);

/// What a layout was made from, its pages and where it can be gone on from. Blocks are held
/// weakly: an edit then moves a block instead of copying it, and its address, which no other
/// block can have meanwhile, tells it changed.
pub(crate) struct Previous {
    env: u64,
    misses: u64,
    body: Vec<Weak<Block>>,
    section_ends: Vec<usize>,
    last_section: SectionProps,
    parts: Vec<PartBefore>,
    media: Vec<Weak<Vec<u8>>>,
    settings: Settings,
    title: String,
    creator: String,
    separators: NoteSeparators,
    notes: Arc<HashMap<u32, NoteNum>>,
    /// The blocks whose mark takes no room ([`Ctx::stacked_marks`], [`Ctx::quiet_marks`]).
    marks_without_room: (Vec<usize>, Vec<usize>),
    typing: Option<(TypingWord, usize)>,
    /// Whether a header, a footer or a text box shows a page total.
    totals_shown: bool,
    totals: Totals,
    layout: DocLayout,
    marks: Vec<Checkpoint>,
}

/// Where a layout can go on from the one before.
pub(crate) struct Start<'k> {
    pub(crate) mark: &'k Checkpoint,
    /// The page before the one it goes on from.
    pub(crate) before: Option<&'k Arc<Page>>,
    pub(crate) recorder: Recorder<'k>,
    changed: std::ops::Range<usize>,
    typing: Option<(TypingWord, usize)>,
}

fn same_blocks(before: &[Weak<Block>], now: &Blocks) -> bool {
    before.len() == now.len() && before.iter().zip(now).all(|(a, b)| a.as_ptr() == Arc::as_ptr(b))
}

/// Whether `block` holds the paragraph with revision `rev`, in a table too.
fn holds(block: &Block, rev: u64) -> bool {
    match block {
        Block::Para(p) => p.rev == rev,
        Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks).any(|b| holds(b, rev)),
    }
}

/// Whether what is laid out before body block `block` can't depend on what comes after the block
/// that follows it: it is an ordinary paragraph with visible text, which ends the look-ahead of
/// those kept with the next, of text frames and of paragraphs joined over a hidden mark.
fn is_barrier(ctx: &Ctx, block: usize) -> bool {
    let ordinary = |p: &Paragraph| {
        let rp = ctx.doc.styles.resolve_para(&p.props);
        !rp.keep_next && rp.frame.is_none() && p.section.is_none() && !ctx.mark_hidden(p, None) && !ctx.text_hidden(p, None)
    };
    ctx.doc.body.get(block).and_then(|b| b.as_para()).is_some_and(ordinary)
}

impl Previous {
    /// Whether layouts made with `opts` can be gone on from.
    pub(crate) fn covers(opts: &LayoutOptions) -> bool {
        opts.view == super::ViewMode::Print && !opts.comment_balloons && !opts.output_page_refs
    }

    /// Keep `layout`, just made whole. `None` when a later one couldn't go on from it.
    pub(crate) fn keep(ctx: &Ctx, layout: &DocLayout, totals: Totals, recorder: Recorder) -> Option<Self> {
        let doc = ctx.doc;
        if recorder.marks.is_empty()
            || ctx.uses_totals
            || ctx.alphas.decoded > contour::MAX_DECODED_PIXELS / 2
            || !doc.text_box_chains().is_empty()
            || headers_footers_refer_to_pages(doc)
            || styleref::headers_use_styleref(doc)
        {
            return None;
        }
        let typing = match ctx.opts.typing_word {
            None => None,
            Some(word) => Some((word, doc.body.iter().position(|b| holds(b, word.rev))?)),
        };
        let shows_total = |id: u32| {
            let story = StoryRef::Part(id);
            doc.para_paths(story).iter().any(|path| doc.para(story, path).is_some_and(has_total_fields))
        };
        Some(Previous {
            env: ctx.cache.env,
            misses: ctx.cache.misses,
            body: doc.body.iter().map(Arc::downgrade).collect(),
            section_ends: ctx.hf.sections.iter().map(|(end, _)| *end).collect(),
            last_section: doc.last_section.clone(),
            parts: doc.parts.iter().map(|(id, p)| (*id, p.kind, p.body, p.blocks.iter().map(Arc::downgrade).collect())).collect(),
            media: doc.media.values().map(Arc::downgrade).collect(),
            settings: doc.settings.clone(),
            title: doc.core.title.clone(),
            creator: doc.core.creator.clone(),
            separators: doc.footnote_separators.clone(),
            notes: Arc::clone(&ctx.fields.notes),
            marks_without_room: (ctx.stacked_marks.clone(), ctx.quiet_marks.clone()),
            typing,
            totals_shown: doc.parts.keys().any(|id| shows_total(*id)),
            totals,
            layout: layout.clone(),
            marks: recorder.marks,
        })
    }

    /// Whether so many paragraphs were laid out since the last whole layout that the ones no
    /// longer used are worth looking for.
    pub(crate) fn is_old(&self, cache: &LayoutCache) -> bool {
        cache.misses.saturating_sub(self.misses) > MAX_NEW_LAYOUTS
    }

    /// Whether everything but the body's blocks is as it was.
    pub(crate) fn fits(&self, doc: &Document, cache: &LayoutCache) -> bool {
        self.env == cache.env
            && self.body.len() == doc.body.len()
            && self.last_section == doc.last_section
            && self.settings == doc.settings
            && (&self.title, &self.creator) == (&doc.core.title, &doc.core.creator)
            && self.separators == doc.footnote_separators
            && self.media.len() == doc.media.len()
            && self.media.iter().zip(doc.media.values()).all(|(a, b)| a.as_ptr() == Arc::as_ptr(b))
            && self.parts.len() == doc.parts.len()
            && self
                .parts
                .iter()
                .zip(&doc.parts)
                .all(|((id, kind, body, blocks), (now, p))| id == now && *kind == p.kind && *body == p.body && same_blocks(blocks, &p.blocks))
    }

    /// Where to go on from for the body's changed blocks. `None` to lay out whole.
    pub(crate) fn start(&self, ctx: &Ctx) -> Option<Start<'_>> {
        let doc = ctx.doc;
        let ends = ctx.hf.sections.iter().map(|(end, _)| *end);
        if !ends.eq(self.section_ends.iter().copied())
            || *self.notes != *ctx.fields.notes
            || (&self.marks_without_room.0, &self.marks_without_room.1) != (&ctx.stacked_marks, &ctx.quiet_marks)
        {
            return None;
        }
        let differs = |i: &usize| self.body.get(*i).map(Weak::as_ptr) != doc.body.get(*i).map(Arc::as_ptr);
        let mut changed = (0..doc.body.len()).find(differs).map(|first| {
            let last = (first..doc.body.len()).rev().find(differs).unwrap_or(first);
            first..last + 1
        });
        // The word being typed shows no misspelling: its paragraph changes when typing moves on.
        let was = self.typing;
        let typing = match (ctx.opts.typing_word, was) {
            (None, _) => None,
            (Some(word), Some((before, block))) if word == before && changed.as_ref().is_none_or(|c| !c.contains(&block)) => Some((word, block)),
            (Some(word), _) => {
                let within = |r: std::ops::Range<usize>| r.into_iter().find(|i| doc.body.get(*i).is_some_and(|b| holds(b, word.rev)));
                let block = changed.clone().and_then(within).or_else(|| within(0..doc.body.len()))?;
                Some((word, block))
            }
        };
        if typing != was {
            for (_, block) in [typing, was].into_iter().flatten() {
                changed = Some(changed.map_or(block..block + 1, |c| c.start.min(block)..c.end.max(block + 1)));
            }
        }
        let len = doc.body.len();
        let changed = changed.unwrap_or(len..len);
        if self.section_ends.iter().any(|end| changed.contains(end) && end + 1 < len) {
            return None;
        }
        let safe = (0..changed.start.saturating_sub(1)).rev().find(|b| is_barrier(ctx, *b)).unwrap_or(0);
        let mark = self.marks.iter().rev().find(|m| m.block <= safe)?;
        let meet = (changed.end..len).find(|b| is_barrier(ctx, *b)).map_or(len, |b| b + 1);
        let before = mark.page.checked_sub(1).and_then(|p| self.layout.pages.get(p));
        Some(Start { mark, before, recorder: Recorder::resumed(self, mark, meet), changed, typing })
    }

    /// Whether the page `mark` was met on also begins, or not, its section as it did, which
    /// chooses its header and footer.
    fn continues(&self, ctx: &Ctx, pb: &PageBuilder, mark: &Checkpoint) -> bool {
        let Some(page) = pb.pages.last() else { return false };
        let now = mark.page.checked_sub(1).and_then(|p| pb.pages.get(p));
        let was = mark.page.checked_sub(1).and_then(|p| self.layout.pages.get(p));
        let sections = &ctx.hf.sections;
        begins_section(sections, now, page) == begins_section(sections, was.map(|p| &**p), page)
    }

    /// The layout with `pages`, made again from `start`, between those kept; and what the next one
    /// goes on from. `None` when a page total shown changed.
    pub(crate) fn join(mut self, ctx: &Ctx, pages: Vec<Page>, redone: Redone, sections: &[(usize, &SectionProps)]) -> Option<(DocLayout, Self)> {
        let Redone { from, met, marks, changed, typing } = redone;
        let tail = met.map_or(self.layout.pages.len(), |(page, _)| page);
        let lines = self.layout.index.pages();
        let lines: Vec<Arc<PageLines>> = lines
            .iter()
            .take(from)
            .cloned()
            .chain(pages.iter().map(|p| Arc::new(PageLines::of(p))))
            .chain(lines.iter().skip(tail).cloned())
            .collect();
        let old = std::mem::take(&mut self.layout.pages);
        let mut all: Vec<Arc<Page>> = old.iter().take(from).cloned().collect();
        all.extend(pages.into_iter().map(Arc::new));
        all.extend(old.into_iter().skip(tail));
        if self.totals_shown && Totals::of(&all, sections) != self.totals {
            return None;
        }
        let layout = DocLayout { index: super::LineIndex::of(lines), pages: all, ms: 0.0, text_boxes: self.layout.text_boxes };
        // The checkpoints between are the ones just made; those after the one met still hold.
        let kept = met.map_or(self.marks.len(), |(_, block)| self.marks.partition_point(|m| m.block < block));
        let after = self.marks.split_off(kept);
        self.marks.retain(|m| m.page <= from);
        self.marks.extend(marks);
        self.marks.extend(after);
        for i in changed {
            if let (Some(was), Some(now)) = (self.body.get_mut(i), ctx.doc.body.get(i)) {
                *was = Arc::downgrade(now);
            }
        }
        self.typing = typing;
        self.layout = layout.clone();
        Some((layout, self))
    }

    /// How many pages the layout has.
    pub(crate) fn pages(&self) -> usize {
        self.layout.pages.len()
    }

    pub(crate) fn totals(&self) -> &Totals {
        &self.totals
    }

    /// The page `at` was, for the pages made after it.
    pub(crate) fn page_before(&self, at: usize) -> Option<&Page> {
        at.checked_sub(1).and_then(|p| self.layout.pages.get(p)).map(|p| &**p)
    }
}

/// The pages laid out again: from page `from` to the page and block where the layout before was
/// `met`, with the checkpoints on them.
pub(crate) struct Redone {
    pub(crate) from: usize,
    met: Option<(usize, usize)>,
    marks: Vec<Checkpoint>,
    changed: std::ops::Range<usize>,
    typing: Option<(TypingWord, usize)>,
}

impl Start<'_> {
    pub(crate) fn done(self) -> Redone {
        let met = self.recorder.met.map(|m| (m.page, m.block));
        Redone { from: self.mark.page, met, marks: self.recorder.marks, changed: self.changed, typing: self.typing }
    }
}

/// Whether two pieces are placed the same.
fn same_item(a: &Placed, b: &Placed) -> bool {
    match (a, b) {
        (
            Placed::Lines { story, path, para, l0, l1, x, y, turn },
            Placed::Lines { story: story2, path: path2, para: para2, l0: from2, l1: to2, x: x2, y: y2, turn: turn2 },
        ) => Arc::ptr_eq(para, para2) && (story, path, l0, l1, x, y, turn) == (story2, path2, from2, to2, x2, y2, turn2),
        (Placed::Lines { .. }, _) | (_, Placed::Lines { .. }) => false,
        (Placed::Clip { rect, spin, items }, Placed::Clip { rect: rect2, spin: spin2, items: items2 }) => {
            (rect, spin) == (rect2, spin2) && same_items(items, items2)
        }
        // A drawing is compared by its address: it can be large.
        (
            Placed::Graphic { rect, graphic, story, path, off, spin },
            Placed::Graphic { rect: rect2, graphic: graphic2, story: story2, path: path2, off: off2, spin: spin2 },
        ) => Arc::ptr_eq(graphic, graphic2) && (rect, story, path, off, spin) == (rect2, story2, path2, off2, spin2),
        _ => format!("{a:?}") == format!("{b:?}"),
    }
}

pub(crate) fn same_items(a: &[Placed], b: &[Placed]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_item(a, b))
}

/// Whether two pages being laid out hold the same so far.
pub(crate) fn same_page(a: &Page, b: &Page) -> bool {
    let Page {
        w,
        h,
        section,
        number,
        items,
        reading,
        header,
        footer,
        body,
        header_story,
        footer_story,
        hf_slot,
        first_block,
        markup,
        float_tables,
        sect_frames,
    } = a;
    (w, h, section, number, reading, body) == (&b.w, &b.h, &b.section, &b.number, &b.reading, &b.body)
        && (header_story, footer_story, hf_slot, first_block, markup) == (&b.header_story, &b.footer_story, &b.hf_slot, &b.first_block, &b.markup)
        && (float_tables, sect_frames) == (&b.float_tables, &b.sect_frames)
        && same_items(items, &b.items)
        && same_items(header, &b.header)
        && same_items(footer, &b.footer)
}
