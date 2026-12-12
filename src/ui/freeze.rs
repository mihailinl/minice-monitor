//! Hold Ctrl to pause the Processes and Services lists (as in Windows Task
//! Manager): rows stop re-sorting and values stop changing, so a row can be
//! aimed at. Sampling goes on (charts and History keep every second); only
//! the newest list waits here, and lands in one step on release. Losing
//! focus releases too, so a list never stays stuck.

#[derive(Debug)]
pub struct Freeze<A, S> {
    held: bool,
    apps: Option<A>,
    services: Option<S>,
}

impl<A, S> Default for Freeze<A, S> {
    fn default() -> Self {
        Freeze { held: false, apps: None, services: None }
    }
}

/// What arrived while the lists were paused: the newest of each.
pub type Caught<A, S> = (Option<A>, Option<S>);

impl<A, S> Freeze<A, S> {
    pub fn held(&self) -> bool {
        self.held
    }

    /// Ctrl went down or up. `can_pause`: the window is focused and shows a
    /// list that pauses. Returns what to apply when the pause ends.
    pub fn ctrl(&mut self, down: bool, can_pause: bool) -> Caught<A, S> {
        if down && can_pause {
            self.held = true;
            (None, None)
        } else if !down {
            self.release()
        } else {
            (None, None)
        }
    }

    /// Ends the pause (Ctrl up, focus lost, another tab): the newest lists.
    pub fn release(&mut self) -> Caught<A, S> {
        self.held = false;
        (self.apps.take(), self.services.take())
    }

    /// A new process list: back to show now, or kept (the newest wins) while paused.
    pub fn apps(&mut self, a: A) -> Option<A> {
        if self.held {
            self.apps = Some(a);
            None
        } else {
            Some(a)
        }
    }

    pub fn services(&mut self, s: S) -> Option<S> {
        if self.held {
            self.services = Some(s);
            None
        } else {
            Some(s)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_pauses_and_release_catches_up_in_one_step() {
        let mut f: Freeze<u32, &str> = Freeze::default();
        assert_eq!(f.apps(1), Some(1), "not paused: shown at once");
        assert_eq!(f.ctrl(true, true), (None, None));
        assert!(f.held());
        assert_eq!(f.apps(2), None, "paused: kept back");
        assert_eq!(f.apps(3), None);
        assert_eq!(f.services("a"), None);
        assert_eq!(f.ctrl(false, true), (Some(3), Some("a")), "release: only the newest of each");
        assert!(!f.held());
        assert_eq!(f.release(), (None, None), "nothing twice");
        assert_eq!(f.apps(4), Some(4));
    }

    #[test]
    fn focus_loss_unfreezes() {
        let mut f: Freeze<u32, ()> = Freeze::default();
        f.ctrl(true, true);
        f.apps(7);
        // The window loses focus with Ctrl still down: the caller releases.
        assert_eq!(f.release(), (Some(7), None));
        assert!(!f.held());
        assert_eq!(f.apps(8), Some(8), "and the list moves again");
    }

    #[test]
    fn no_pause_where_nothing_pauses() {
        let mut f: Freeze<u32, ()> = Freeze::default();
        f.ctrl(true, false);
        assert!(!f.held(), "Overview, History or an unfocused window: Ctrl does nothing");
        assert_eq!(f.apps(1), Some(1));
    }
}
