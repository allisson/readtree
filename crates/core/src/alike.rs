//! Which line of an older text became each line of a newer one, when no line stayed the same
//! (docs/spec.md, L5).
//!
//! Git does this for the commits that `git blame` ignores, and the answer must be the one of Git. So the numbers
//! here, and what is kept from one step to the next, are part of the result. Two lines are alike by how many
//! pairs of bytes they share.

use crate::Error;
use std::ops::Range;
use std::sync::Weak;

/// How far from the line in the same place Git looks, inside a change.
const REACH: usize = 10;

/// What two lines must share to be the same one in the rest of the file.
const ENOUGH: u64 = 10;

/// The pairs of bytes of a line, in order, and how many times each one is there.
struct Pairs(Vec<(u32, u32)>);

impl Pairs {
    /// The case and the kind of space do not matter, and neither does how many spaces are together.
    fn of(line: &[u8]) -> Self {
        let mut all = Vec::with_capacity(line.len() + 1);
        let mut last = 0u32;
        for byte in line.iter().chain(b" ") {
            let next: u32 = match *byte {
                b' ' | b'\t' | b'\r' | b'\n' => 0,
                _ => byte.to_ascii_lowercase().into(),
            };
            let pair = last | (next << 8);
            if pair != 0 {
                all.push(pair);
            }
            last = next;
        }
        all.sort_unstable();
        let same = all.chunk_by(|a, b| a == b);
        Self(same.map(|pair| (pair[0], pair.len() as u32)).collect())
    }

    fn shared(&self, other: &Self) -> u64 {
        let (mut a, mut b) = (&self.0[..], &other.0[..]);
        let mut count = 0;
        while let ([(x, in_a), rest_a @ ..], [(y, in_b), rest_b @ ..]) = (a, b) {
            if x == y {
                count += u64::from(*in_a.min(in_b));
            }
            if x <= y {
                a = rest_a;
            }
            if y <= x {
                b = rest_b;
            }
        }
        count
    }

    fn remove(&mut self, other: &Self) {
        self.0.retain_mut(|(pair, count)| {
            if let Ok(ix) = other.0.binary_search_by_key(pair, |(pair, _)| *pair) {
                *count = count.saturating_sub(other.0[ix].1);
            }
            *count > 0
        });
    }
}

/// What is known of a line of the newer text.
#[derive(Clone, Copy)]
enum Match {
    Unknown,
    Nothing,
    Line {
        best: usize,
        second: usize,
        /// Bigger when the best one is much better than the second.
        sure: u64,
    },
}

/// The older text. A part of a line that already became another line does not become a second one.
pub(crate) struct Older(Vec<Pairs>);

impl Older {
    pub fn new<'a>(lines: impl Iterator<Item = &'a [u8]>) -> Self {
        Self(lines.map(Pairs::of).collect())
    }

    /// The older line of each one of `lines`, which took the place of the ones of `old`. The first of them is
    /// at `start` in the newer text. It must be called for the changes in order.
    pub fn of_change(
        &mut self,
        old: Range<usize>,
        start: usize,
        lines: &[&[u8]],
        wanted: &Weak<()>,
    ) -> Result<Vec<Option<usize>>, Error> {
        let lines: Vec<_> = lines.iter().map(|line| Pairs::of(line)).collect();
        let inside = self.inside(old, &lines, wanted)?;
        let all = inside.into_iter().zip(&lines).enumerate();
        all.map(|(ix, (found, line))| match found {
            Match::Line { best, .. } => Ok(Some(best)),
            _ => {
                check(wanted)?;
                Ok(self.anywhere(line, start + ix))
            }
        })
        .collect()
    }

    /// Finds the surest line, and then the ones before and after it on their side, so that the order stays.
    fn inside(
        &mut self,
        old: Range<usize>,
        lines: &[Pairs],
        wanted: &Weak<()>,
    ) -> Result<Vec<Match>, Error> {
        let mut found = vec![Match::Unknown; lines.len()];
        if old.is_empty() || lines.is_empty() {
            return Ok(found);
        }
        let reach = REACH.min(old.len() - 1);
        let width = 2 * reach + 1;
        // How far two lines may be from each other, and look at the same older one.
        let around = (width * lines.len() - 1) / old.len();
        // The older line in the same place, when the two sides do not have the same size.
        let near = |line: usize| old.start + (2 * line + 1) * old.len() / (2 * lines.len());
        // Finding these takes most of the time.
        let mut scores: Vec<Option<u64>> = vec![None; lines.len() * width];
        let slot = |line: usize, at: usize| line * width + at + reach - near(line);

        // A list and not a function that calls itself, because a long change could fill the stack.
        let mut todo = vec![(old.clone(), 0..lines.len())];
        while let Some((old, new)) = todo.pop() {
            check(wanted)?;
            let mut surest = None;
            for line in new.clone() {
                if let Match::Unknown = found[line] {
                    let near = near(line);
                    let from = near.saturating_sub(reach).max(old.start);
                    let (mut best, mut second) = ((0, old.start), (0, old.start));
                    for at in from..(near + reach + 1).min(old.end) {
                        let score = *scores[slot(line, at)].get_or_insert_with(|| {
                            // Of two that are the same, the closest one.
                            self.0[at].shared(&lines[line]) * (1000 - at.abs_diff(near) as u64)
                        });
                        if score > best.0 {
                            second = best;
                            best = (score, at);
                        } else if score > second.0 {
                            second = (score, at);
                        }
                    }
                    found[line] = match best.0 {
                        0 => Match::Nothing,
                        _ => Match::Line {
                            best: best.1,
                            second: second.1,
                            sure: 2 * best.0 - second.0,
                        },
                    };
                }
                if let Match::Line { best, sure, .. } = found[line]
                    && surest.is_none_or(|(_, _, most)| sure > most)
                {
                    surest = Some((line, best, sure));
                }
            }
            let Some((line, at, _)) = surest else {
                continue;
            };
            self.0[at].remove(&lines[line]);
            let from = line.saturating_sub(around).max(new.start);
            for other in from..(line + around + 1).min(new.end) {
                if near(other).abs_diff(at) <= reach {
                    scores[slot(other, at)] = None;
                }
                if let Match::Line { best, second, .. } = found[other]
                    && (other < line && best.max(second) >= at
                        || other > line && best.min(second) <= at)
                {
                    found[other] = Match::Unknown;
                }
            }
            // The last one goes first, and what it finds changes the other.
            if line + 1 < new.end {
                todo.push((at..old.end, line + 1..new.end));
            }
            if new.start < line {
                todo.push((old.start..at + 1, new.start..line));
            }
        }
        Ok(found)
    }

    /// The most alike in the whole text, for a line that no older one of its change became.
    fn anywhere(&self, line: &Pairs, place: usize) -> Option<usize> {
        let mut best = (ENOUGH, None::<usize>);
        for (at, older) in self.0.iter().enumerate() {
            let shared = older.shared(line);
            let is_closer = |best: usize| at.abs_diff(place) <= best.abs_diff(place);
            if shared > best.0 || shared == best.0 && best.1.is_none_or(is_closer) {
                best = (shared, Some(at));
            }
        }
        best.1
    }
}

/// These steps may take long in a file made for it, so they stop too.
fn check(wanted: &Weak<()>) -> Result<(), Error> {
    match wanted.strong_count() {
        0 => Err(Error::Other("nobody needs it anymore".into())),
        _ => Ok(()),
    }
}
