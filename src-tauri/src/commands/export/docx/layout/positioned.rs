use unicode_script::{Script, UnicodeScript};

use super::{lower_median, Baseline, Row, Run};

pub(super) const MAX_GLYPHS: i32 = 32_768;
const MAX_RUNS: usize = 2048;
const BASELINE_TOLERANCE: f32 = 2.;

pub(super) fn bidi_control(ch: char) -> bool {
    matches!(
        ch,
        '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

pub(super) struct PositionedRows {
    pub(super) rows: Vec<Row>,
    // A row has an ordinal only if it represents a single source fragment.
    pub(super) source_order: Vec<Option<usize>>,
    // (PDFium logical line, positioned row), one entry per fragment.
    pub(super) line_rows: Vec<(usize, usize)>,
}

pub(super) struct Glyph {
    ch: char,
    size: f32,
    baseline: f32,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

impl Glyph {
    pub(super) fn new(
        ch: char,
        [left, bottom, right, top]: [f32; 4],
        size: f32,
        baseline: Baseline,
        display_height: f32,
    ) -> Option<Self> {
        if bidi_control(ch)
            || !matches!(
                ch.script(),
                Script::Latin
                    | Script::Greek
                    | Script::Cyrillic
                    | Script::Common
                    | Script::Inherited
            )
            || !size.is_finite()
            || size <= 0.
            || baseline.angle.cos() < 0.999
        {
            return None;
        }
        let [baseline, top, bottom] = [
            display_height - baseline.y,
            display_height - top,
            display_height - bottom,
        ];
        [baseline, left, right, top, bottom]
            .into_iter()
            .all(f32::is_finite)
            .then_some(Self {
                ch,
                size,
                baseline,
                left,
                right,
                top,
                bottom,
            })
    }
}

struct Fragment {
    run: Run,
    source_line: usize,
    baseline: f32,
    top: f32,
    bottom: f32,
}

struct CurrentRun {
    fragment: Fragment,
    last_left: f32,
    sizes: Vec<f32>,
}

#[derive(Default)]
pub(super) struct PositionedPage {
    source_line: usize,
    finished: Vec<Fragment>,
    current: Option<CurrentRun>,
    pending_space: String,
    skipped_glyph: bool,
}

impl PositionedPage {
    pub(super) fn whitespace(&mut self, ch: char) {
        match ch {
            '\r' | '\n' | '\u{2028}' | '\u{2029}' => {
                self.end_run();
                self.source_line += usize::from(ch == '\n');
                self.skipped_glyph = false;
            }
            '\t' => self.pending_space.push(ch),
            ch if !ch.is_control() => self.pending_space.push(ch),
            _ => {}
        }
    }

    pub(super) fn skip_glyph(&mut self) {
        self.skipped_glyph = true;
        self.pending_space.clear();
    }

    pub(super) fn glyph(&mut self, glyph: Glyph) -> bool {
        if let Some(current) = &self.current {
            let same_row = (current.fragment.baseline - glyph.baseline).abs() <= BASELINE_TOLERANCE;
            let gutter = (1.2 * glyph.size.max(current.fragment.run.size)).max(12.);
            let advances_backwards = glyph.left < current.last_left - 2.;
            if !same_row || glyph.left - current.fragment.run.right >= gutter || advances_backwards
            {
                self.end_run();
            }
        }
        if self.finished.len() >= MAX_RUNS {
            return false;
        }
        let current = self.current.get_or_insert_with(|| CurrentRun {
            fragment: Fragment {
                source_line: self.source_line,
                run: Run {
                    text: String::new(),
                    left: glyph.left,
                    right: glyph.right,
                    size: glyph.size,
                },
                baseline: glyph.baseline,
                top: glyph.top,
                bottom: glyph.bottom,
            },
            last_left: glyph.left,
            sizes: Vec::new(),
        });
        if self.skipped_glyph {
            if !current.fragment.run.text.is_empty() {
                current.fragment.run.text.push(' ');
            }
        } else {
            current.fragment.run.text.push_str(&self.pending_space);
        }
        current.fragment.run.text.push(glyph.ch);
        current.fragment.run.left = current.fragment.run.left.min(glyph.left);
        current.fragment.run.right = current.fragment.run.right.max(glyph.right);
        current.fragment.top = current.fragment.top.min(glyph.top);
        current.fragment.bottom = current.fragment.bottom.max(glyph.bottom);
        current.last_left = glyph.left;
        current.sizes.push(glyph.size);
        self.skipped_glyph = false;
        self.pending_space.clear();
        true
    }

    fn end_run(&mut self) {
        if let Some(mut current) = self.current.take() {
            if let Some(size) = lower_median(&mut current.sizes) {
                current.fragment.run.size = size;
            }
            self.finished.push(current.fragment);
        }
        self.pending_space.clear();
    }

    pub(super) fn rows(mut self, track_source_lines: bool) -> Option<PositionedRows> {
        self.end_run();
        let mut fragments = self.finished.into_iter().enumerate().collect::<Vec<_>>();
        fragments.sort_by(|(_, a), (_, b)| {
            a.baseline
                .total_cmp(&b.baseline)
                .then_with(|| a.run.left.total_cmp(&b.run.left))
        });
        let mut rows: Vec<Row> = Vec::new();
        let mut source_order = Vec::new();
        let mut line_rows = Vec::new();
        let mut row_baseline = f32::NEG_INFINITY;
        for (ordinal, fragment) in fragments {
            if (fragment.baseline - row_baseline).abs() > BASELINE_TOLERANCE {
                row_baseline = fragment.baseline;
                rows.push(Row {
                    runs: vec![fragment.run],
                    top: fragment.top,
                    bottom: fragment.bottom,
                    baseline: fragment.baseline,
                });
                source_order.push(Some(ordinal));
            } else {
                let row = rows.last_mut()?;
                *source_order.last_mut()? = None;
                row.top = row.top.min(fragment.top);
                row.bottom = row.bottom.max(fragment.bottom);
                row.runs.push(fragment.run);
            }
            if track_source_lines {
                line_rows.push((fragment.source_line, rows.len() - 1));
            }
        }
        for row in &mut rows {
            row.runs.sort_by(|a, b| a.left.total_cmp(&b.left));
            if row
                .runs
                .windows(2)
                .any(|pair| pair[0].right > pair[1].left + 1.)
            {
                return None;
            }
        }
        Some(PositionedRows {
            rows,
            source_order,
            line_rows,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_horizontal_accented_glyphs_and_declines_rtl_or_angled_text() {
        let edges = [40., 50., 46., 60.];
        let display_height = 90.;
        let baseline = Baseline::new(39., 50., 0.).unwrap();
        let glyph = Glyph::new('é', edges, 12., baseline, display_height).unwrap();
        assert_eq!((glyph.left, glyph.top, glyph.baseline), (40., 30., 40.));
        assert!(Glyph::new('ש', edges, 12., baseline, display_height).is_none());
        assert!(Glyph::new('ع', edges, 12., baseline, display_height).is_none());
        assert!(Glyph::new('\u{202e}', edges, 12., baseline, display_height).is_none());
        let sideways = Baseline::new(39., 50., std::f32::consts::FRAC_PI_2).unwrap();
        assert!(Glyph::new('A', edges, 12., sideways, display_height).is_none());
    }
}
