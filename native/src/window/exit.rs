#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Intent {
    Close,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Exit {
    Quit,
    Restart(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Opening(Option<Intent>),
    Active,
    Hidden,
    Ask,
    Waiting(Exit),
    Draining,
    Blocked,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Quit {
    Queue,
    Ignore,
    Guard,
    Wait { restore: bool },
}

impl Phase {
    pub(super) fn covers_content(self) -> bool {
        matches!(
            self,
            Self::Ask | Self::Waiting(_) | Self::Draining | Self::Blocked
        )
    }

    pub(super) fn quit(self, editor_open: bool) -> Quit {
        match self {
            Self::Opening(_) => Quit::Queue,
            Self::Waiting(_) | Self::Draining => Quit::Ignore,
            _ if editor_open => Quit::Guard,
            _ => Quit::Wait {
                restore: self == Self::Hidden,
            },
        }
    }

    pub(super) fn drain(self, saving: bool, maintenance: bool, submitted: usize) -> Option<Exit> {
        match self {
            Self::Waiting(exit) if !saving && !maintenance && submitted == 0 => Some(exit),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_exit_restores_before_wait_even_without_an_editor() {
        assert_eq!(Phase::Hidden.quit(false), Quit::Wait { restore: true });
        assert_eq!(Phase::Hidden.quit(true), Quit::Guard);
        assert_eq!(Phase::Active.quit(false), Quit::Wait { restore: false });
        assert_eq!(Phase::Ask.quit(true), Quit::Guard);
        assert_eq!(Phase::Opening(Some(Intent::Close)).quit(false), Quit::Queue);
        assert_eq!(Phase::Opening(Some(Intent::Quit)).quit(true), Quit::Queue);
    }

    #[test]
    fn quit_and_restart_wait_for_every_submission_before_closing_admission() {
        for exit in [Exit::Quit, Exit::Restart(1)] {
            let pending = Phase::Waiting(exit);
            assert_eq!(pending.quit(false), Quit::Ignore);
            assert_eq!(pending.drain(false, false, 2), None);
            assert_eq!(pending.drain(false, false, 1), None);
            assert_eq!(pending.drain(true, false, 0), None);
            assert_eq!(pending.drain(false, true, 0), None);
            assert_eq!(pending.drain(false, false, 0), Some(exit));
        }
        assert_eq!(Phase::Draining.quit(true), Quit::Ignore);
        assert_eq!(Phase::Draining.drain(false, false, 0), None);
        assert_eq!(Phase::Blocked.drain(false, false, 0), None);
        assert_eq!(Phase::Blocked.quit(false), Quit::Wait { restore: false });
    }
}
