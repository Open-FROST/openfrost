//! This module splits a transaction's inputs, outputs and warnings into the pages that paint, the
//! pointer pagers and `Linear details` all share. A list that fits shows on every page, and each
//! entry of a list that pages shows on exactly one page.

use std::ops::Range;

use super::model::{BoxLines, TxModel, MAX_A11Y_DETAIL_NODES, MAX_VISUAL_FLOW_NODES};

/// `WARNINGS_PER_PAGE` caps the warnings one page paints in the transaction card.
pub(super) const WARNINGS_PER_PAGE: usize = 4;
/// A side that pages keeps one of its boxes for its pager.
const SIDE_PER_PAGE: usize = MAX_VISUAL_FLOW_NODES - 1;

// One page of details holds the fee, its warnings, both sides' boxes, each with its pager's node
// in place of its pager box, and the warning pager's node.
const _: () = assert!(2 + WARNINGS_PER_PAGE + 2 * MAX_VISUAL_FLOW_NODES <= MAX_A11Y_DETAIL_NODES);

/// `Slice` is the run of one list that a page shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Slice {
    pub(super) start: usize,
    pub(super) shown: usize,
    pub(super) total: usize,
    /// This flag is set when the list spans more than one page.
    pub(super) paged: bool,
}

impl Slice {
    fn of(total: usize, page: usize, fits: usize, per: usize) -> Slice {
        if total <= fits {
            return Slice {
                start: 0,
                shown: total,
                total,
                paged: false,
            };
        }
        let start = page.saturating_mul(per).min(total);
        Slice {
            start,
            shown: (total - start).min(per),
            total,
            paged: true,
        }
    }

    fn pages(total: usize, fits: usize, per: usize) -> usize {
        if total <= fits {
            1
        } else {
            total.div_ceil(per)
        }
    }

    pub(super) fn range(self) -> Range<usize> {
        self.start..self.start + self.shown
    }

    /// `shown_of` gives the run of `items` this slice shows, or `None` when the slice was cut for a
    /// list of another length, as a layout from before the model changed is.
    pub(super) fn shown_of<T>(self, items: &[T]) -> Option<&[T]> {
        (self.total == items.len())
            .then(|| items.get(self.range()))
            .flatten()
    }

    /// `range_text` names the run: `Inputs 32–33 of 33`, `Input 33 of 33`, or
    /// `All 33 inputs on earlier pages` once a shorter list has run out.
    fn range_text(self, one: &str, many: &str) -> String {
        match self.shown {
            0 => format!(
                "All {} {} on earlier pages",
                self.total,
                many.to_lowercase()
            ),
            1 => format!("{one} {} of {}", self.start + 1, self.total),
            n => format!(
                "{many} {}–{} of {}",
                self.start + 1,
                self.start + n,
                self.total
            ),
        }
    }
}

/// `PageSpec` names one page: its index, the page count and the run of each list it shows.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct PageSpec {
    pub(super) page: usize,
    pub(super) pages: usize,
    pub(super) inputs: Slice,
    pub(super) outputs: Slice,
    pub(super) warnings: Slice,
}

impl PageSpec {
    /// `new` gives page `page` of `model`, counted again from the first page past the last.
    pub(super) fn new(model: &TxModel, page: usize) -> PageSpec {
        let (ni, no) = (model.inputs.len(), model.outputs.len());
        let nw = model.warnings.len();
        let fits = MAX_VISUAL_FLOW_NODES;
        let pages = Slice::pages(ni, fits, SIDE_PER_PAGE)
            .max(Slice::pages(no, fits, SIDE_PER_PAGE))
            .max(Slice::pages(nw, WARNINGS_PER_PAGE, WARNINGS_PER_PAGE));
        let page = page % pages;
        PageSpec {
            page,
            pages,
            inputs: Slice::of(ni, page, fits, SIDE_PER_PAGE),
            outputs: Slice::of(no, page, fits, SIDE_PER_PAGE),
            warnings: Slice::of(nw, page, WARNINGS_PER_PAGE, WARNINGS_PER_PAGE),
        }
    }

    /// `label` names this page and the step every pager takes.
    pub(super) fn label(&self) -> String {
        format!("Page {} of {} · Next", self.page + 1, self.pages)
    }

    /// `others` counts the entries that other pages show.
    pub(super) fn others(&self) -> usize {
        [self.inputs, self.outputs, self.warnings]
            .iter()
            .map(|s| s.total - s.shown)
            .sum()
    }

    /// `side_pager` gives the box lines of a paged side's pager, or `None` for a side that fits.
    pub(super) fn side_pager(&self, side: Slice, one: &str, many: &str) -> Option<BoxLines> {
        side.paged.then(|| BoxLines {
            primary: side.range_text(one, many),
            tag: None,
            amount: self.label(),
            is_label: true,
        })
    }

    /// `warning_note` gives the pager line under the warnings when they span pages.
    pub(super) fn warning_note(&self) -> Option<String> {
        let run = self.warnings.range_text("Warning", "Warnings");
        self.warnings
            .paged
            .then(|| format!("{run} · {}", self.label()))
    }
}

#[cfg(test)]
mod tests {
    use super::{PageSpec, Slice};
    use crate::widgets::tx_diagram::{TxModel, TxOutput};

    fn model(outputs: usize, warnings: usize) -> TxModel {
        let out = |index| TxOutput {
            index,
            value_sats: 1,
            address: None,
            script_hex: "51".into(),
            is_inferred_change: false,
            label: None,
        };
        TxModel {
            version: 2,
            lock_time: 0,
            rbf_signaled: false,
            weight_wu: None,
            inputs: Vec::new(),
            outputs: (0..outputs).map(out).collect(),
            warnings: (0..warnings).map(|i| format!("W{i}")).collect(),
        }
    }

    #[test]
    fn pages_cover_each_list_once_and_name_exhausted_runs() {
        let m = model(64, 9);
        let specs: Vec<PageSpec> = (0..3).map(|p| PageSpec::new(&m, p)).collect();
        let outs: usize = specs.iter().map(|s| s.outputs.shown).sum();
        let warns: usize = specs.iter().map(|s| s.warnings.shown).sum();
        assert_eq!((specs[0].pages, outs, warns), (3, 64, 9));
        assert_eq!(specs[2].outputs.range(), 62..64);
        assert_eq!(
            specs[2].warnings.range_text("Warning", "Warnings"),
            "Warning 9 of 9"
        );
        let gone = Slice::of(33, 2, 32, 31);
        assert_eq!(
            gone.range_text("Input", "Inputs"),
            "All 33 inputs on earlier pages"
        );
        assert_eq!(PageSpec::new(&m, 3).page, 0);
    }

    #[test]
    fn a_slice_shows_nothing_of_a_list_it_was_not_cut_for() {
        let spec = PageSpec::new(&model(2, 0), 0);
        let (two, one) = (model(2, 0).outputs, model(1, 0).outputs);
        assert_eq!(spec.outputs.shown_of(&two).map(<[_]>::len), Some(2));
        assert_eq!(spec.outputs.shown_of(&one), None);
        assert_eq!(Slice::default().shown_of(&one), None);
    }
}
