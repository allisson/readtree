//! The places that the person left, to go back to them (docs/spec.md, N2).

use crate::project::{Place, Top, Version};
use gpui::ListOffset;
use gpui_kit::component::diff::DiffLinePosition;
use gpui_kit::component::input::Position;
use readtree_core::RelPath;

const MAX_STEPS: usize = 100;

/// A tab, and where the person was in it.
#[derive(Clone, PartialEq)]
pub struct Step {
    pub path: RelPath,
    pub version: Version,
    pub spot: Spot,
}

#[derive(Clone, PartialEq)]
pub enum Spot {
    /// The file was not on the screen yet, and this is where it was going to.
    Coming(Option<Place>),
    Text {
        cursor: Position,
        top: Top,
    },
    Document(ListOffset),
    Image,
    Diff(Option<DiffLinePosition>),
}

#[derive(Default)]
pub struct Steps {
    back: Vec<Step>,
    forward: Vec<Step>,
}

impl Steps {
    /// The person leaves `here` for a new place.
    pub fn leave(&mut self, here: Step) {
        self.forward.clear();
        push(&mut self.back, here);
    }

    /// Takes the next one in that direction.
    pub fn take(&mut self, forward: bool) -> Option<Step> {
        self.side(forward).pop()
    }

    /// The person goes from `here` to the one that `take` gave.
    pub fn pass(&mut self, forward: bool, here: Step) {
        push(self.side(!forward), here);
    }

    /// The place may not be there anymore, and then it is skipped.
    pub fn has(&self, forward: bool) -> bool {
        match forward {
            true => !self.forward.is_empty(),
            false => !self.back.is_empty(),
        }
    }

    fn side(&mut self, forward: bool) -> &mut Vec<Step> {
        match forward {
            true => &mut self.forward,
            false => &mut self.back,
        }
    }
}

fn push(steps: &mut Vec<Step>, step: Step) {
    if steps.len() == MAX_STEPS {
        steps.remove(0);
    }
    steps.push(step);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_places_and_forgets_the_ones_forward() {
        let step = |line| Step {
            path: RelPath::root(),
            version: Version::Disk,
            spot: Spot::Text {
                cursor: Position::new(line, 0),
                top: Top::default(),
            },
        };
        let mut steps = Steps::default();
        assert!(!steps.has(false) && !steps.has(true));
        for line in 0..=MAX_STEPS as u32 {
            steps.leave(step(line));
        }
        let last = steps.take(false).unwrap();
        assert!(last == step(100));
        steps.pass(false, step(200));
        assert!(steps.has(false) && steps.has(true));
        assert!(steps.take(true).unwrap() == step(200));
        steps.pass(true, last);
        assert_eq!(steps.back.len(), MAX_STEPS);
        assert!(steps.back[0] == step(1));
        steps.take(false);
        steps.pass(false, step(200));
        steps.leave(step(300));
        assert!(steps.take(true).is_none());
    }
}
