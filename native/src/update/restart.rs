use std::{
    process::ExitCode,
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) const RESTART: u8 = 42;
static ARMED: AtomicBool = AtomicBool::new(false);

/// Only a guarded and successfully drained desktop may request activation.
pub fn arm_restart() {
    ARMED.store(true, Ordering::Release);
}

pub fn exit_code(code: ExitCode) -> ExitCode {
    let armed = ARMED.swap(false, Ordering::AcqRel);
    if code == ExitCode::SUCCESS && armed {
        ExitCode::from(RESTART)
    } else if code == ExitCode::from(RESTART) {
        // A renderer error must never activate an inert request left on disk.
        ExitCode::FAILURE
    } else {
        code
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supervisor_restart_is_reserved_for_one_approved_successful_exit() {
        let restart = ExitCode::from(RESTART);
        assert_eq!(exit_code(ExitCode::SUCCESS), ExitCode::SUCCESS);
        assert_eq!(exit_code(restart), ExitCode::FAILURE);
        arm_restart();
        assert_eq!(exit_code(ExitCode::FAILURE), ExitCode::FAILURE);
        assert_eq!(exit_code(ExitCode::SUCCESS), ExitCode::SUCCESS);
        arm_restart();
        assert_eq!(exit_code(ExitCode::SUCCESS), restart);
        assert_eq!(exit_code(ExitCode::SUCCESS), ExitCode::SUCCESS);
    }
}
