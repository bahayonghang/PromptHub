use super::*;
use nsh_core::element::{Runtime, create_root};
use std::{
    pin::pin,
    task::{Context, Waker},
};

#[test]
fn dismissing_an_intervening_close_never_revives_the_old_install_request() {
    let runtime = Runtime::default();
    let _entered = runtime.enter();
    let (owner, host) = create_root(Host::new);
    host.phase.set(Phase::Active);
    let pending = host.exit_epoch();
    host.supersede_install();
    host.phase.set(Phase::Ask);
    host.phase.set(Phase::Active);
    host.approved(Exit::Restart(pending));
    assert_eq!(host.begin_drain(false, false), None);
    host.approved(Exit::Quit);
    assert_eq!(host.begin_drain(false, false), Some(Exit::Quit));
    owner.dispose();
}

#[test]
fn unpolled_work_blocks_exit_until_rejection_or_core_admission() {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    let runtime = Runtime::default();
    let _entered = runtime.enter();
    let (owner, host) = create_root(Host::new);
    host.phase.set(Phase::Active);
    let (reject, first) = oneshot::channel::<()>();
    let (admit, second) = oneshot::channel::<()>();
    let mut first = pin!(host.track(async move {
        let _ = first.await;
    }));
    let mut second = pin!(host.track(async move {
        let _ = second.await;
    }));
    let restart = Exit::Restart(host.exit_epoch());
    host.approved(restart);
    let mut cx = Context::from_waker(Waker::noop());
    assert_eq!(host.begin_drain(false, false), None);
    drop(reject);
    assert!(first.as_mut().poll(&mut cx).is_ready());
    assert!(second.as_mut().poll(&mut cx).is_pending());
    assert_eq!(host.begin_drain(false, false), None);
    let lease = state.admit(true).unwrap();
    admit.send(()).unwrap();
    assert!(second.as_mut().poll(&mut cx).is_ready());
    assert_eq!(host.begin_drain(false, false), Some(restart));
    assert_eq!(host.begin_drain(false, false), None);
    assert!(state.drain_for_exit(Duration::ZERO).is_err());
    drop(lease);
    state.drain_for_exit(Duration::ZERO).unwrap();
    owner.dispose();
}
