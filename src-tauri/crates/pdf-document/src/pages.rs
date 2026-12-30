//! Which line of which paragraph stands where.

use crate::Style;
use crate::layout::{MARGIN, PAGE_HEIGHT, Paragraph};

/// Space after a paragraph.
const AFTER: f32 = 6.0;
/// As much of a paragraph stays together on each side of a page edge.
const TOGETHER: usize = 2;

/// What page breaking needs to know of a paragraph.
#[derive(Clone, Copy)]
pub(crate) struct Block {
    /// A title or heading.
    pub stays_with_next: bool,
    pub lines: usize,
    pub pitch: f32,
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

pub(crate) fn paginate(paragraphs: &[Paragraph]) -> Placed {
    let blocks: Vec<Block> = paragraphs
        .iter()
        .map(|paragraph| Block {
            stays_with_next: paragraph.style != Style::Body,
            lines: paragraph.lines.len(),
            pitch: paragraph.pitch(),
        })
        .collect();
    place(&blocks, PAGE_HEIGHT - 2.0 * MARGIN)
}

fn place(blocks: &[Block], height: f32) -> Placed {
    let (mut page, mut y) = (0, 0.0_f32);
    let mut places = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        if block.stays_with_next && y > 0.0 {
            let need = needed(&blocks[index..]);
            if y + need > height && need <= height {
                (page, y) = (page + 1, 0.0);
            }
        }
        let mut done = 0;
        while done < block.lines {
            let left = block.lines - done;
            // A hundredth of a point against rounding.
            let fit = ((height - y + 0.01) / block.pitch).max(0.0) as usize;
            let take = if fit >= left {
                left
            } else if block.stays_with_next {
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
        y += AFTER;
    }
    Placed {
        pages: places.last().map_or(1, |place| place.page + 1),
        places,
    }
}

/// The height of a title or heading together with those which follow it and the
/// first lines after them.
fn needed(blocks: &[Block]) -> f32 {
    let mut height = 0.0;
    for block in blocks {
        if block.stays_with_next {
            height += block.lines as f32 * block.pitch + AFTER;
        } else {
            let first = if block.lines <= TOGETHER + 1 {
                block.lines
            } else {
                TOGETHER
            };
            return height + first as f32 * block.pitch;
        }
    }
    height - AFTER
}

#[cfg(test)]
mod tests {
    use super::{Block, place};

    fn body(lines: usize) -> Block {
        Block {
            stays_with_next: false,
            lines,
            pitch: 10.0,
        }
    }

    fn heading() -> Block {
        Block {
            stays_with_next: true,
            lines: 1,
            pitch: 10.0,
        }
    }

    /// The page of every line, paragraph by paragraph, on pages of 100 points.
    fn pages(blocks: &[Block]) -> Vec<Vec<usize>> {
        let mut pages = vec![Vec::new(); blocks.len()];
        for place in place(blocks, 100.0).places {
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
}
