use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::{Page, Path, Placed, StoryRef};

/// Where each paragraph's lines are: (story, paragraph path) to its placed pieces. Kept page by
/// page, so a layout shares it with the one before for the pages an edit leaves alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineIndex {
    pages: Vec<Arc<PageLines>>,
}

/// The pieces on one page, by paragraph.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct PageLines {
    items: HashMap<(StoryRef, Path), Vec<usize>>,
    /// The first and the last body block with lines on the page.
    blocks: Option<(u32, u32)>,
}

impl PageLines {
    pub(crate) fn of(page: &Page) -> Self {
        let mut lines = PageLines::default();
        for (i, it) in page.items.iter().enumerate() {
            let Placed::Lines { story, path, .. } = it else { continue };
            if *story == StoryRef::Body
                && let Some(&b) = path.0.first()
            {
                lines.blocks = Some(lines.blocks.map_or((b, b), |(first, last)| (first.min(b), last.max(b))));
            }
            lines.items.entry((*story, path.clone())).or_default().push(i);
        }
        lines
    }

    /// Whether the page can hold lines of the paragraph: a body one's block is in its range.
    fn may_hold(&self, (story, path): &(StoryRef, Path)) -> bool {
        match (story, path.0.first()) {
            (StoryRef::Body, Some(b)) => self.blocks.is_some_and(|(first, last)| (first..=last).contains(b)),
            _ => true,
        }
    }
}

impl LineIndex {
    pub(crate) fn of(pages: Vec<Arc<PageLines>>) -> Self {
        LineIndex { pages }
    }

    pub(crate) fn pages(&self) -> &[Arc<PageLines>] {
        &self.pages
    }

    /// The (page, item index) of each piece of a paragraph, in order.
    pub fn get(&self, paragraph: &(StoryRef, Path)) -> Option<Vec<(usize, usize)>> {
        let mut found = Vec::new();
        for (page, lines) in self.pages.iter().enumerate().filter(|(_, l)| l.may_hold(paragraph)) {
            found.extend(lines.items.get(paragraph).into_iter().flatten().map(|item| (page, *item)));
        }
        (!found.is_empty()).then_some(found)
    }

    /// The paragraphs with lines, each once.
    pub fn keys(&self) -> impl Iterator<Item = &(StoryRef, Path)> {
        self.pages.iter().flat_map(|l| l.items.keys()).collect::<HashSet<_>>().into_iter()
    }
}
