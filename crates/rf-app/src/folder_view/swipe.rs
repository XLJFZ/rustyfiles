//! One history step per Direct Manipulation gesture, including its inertia.

#[derive(Debug, PartialEq)]
pub(super) enum Action {
    Scroll,
    Consume,
    Back,
    Forward,
}

#[derive(Default)]
pub(super) enum Swipe {
    #[default]
    Idle,
    Tracking { x: f32, vertical: f32 },
    Handled,
}

impl Swipe {
    pub(super) fn update(&mut self, started: bool, dx: f32, dy: f32) -> Action {
        if started {
            *self = Self::Tracking { x: 0., vertical: 0. };
        }
        let (x, vertical) = match self {
            Self::Idle => return Action::Scroll,
            Self::Handled => return Action::Consume,
            Self::Tracking { x, vertical } => (x, vertical),
        };
        *x += dx;
        *vertical += dy.abs();
        // Once a scroll has a clear vertical component, even a sideways tail
        // must not take the user out of the folder.
        if *vertical >= 12. && x.abs() < 2. * *vertical {
            *self = Self::Idle;
            return Action::Scroll;
        }
        if x.abs() >= 96. {
            let back = *x > 0.;
            *self = Self::Handled;
            return if back { Action::Back } else { Action::Forward };
        }
        if x.abs() >= 12. && x.abs() >= 2. * *vertical { Action::Consume } else { Action::Scroll }
    }
}

#[cfg(test)]
mod tests {
    use super::{Action::*, Swipe};

    #[test]
    fn one_step_including_inertia_then_a_new_swipe() {
        let mut swipe = Swipe::Idle;
        assert_eq!(swipe.update(true, 45., 1.), Consume);
        assert_eq!(swipe.update(false, 60., -2.), Back);
        assert_eq!(swipe.update(false, 200., 0.), Consume);
        assert_eq!(swipe.update(false, -140., 0.), Consume);
        assert_eq!(swipe.update(true, -100., 0.), Forward);
    }

    #[test]
    fn vertical_and_diagonal_scrolls_stay_scrolls() {
        let mut swipe = Swipe::Idle;
        assert_eq!(swipe.update(true, 3., 15.), Scroll);
        assert_eq!(swipe.update(false, 120., 0.), Scroll);
        assert_eq!(swipe.update(true, -110., -90.), Scroll);
    }

    #[test]
    fn no_start_no_navigation_and_short_swipes_do_not_add_up() {
        let mut swipe = Swipe::Idle;
        assert_eq!(swipe.update(false, 160., 0.), Scroll);
        assert_eq!(swipe.update(true, 65., 0.), Consume);
        assert_eq!(swipe.update(true, 65., 0.), Consume);
        assert_eq!(swipe.update(false, -65., 0.), Scroll);
    }
}
