//! Which line of which paragraph stands where.

use crate::Style;
use crate::layout::{MARGIN, PAGE_HEIGHT, Paragraph};

/// Space between two paragraphs, in points.
const BEFORE_HEADING: f32 = 12.0;
const AFTER_HEADING: f32 = 3.0;
const AFTER_TITLE: f32 = 4.0;
const IN_A_LETTER: f32 = 8.0;
const AFTER_WRAPPED: f32 = 6.0;
const BETWEEN_LINES: f32 = 3.0;
/// As much of a paragraph stays together on each side of a page edge.
const TOGETHER: usize = 2;

/// What page breaking needs to know of a paragraph.
#[derive(Clone, Copy)]
pub(crate) struct Block {
    pub style: Style,
    /// A line without text.
    pub blank: bool,
    pub lines: usize,
    pub pitch: f32,
}

impl Block {
    /// A title, a heading and a blank line are never the last of a page.
    fn stays_with_next(&self) -> bool {
        self.style != Style::Body || self.blank
    }
}

/// The space between a paragraph and the one which follows it on the same page.
fn space(before: &Block, after: &Block, letter: bool) -> f32 {
    if before.style == Style::Heading && after.style == Style::Heading {
        AFTER_HEADING
    } else if after.style == Style::Heading {
        BEFORE_HEADING
    } else if before.style == Style::Title {
        AFTER_TITLE
    } else if before.style == Style::Heading {
        AFTER_HEADING
    } else if letter {
        IN_A_LETTER
    } else if before.lines > 1 {
        AFTER_WRAPPED
    } else {
        BETWEEN_LINES
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct Place {
    pub paragraph: usize,
    pub line: usize,
    pub page: usize,
    /// From the top margin.
    pub top: f32,
}

pub(crate) struct Placed {
    pub pages: usize,
    pub places: Vec<Place>,
}

pub(crate) fn paginate(paragraphs: &[Paragraph], letter: bool) -> Placed {
    let blocks: Vec<Block> = paragraphs
        .iter()
        .map(|paragraph| Block {
            style: paragraph.style,
            blank: paragraph.is_blank(),
            lines: paragraph.lines.len(),
            pitch: paragraph.pitch(),
        })
        .collect();
    place(&blocks, PAGE_HEIGHT - 2.0 * MARGIN, letter)
}

fn place(blocks: &[Block], height: f32, letter: bool) -> Placed {
    let (mut page, mut y) = (0, 0.0_f32);
    let mut places = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        // A page break below starts again at the margin, and a paragraph which
        // starts there gets no space: no page starts with one.
        if y > 0.0 {
            y += space(&blocks[index - 1], block, letter);
        }
        if block.stays_with_next() && y > 0.0 {
            let need = needed(&blocks[index..], letter);
            if y + need > height && need <= height {
                (page, y) = (page + 1, 0.0);
            }
        }
        let mut done = 0;
        while done < block.lines {
            // A later page starts with text: a blank line is left out there.
            if block.blank && y == 0.0 && page > 0 {
                break;
            }
            let left = block.lines - done;
            // A hundredth of a point against rounding.
            let fit = ((height - y + 0.01) / block.pitch).max(0.0) as usize;
            let take = if fit >= left {
                left
            } else if block.stays_with_next() {
                if y > 0.0 { 0 } else { fit.max(1) }
            } else {
                let take = fit.min(left.saturating_sub(TOGETHER));
                if take >= TOGETHER {
                    take
                } else if y > 0.0 {
                    0
                } else {
                    fit.max(1)
                }
            };
            for line in done..done + take {
                places.push(Place {
                    paragraph: index,
                    line,
                    page,
                    top: y,
                });
                y += block.pitch;
            }
            done += take;
            if done < block.lines {
                (page, y) = (page + 1, 0.0);
            }
        }
    }
    Placed {
        pages: places.last().map_or(1, |place| place.page + 1),
        places,
    }
}

/// The height of a title or heading together with those which follow it and the
/// first lines after them.
fn needed(blocks: &[Block], letter: bool) -> f32 {
    let mut height = 0.0;
    for (index, block) in blocks.iter().enumerate() {
        if index > 0 {
            height += space(&blocks[index - 1], block, letter);
        }
        if !block.stays_with_next() {
            let first = if block.lines <= TOGETHER + 1 {
                block.lines
            } else {
                TOGETHER
            };
            return height + first as f32 * block.pitch;
        }
        height += block.lines as f32 * block.pitch;
    }
    height
}

#[cfg(test)]
mod tests {
    use super::{Block, Style, place};

    fn body(lines: usize) -> Block {
        Block {
            style: Style::Body,
            blank: false,
            lines,
            pitch: 10.0,
        }
    }

    fn heading() -> Block {
        Block {
            style: Style::Heading,
            ..body(1)
        }
    }

    fn title() -> Block {
        Block {
            style: Style::Title,
            ..body(1)
        }
    }

    fn blank() -> Block {
        Block {
            blank: true,
            ..body(1)
        }
    }

    /// The page of every line, paragraph by paragraph, on pages of 100 points.
    fn pages(blocks: &[Block]) -> Vec<Vec<usize>> {
        let mut pages = vec![Vec::new(); blocks.len()];
        for place in place(blocks, 100.0, false).places {
            pages[place.paragraph].push(place.page);
        }
        pages
    }

    #[test]
    fn a_heading_moves_with_the_first_lines_after_it() {
        // Eight lines and their space leave room for the heading alone.
        assert_eq!(
            pages(&[body(8), heading(), body(1)]),
            [vec![0; 8], vec![1], vec![1]]
        );
        assert_eq!(
            pages(&[body(6), heading(), body(1)]),
            [vec![0; 6], vec![0], vec![0]]
        );
    }

    #[test]
    fn two_lines_of_a_paragraph_stay_together_at_a_page_edge() {
        // Room for one line: the paragraph starts on the next page.
        assert_eq!(pages(&[body(8), body(5)])[1], [1; 5]);
        // Room for five of six lines: two go over, not one.
        assert_eq!(pages(&[body(4), body(6)])[1], [0, 0, 0, 0, 1, 1]);
        // Three lines cannot be split.
        assert_eq!(pages(&[body(7), body(3)])[1], [1; 3]);
    }

    #[test]
    fn a_paragraph_longer_than_a_page_goes_on() {
        let lines = &pages(&[body(25)])[0];
        assert_eq!(lines.len(), 25);
        assert_eq!(lines.last(), Some(&2));
    }

    /// The space above every paragraph but the first, when all stand on one page.
    fn spaces(blocks: &[Block], letter: bool) -> Vec<f32> {
        let places = place(blocks, 1000.0, letter).places;
        let starts: Vec<_> = places.iter().filter(|place| place.line == 0).collect();
        starts
            .windows(2)
            .map(|two| {
                let above = &blocks[two[0].paragraph];
                two[1].top - two[0].top - above.lines as f32 * above.pitch
            })
            .collect()
    }

    #[test]
    fn paragraphs_stand_apart_by_what_they_are() {
        let cv = [
            title(),
            body(1),
            heading(),
            body(1),
            body(2),
            body(1),
            body(1),
            heading(),
            heading(),
            body(1),
        ];
        assert_eq!(
            spaces(&cv, false),
            [4.0, 12.0, 3.0, 3.0, 6.0, 3.0, 12.0, 3.0, 3.0]
        );
        let letter = [
            title(),
            body(1),
            body(1),
            body(3),
            body(1),
            heading(),
            body(1),
        ];
        assert_eq!(spaces(&letter, true), [4.0, 8.0, 8.0, 8.0, 12.0, 3.0]);
        assert_eq!(spaces(&[title(), heading()], false), [12.0]);
    }

    #[test]
    fn no_page_starts_with_a_space() {
        for blocks in [[body(9), heading(), body(1)], [body(10), body(1), body(1)]] {
            let places = place(&blocks, 100.0, false).places;
            let second = places.iter().find(|place| place.page == 1).expect("a page");
            assert_eq!(second.top, 0.0);
        }
    }

    #[test]
    fn no_later_page_starts_with_a_blank_line() {
        // The blank line does not fit, then fits and what follows does not.
        for blocks in [
            vec![body(10), blank(), body(1)],
            vec![body(10), blank(), heading(), body(1)],
            vec![body(8), blank(), blank(), body(1)],
            vec![body(8), blank(), heading(), body(1)],
        ] {
            let placed = place(&blocks, 100.0, true);
            let first = placed.places.iter().find(|place| place.page == 1);
            let first = first.expect("a second page");
            assert!(!blocks[first.paragraph].blank);
            assert_eq!(first.top, 0.0);
        }
        // Blank lines which no text follows make no page.
        assert_eq!(place(&[body(10), blank(), blank()], 100.0, false).pages, 1);
        // The first page keeps the blank lines at its top.
        assert_eq!(pages(&[blank(), blank(), body(1)]), [[0], [0], [0]]);
    }

    #[test]
    fn a_heading_moves_when_only_the_spaces_leave_too_little_room() {
        // The headings and the first line after them are 36 points high with
        // their spaces and 30 without, and 35 are left.
        assert_eq!(
            pages(&[body(2), body(3), heading(), heading(), body(1)]),
            [vec![0; 2], vec![0; 3], vec![1], vec![1], vec![1]]
        );
    }

    #[test]
    fn a_heading_with_a_blank_line_after_it_is_not_left_at_the_end_of_a_page() {
        // Room for the heading and the blank line, not for what follows them.
        assert_eq!(
            pages(&[body(6), heading(), blank(), body(1)]),
            [vec![0; 6], vec![1], vec![1], vec![1]]
        );
    }

    #[test]
    fn no_single_last_line_of_a_paragraph_goes_to_the_next_page() {
        for before in 1..10 {
            for lines in 2..12 {
                let on = &pages(&[body(before), body(lines)])[1];
                for page in [0, 1, 2] {
                    assert_ne!(
                        on.iter().filter(|&&on| on == page).count(),
                        1,
                        "{before} then {lines}"
                    );
                }
            }
        }
    }
}
