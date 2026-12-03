//! The section planner: per-page dimensions in, explicit section kinds
//! out.
//!
//! Policy (docs/book.md "Sections"): the cover is always alone; by
//! default the first interior page is also alone and the rest are
//! paired, while `pair_all` pairs from the first interior page;
//! landscape pages always alone; `no_spreads` forces every interior
//! page single; a trailing odd page is a plain single.

/// Source pixel dimensions of one page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageDims {
    pub width: u32,
    pub height: u32,
}

impl PageDims {
    /// Landscape pages are never paired.
    pub fn is_landscape(self) -> bool {
        self.width > self.height
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PlanOpts {
    /// Pair interior pages immediately (no standalone
    /// first interior page).
    pub pair_all: bool,
    /// Every interior page becomes a single section.
    pub no_spreads: bool,
}

/// One planned section; pages are indices into the planner's input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Single(usize),
    /// The two pages in reading order. Which one is shown on the left
    /// depends on the book's direction.
    Spread(usize, usize),
}

impl Section {
    /// The pages of this section, in reading order.
    pub fn pages(self) -> impl Iterator<Item = usize> {
        let (first, second) = match self {
            Section::Single(p) => (p, None),
            Section::Spread(first, second) => (first, Some(second)),
        };
        std::iter::once(first).chain(second)
    }
}

/// Plan sections over the page list.
///
/// The first section is always the cover, a `Single`. `build` identifies
/// the cover by this position.
pub fn plan(pages: &[PageDims], opts: PlanOpts) -> Vec<Section> {
    let mut sections = Vec::new();
    if pages.is_empty() {
        return sections;
    }
    sections.push(Section::Single(0));

    let mut i = 1;
    // Default: the first interior page stands alone.
    if !opts.pair_all && !opts.no_spreads && i < pages.len() {
        sections.push(Section::Single(i));
        i += 1;
    }

    while i < pages.len() {
        let can_pair = !opts.no_spreads
            && i + 1 < pages.len()
            && !pages[i].is_landscape()
            && !pages[i + 1].is_landscape();
        if can_pair {
            sections.push(Section::Spread(i, i + 1));
            i += 2;
        } else {
            sections.push(Section::Single(i));
            i += 1;
        }
    }
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(w: u32, h: u32) -> PageDims {
        PageDims {
            width: w,
            height: h,
        }
    }

    fn portrait(n: usize) -> Vec<PageDims> {
        vec![p(900, 1350); n]
    }

    #[test]
    fn one_page_cover_only() {
        let s = plan(&portrait(1), PlanOpts::default());
        assert_eq!(s, vec![Section::Single(0)]);
        // spreads/pairing flags are no-ops on 1 page
        let s = plan(
            &portrait(1),
            PlanOpts {
                pair_all: true,
                no_spreads: false,
            },
        );
        assert_eq!(s, vec![Section::Single(0)]);
    }

    #[test]
    fn two_pages_default() {
        let s = plan(&portrait(2), PlanOpts::default());
        assert_eq!(s, vec![Section::Single(0), Section::Single(1)]);
    }

    #[test]
    fn worked_example_five_pages() {
        // cover, single p1, spread p2+p3, single p4
        let s = plan(&portrait(5), PlanOpts::default());
        assert_eq!(
            s,
            vec![
                Section::Single(0),
                Section::Single(1),
                Section::Spread(2, 3),
                Section::Single(4),
            ]
        );
    }

    #[test]
    fn pair_all_interior() {
        let s = plan(
            &portrait(5),
            PlanOpts {
                pair_all: true,
                no_spreads: false,
            },
        );
        assert_eq!(
            s,
            vec![
                Section::Single(0),
                Section::Spread(1, 2),
                Section::Spread(3, 4),
            ]
        );
    }

    #[test]
    fn no_spreads() {
        let s = plan(
            &portrait(4),
            PlanOpts {
                pair_all: false,
                no_spreads: true,
            },
        );
        assert_eq!(
            s,
            vec![
                Section::Single(0),
                Section::Single(1),
                Section::Single(2),
                Section::Single(3),
            ]
        );
    }

    #[test]
    fn all_landscape_all_single() {
        let pages = vec![p(1350, 900); 4];
        let s = plan(&pages, PlanOpts::default());
        assert_eq!(
            s,
            vec![
                Section::Single(0),
                Section::Single(1),
                Section::Single(2),
                Section::Single(3),
            ]
        );
    }

    #[test]
    fn landscape_breaks_pairing() {
        // p2 landscape: p1 single (default), p2 single, p3+p4 pair, p5 odd single
        let pages = vec![
            p(900, 1350),
            p(900, 1350),
            p(1350, 900),
            p(900, 1350),
            p(900, 1350),
            p(900, 1350),
        ];
        let s = plan(&pages, PlanOpts::default());
        assert_eq!(
            s,
            vec![
                Section::Single(0),
                Section::Single(1),
                Section::Single(2),
                Section::Spread(3, 4),
                Section::Single(5),
            ]
        );
    }

    #[test]
    fn trailing_odd_page_single() {
        let s = plan(&portrait(4), PlanOpts::default());
        assert_eq!(
            s,
            vec![
                Section::Single(0),
                Section::Single(1),
                Section::Spread(2, 3),
            ]
        );
        let s = plan(&portrait(7), PlanOpts::default());
        assert_eq!(s.last(), Some(&Section::Single(6)));
    }
}
