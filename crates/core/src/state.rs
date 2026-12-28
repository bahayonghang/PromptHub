//! Shared application state.
//!
//! [`AppState`] holds the process-wide resources that operations and services
//! depend on: the SQLite connection pool, the resolved [`RuntimePaths`],
//! the in-memory encryption state, the in-flight AI/sync request registry,
//! and a `ready` flag that gates command
//! execution until startup initialization completes (design: "Application State
//! and Startup Sequence"; Requirements 2.2, 4.6, 4.7).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::AppError;
use crate::logging;
use crate::storage::DbPool;

/// Handle for an in-flight cancellable request (AI/sync).
///
/// A [`CancellationToken`] the AI_Client (task 11.1) registers when an outbound
/// request starts and cancels to abort that request and stop emitting further
/// events for it (Requirement 16.7).
#[derive(Debug, Clone)]
pub struct RequestHandle {
    token: CancellationToken,
    generation: uuid::Uuid,
}

impl std::ops::Deref for RequestHandle {
    type Target = CancellationToken;
    fn deref(&self) -> &Self::Target {
        &self.token
    }
}

pub(crate) struct RegisteredRequest<'a> {
    state: &'a AppState,
    id: String,
    pub handle: RequestHandle,
}
impl Drop for RegisteredRequest<'_> {
    fn drop(&mut self) {
        if let Ok(mut requests) = logging::lock_mutex(&self.state.requests, "request registry") {
            if requests
                .get(&self.id)
                .is_some_and(|current| current.generation == self.handle.generation)
            {
                requests.remove(&self.id);
            }
        }
    }
}

/// The set of per-user runtime directories resolved at startup.
///
/// These mirror the five directories the Data_Path_Manager resolves under the
/// platform's per-user application-data root (data, media, rule, backup, log).
/// Defined minimally here; task 23.1 wires up the real resolution and
/// writability checks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimePaths {
    /// Structured application data (SQLite database) directory.
    pub data: PathBuf,
    /// Saved image/video media directory.
    pub media: PathBuf,
    /// Platform rule files directory.
    pub rule: PathBuf,
    /// Backup archives directory.
    pub backup: PathBuf,
    /// Application log directory.
    pub log: PathBuf,
}

/// Key-free admission token. The owner prevents a completion from a closed
/// library matching a newly opened one at the same generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthorizationSnapshot {
    owner: uuid::Uuid,
    generation: u64,
    unlocked: bool,
}

impl AuthorizationSnapshot {
    pub fn generation(self) -> u64 {
        self.generation
    }

    pub fn is_unlocked(self) -> bool {
        self.unlocked
    }
}

/// Watchers receive owned snapshots only: retaining a watch borrow would
/// otherwise let a subscriber block the next lock or key replacement.
pub struct AuthorizationSubscription(watch::Receiver<AuthorizationSnapshot>);

impl AuthorizationSubscription {
    /// False after any transition since subscription or the last observed change.
    /// The synchronous desktop reply intentionally never advances this cursor.
    pub fn is_current(&self) -> bool {
        matches!(self.0.has_changed(), Ok(false))
    }
    /// Reads the latest snapshot and marks it seen.
    pub fn load(&mut self) -> AuthorizationSnapshot {
        *self.0.borrow_and_update()
    }

    /// Intermediate updates may coalesce; a lock followed immediately by an
    /// unlock still produces a different generation.
    pub async fn changed(&mut self) -> Result<AuthorizationSnapshot, watch::error::RecvError> {
        self.0.changed().await?;
        Ok(self.load())
    }
}

/// The key and its authorization are updated under the same encryption mutex.
/// Neither the key nor the authorization token is part of a wire response.
#[derive(ZeroizeOnDrop)]
pub struct EncryptionState {
    pub(crate) derived_key: Option<Vec<u8>>,
    #[zeroize(skip)]
    authorization: watch::Sender<AuthorizationSnapshot>,
}

impl Default for EncryptionState {
    fn default() -> Self {
        Self {
            derived_key: None,
            authorization: watch::Sender::new(AuthorizationSnapshot {
                owner: uuid::Uuid::new_v4(),
                generation: 0,
                unlocked: false,
            }),
        }
    }
}

impl EncryptionState {
    /// Returns `true` when a derived key is currently cached (unlocked).
    pub fn is_unlocked(&self) -> bool {
        self.derived_key.is_some()
    }

    pub(crate) fn replace_key(&mut self, key: Option<Vec<u8>>) {
        self.derived_key.zeroize();
        self.derived_key = key;
        self.authorization.send_modify(|snapshot| {
            snapshot.generation += 1;
            snapshot.unlocked = self.is_unlocked();
        });
    }
}

/// Content admission is separate from startup readiness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessPhase {
    Running,
    Quiescing,
    PendingRestart,
    FailedClosed,
}

#[derive(Debug)]
struct Admission {
    phase: AccessPhase,
    active: usize,
}

#[derive(Debug)]
struct OperationGate {
    admission: Mutex<Admission>,
    changed: Condvar,
    // AppState drops its pool before this gate; every outstanding command also
    // retains the gate until after its own database handle has been dropped.
    owner: Option<crate::ownership::Ownership>,
}

impl Default for OperationGate {
    fn default() -> Self {
        Self {
            admission: Mutex::new(Admission {
                phase: AccessPhase::Running,
                active: 0,
            }),
            changed: Condvar::new(),
            owner: None,
        }
    }
}

/// Own this lease through every await and final content write.
/// Drop database/file handles before dropping the lease.
#[derive(Debug)]
pub struct OperationLease {
    gate: Arc<OperationGate>,
    pub read_only: bool,
}

impl Drop for OperationLease {
    fn drop(&mut self) {
        let mut admission = self
            .gate
            .admission
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        admission.active -= 1;
        self.gate.changed.notify_all();
    }
}

/// Exclusive replacement owner. An ordinary error restores admission.
/// Publication and failed rollback must explicitly close mutation admission.
#[derive(Debug)]
pub struct HandoffLease {
    gate: Arc<OperationGate>,
    resume: bool,
}

impl HandoffLease {
    pub fn protect_mutation(&mut self) {
        self.resume = false;
    }
    pub fn rollback_complete(&mut self) {
        self.resume = true;
    }
    pub fn pending_restart(&mut self) {
        self.finish(AccessPhase::PendingRestart);
    }
    pub fn fail_closed(&mut self) {
        self.finish(AccessPhase::FailedClosed);
    }
    fn finish(&mut self, phase: AccessPhase) {
        let mut admission = self
            .gate
            .admission
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        admission.phase = phase;
        self.resume = false;
        self.gate.changed.notify_all();
    }
}

impl Drop for HandoffLease {
    fn drop(&mut self) {
        if self.resume {
            self.finish(AccessPhase::Running);
        }
    }
}

/// Process-wide application state shared across all commands.
pub struct AppState {
    /// SQLite connection pool. `None` until the Storage_Engine initializes it
    /// during startup. Guarded so it can be installed after the state is managed.
    pub pool: Mutex<Option<DbPool>>,
    /// Resolved per-user runtime directories.
    pub paths: RuntimePaths,
    /// Stable bootstrap authority; never follows the selected data directory.
    pub config_path: PathBuf,
    /// An explicit live launch retains the validated file across deferred startup.
    pub(crate) selected_database: Option<crate::storage::ExistingDatabase>,
    operations: Arc<OperationGate>,
    /// In-memory encryption key and authorization generation.
    pub encryption: Mutex<EncryptionState>,
    /// Registry of in-flight AI/sync requests keyed by request id.
    pub requests: Mutex<HashMap<String, RequestHandle>>,
    /// Gates command execution; `false` until startup initialization succeeds.
    ready: AtomicBool,
    /// Fatal initialization error, set when the startup sequence fails so the
    /// Frontend can surface it (Requirements 4.7, 23.3). `None` while startup is
    /// in progress or has succeeded. Stores the original [`AppError`] so
    /// `ensure_ready` can return the original [`ErrorCode`] instead of wrapping
    /// the message as `INTERNAL`.
    init_error: Mutex<Option<crate::error::AppError>>,
}

impl AppState {
    /// Creates a new, not-yet-ready state with the given runtime paths.
    pub fn new(paths: RuntimePaths) -> Self {
        let config = paths.data.join("data-path.json");
        Self::with_config_path(paths, config)
    }

    pub fn with_config_path(paths: RuntimePaths, config_path: PathBuf) -> Self {
        Self::with_root_owner(paths, config_path, None)
    }

    pub(crate) fn with_root_owner(
        paths: RuntimePaths,
        config_path: PathBuf,
        owner: Option<crate::ownership::Ownership>,
    ) -> Self {
        Self {
            pool: Mutex::new(None),
            config_path,
            selected_database: None,
            operations: Arc::new(OperationGate {
                owner,
                ..OperationGate::default()
            }),
            paths,
            encryption: Mutex::new(EncryptionState::default()),
            requests: Mutex::new(HashMap::new()),
            ready: AtomicBool::new(false),
            init_error: Mutex::new(None),
        }
    }

    /// Capture before dispatching work, not when it completes.
    pub fn authorization_snapshot(&self) -> Result<AuthorizationSnapshot, AppError> {
        let state = logging::lock_mutex(&self.encryption, "encryption state")?;
        let snapshot = *state.authorization.borrow();
        Ok(snapshot)
    }

    pub fn subscribe_authorization(&self) -> Result<AuthorizationSubscription, AppError> {
        let state = logging::lock_mutex(&self.encryption, "encryption state")?;
        Ok(AuthorizationSubscription(state.authorization.subscribe()))
    }

    /// Check and publish as one operation relative to lock and key replacement.
    /// A locked snapshot may publish redacted results. Only swap the completed
    /// value here: do not await, perform I/O, or re-enter the encryption mutex.
    pub fn publish_if_current(
        &self,
        admitted: AuthorizationSnapshot,
        publish: impl FnOnce(),
    ) -> Result<bool, AppError> {
        let state = logging::lock_mutex(&self.encryption, "encryption state")?;
        if *state.authorization.borrow() != admitted {
            return Ok(false);
        }
        publish();
        Ok(true)
    }

    pub(crate) fn with_admitted_key<T>(
        &self,
        admitted: AuthorizationSnapshot,
        operation: impl FnOnce(Option<&[u8]>) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let state = logging::lock_mutex(&self.encryption, "encryption state")?;
        if *state.authorization.borrow() != admitted {
            return Err(AppError::unauthorized(
                "library access changed before mutation",
            ));
        }
        operation(state.derived_key.as_deref())
    }

    pub fn owns_root(&self) -> bool {
        self.root_owner().is_some()
    }
    pub(crate) fn root_owner(&self) -> Option<&crate::ownership::Ownership> {
        self.operations.owner.as_ref()
    }

    pub fn admit(&self, write: bool) -> Result<OperationLease, AppError> {
        let mut admission = logging::lock_mutex(&self.operations.admission, "operation admission")?;
        let read_only = admission.phase == AccessPhase::PendingRestart;
        let allowed = match admission.phase {
            AccessPhase::Running => true,
            AccessPhase::PendingRestart => !write,
            _ => false,
        };
        if !allowed {
            return Err(AppError::conflict("content operations are blocked by a data-directory handoff; restart may be required"));
        }
        admission.active += 1;
        Ok(OperationLease {
            gate: Arc::clone(&self.operations),
            read_only,
        })
    }

    pub fn access_phase(&self) -> AccessPhase {
        self.operations
            .admission
            .lock()
            .map(|a| a.phase)
            .unwrap_or(AccessPhase::FailedClosed)
    }

    #[cfg(test)]
    pub(crate) fn wait_for_quiescing(&self) {
        let admission = self.operations.admission.lock().unwrap();
        let (admission, result) = self
            .operations
            .changed
            .wait_timeout_while(admission, Duration::from_secs(5), |a| {
                a.phase == AccessPhase::Running
            })
            .unwrap();
        assert!(!result.timed_out(), "handoff did not enter quiescing");
        assert_eq!(admission.phase, AccessPhase::Quiescing);
    }

    /// Call from a blocking worker. Condvar waiting releases the admission mutex.
    pub fn begin_handoff(&self, timeout: Duration) -> Result<HandoffLease, AppError> {
        self.quiesce(timeout, false)?;
        Ok(HandoffLease {
            gate: Arc::clone(&self.operations),
            resume: true,
        })
    }

    /// A successful exit is terminal. Keep admission closed through IPC and
    /// window teardown, including when only reads were allowed before exit.
    pub fn drain_for_exit(&self, timeout: Duration) -> Result<(), AppError> {
        self.quiesce(timeout, true)
    }

    fn quiesce(&self, timeout: Duration, exiting: bool) -> Result<(), AppError> {
        let mut admission = logging::lock_mutex(&self.operations.admission, "operation admission")?;
        let previous = admission.phase;
        if previous == AccessPhase::Quiescing || (!exiting && previous != AccessPhase::Running) {
            return Err(AppError::conflict(
                "a data-directory handoff is already pending",
            ));
        }
        admission.phase = AccessPhase::Quiescing;
        self.operations.changed.notify_all();
        let deadline = Instant::now() + timeout;
        while admission.active != 0 {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                admission.phase = previous;
                self.operations.changed.notify_all();
                return Err(AppError::conflict(
                    "content operations did not drain within the data-directory handoff deadline",
                ));
            }
            let (next, _) = self
                .operations
                .changed
                .wait_timeout(admission, remaining)
                .map_err(|_| AppError::internal("operation admission lock is poisoned"))?;
            admission = next;
        }
        Ok(())
    }

    /// Returns whether the backend has completed initialization and may serve
    /// commands.
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }

    /// Sets the `ready` flag. Called once startup initialization completes (or
    /// fails) to enable or keep commands gated.
    pub fn set_ready(&self, ready: bool) {
        self.ready.store(ready, Ordering::Release);
    }

    /// Installs the SQLite connection pool produced by the Storage_Engine during
    /// startup. Replaces any previously installed pool.
    pub fn set_pool(&self, pool: DbPool) -> Result<(), AppError> {
        *logging::lock_mutex(&self.pool, "database pool")? = Some(pool);
        Ok(())
    }

    /// Removes the installed SQLite pool. Pooled connections close when the last
    /// handle is dropped. Restore uses this so live database files are not held
    /// open across a sidecar directory replace.
    pub fn take_pool(&self) -> Result<Option<DbPool>, AppError> {
        Ok(logging::lock_mutex(&self.pool, "database pool")?.take())
    }

    /// Records a fatal initialization error and clears the `ready` flag so every
    /// command stays gated and the Frontend can surface the failure
    /// (Requirements 4.7, 23.3). Recovers a poisoned mutex so the original code
    /// is still available to `ensure_ready`.
    pub fn set_init_error(&self, error: AppError) {
        self.set_ready(false);
        match self.init_error.lock() {
            Ok(mut slot) => *slot = Some(error),
            Err(poisoned) => {
                logging::event(
                    logging::Level::Error,
                    "mutex",
                    "init error lock is poisoned",
                );
                *poisoned.into_inner() = Some(error);
            }
        }
    }

    /// Returns the original fatal [`AppError`] recorded during startup, if any.
    pub fn init_failure(&self) -> Option<AppError> {
        match self.init_error.lock() {
            Ok(slot) => slot.clone(),
            Err(poisoned) => {
                logging::event(
                    logging::Level::Error,
                    "mutex",
                    "init error lock is poisoned",
                );
                poisoned.into_inner().clone()
            }
        }
    }

    /// Returns the fatal initialization error as a display string, if any.
    pub fn init_error(&self) -> Option<String> {
        self.init_failure().map(|error| error.to_string())
    }

    /// Registers a fresh [`CancellationToken`] for an in-flight request and
    /// returns it. Any token previously registered under `request_id` is
    /// cancelled and replaced so a reused id can never leave a stale request
    /// running (Requirement 16.7).
    pub fn register_request(&self, request_id: &str) -> Result<RequestHandle, AppError> {
        let token = RequestHandle {
            token: CancellationToken::new(),
            generation: uuid::Uuid::new_v4(),
        };
        let mut requests = logging::lock_mutex(&self.requests, "request registry")?;
        if let Some(previous) = requests.insert(request_id.to_string(), token.clone()) {
            previous.cancel();
        }
        Ok(token)
    }

    pub(crate) fn register_owned_request(
        &self,
        id: &str,
    ) -> Result<RegisteredRequest<'_>, AppError> {
        Ok(RegisteredRequest {
            state: self,
            id: id.to_owned(),
            handle: self.register_request(id)?,
        })
    }

    /// Cancels the in-flight request registered under `request_id`, if any, and
    /// removes it from the registry. Returns `true` when a request was found and
    /// cancelled (Requirement 16.7).
    pub fn cancel_request(&self, request_id: &str) -> Result<bool, AppError> {
        let token = logging::lock_mutex(&self.requests, "request registry")?.remove(request_id);
        Ok(match token {
            Some(token) => {
                token.cancel();
                true
            }
            None => false,
        })
    }

    /// Removes a request from the registry without cancelling it. Called when a
    /// request finishes normally so completed ids do not accumulate. A no-op when
    /// the id is absent (already cancelled/removed).
    pub fn finish_request(&self, request_id: &str) -> Result<(), AppError> {
        logging::lock_mutex(&self.requests, "request registry")?.remove(request_id);
        Ok(())
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new(RuntimePaths::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutdown_preserves_the_previous_admission_mode_on_timeout() {
        for read_only in [false, true] {
            let state = AppState::default();
            if read_only {
                state
                    .begin_handoff(Duration::ZERO)
                    .unwrap()
                    .pending_restart();
            }
            let read = state.admit(false).unwrap();
            let previous = state.access_phase();
            assert_eq!(
                state.drain_for_exit(Duration::ZERO).unwrap_err().code_str(),
                "CONFLICT"
            );
            assert_eq!(state.access_phase(), previous);
            drop(read);
            state.drain_for_exit(Duration::ZERO).unwrap();
            assert!(state.admit(true).is_err());
            assert!(state.admit(false).is_err());
        }
    }

    #[test]
    fn shutdown_closes_admission_before_waiting_for_final_persistence() {
        let state = AppState::default();
        let last_write = state.admit(true).unwrap();
        std::thread::scope(|scope| {
            let waiter = scope.spawn(|| state.drain_for_exit(Duration::from_secs(5)));
            state.wait_for_quiescing();
            assert!(state.admit(true).is_err());
            assert!(!waiter.is_finished());
            drop(last_write);
            waiter.join().unwrap().unwrap();
        });
        assert!(state.admit(false).is_err());
    }

    #[test]
    fn new_state_is_not_ready() {
        let state = AppState::default();
        assert!(!state.is_ready());
    }

    #[test]
    fn set_ready_toggles_the_gate() {
        let state = AppState::default();
        state.set_ready(true);
        assert!(state.is_ready());
        state.set_ready(false);
        assert!(!state.is_ready());
    }

    #[test]
    fn pool_starts_empty() {
        let state = AppState::default();
        assert!(state.pool.lock().unwrap().is_none());
    }

    #[test]
    fn new_state_has_no_init_error() {
        let state = AppState::default();
        assert!(state.init_error().is_none());
    }

    #[test]
    fn set_init_error_records_message_and_clears_ready() {
        let state = AppState::default();
        state.set_ready(true);
        state.set_init_error(AppError::io("data directory not writable"));
        assert_eq!(
            state.init_failure().map(|error| error.code_str()),
            Some("IO")
        );
        assert_eq!(
            state.init_error().as_deref(),
            Some("[IO] data directory not writable")
        );
        assert!(!state.is_ready());
    }

    #[test]
    fn encryption_state_defaults_to_locked_without_key() {
        let state = AppState::default();
        let enc = state.encryption.lock().unwrap();
        assert!(enc.derived_key.is_none());
        assert!(!enc.is_unlocked());
    }

    #[tokio::test]
    async fn authorization_revokes_locked_work_and_rejects_a_different_library() {
        let state = AppState::default();
        let mut updates = state.subscribe_authorization().unwrap();
        let admitted = updates.load();
        let other = AppState::default();
        assert!(!other
            .publish_if_current(admitted, || panic!("published to another library"))
            .unwrap());

        // An explicit lock must invalidate outstanding work even if the
        // previous access state was already locked.
        crate::services::security::lock(&state.encryption).unwrap();
        let revoked = tokio::time::timeout(Duration::from_secs(1), updates.changed())
            .await
            .unwrap()
            .unwrap();
        assert!(!revoked.is_unlocked());
        assert!(revoked.generation() > admitted.generation());
        assert!(!state
            .publish_if_current(admitted, || panic!("published stale data"))
            .unwrap());
        let mut refreshed = false;
        assert!(state
            .publish_if_current(revoked, || refreshed = true)
            .unwrap());
        assert!(refreshed);
    }

    #[tokio::test]
    async fn authorization_rejects_a_private_result_after_lock_and_immediate_unlock() {
        use crate::services::{prompt, security};

        let temp = tempfile::tempdir().unwrap();
        let pool = crate::storage::create_pool(temp.path().join("prompthub.db")).unwrap();
        let conn = pool.get().unwrap();
        crate::storage::init_schema(&conn).unwrap();
        let state = AppState::default();
        let mut updates = state.subscribe_authorization().unwrap();
        assert!(!updates.load().is_unlocked());

        security::set_master_password(&conn, &state.encryption, "test-password").unwrap();
        let admitted = state.authorization_snapshot().unwrap();
        assert!(admitted.is_unlocked());
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), updates.changed())
                .await
                .unwrap()
                .unwrap(),
            admitted
        );
        let private = prompt::create_secure(
            &conn,
            &state.encryption,
            prompt::PromptCreate {
                title: "Synthetic".into(),
                user_prompt: "synthetic body".into(),
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        let result = prompt::get_secure(&conn, &state.encryption, &private.id).unwrap();
        assert!(!result.user_prompt.is_empty());

        // A slow subscriber can miss the locked value, but not the revocation.
        security::lock(&state.encryption).unwrap();
        let locked = state.authorization_snapshot().unwrap();
        assert!(!locked.is_unlocked());
        assert!(locked.generation() > admitted.generation());
        security::unlock(&conn, &state.encryption, "test-password").unwrap();
        let current = tokio::time::timeout(Duration::from_secs(1), updates.changed())
            .await
            .unwrap()
            .unwrap();
        assert!(current.is_unlocked());
        assert!(current.generation() > locked.generation());
        assert_eq!(current, state.authorization_snapshot().unwrap());

        let mut visible = None;
        assert!(!state
            .publish_if_current(admitted, || visible = Some(result))
            .unwrap());
        assert!(visible.is_none());
        let fresh = prompt::get_secure(&conn, &state.encryption, &private.id).unwrap();
        assert!(state
            .publish_if_current(current, || visible = Some(fresh))
            .unwrap());
        assert_eq!(visible.unwrap().id, private.id);
    }

    #[test]
    fn request_registry_starts_empty() {
        let state = AppState::default();
        assert!(state.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn register_request_inserts_a_live_token() {
        let state = AppState::default();
        let token = state.register_request("req-1").unwrap();
        assert!(!token.is_cancelled());
        assert!(state.requests.lock().unwrap().contains_key("req-1"));
    }

    #[test]
    fn cancel_request_cancels_and_removes_the_token() {
        let state = AppState::default();
        let token = state.register_request("req-1").unwrap();
        assert!(state.cancel_request("req-1").unwrap());
        assert!(token.is_cancelled());
        assert!(!state.requests.lock().unwrap().contains_key("req-1"));
    }

    #[test]
    fn cancel_request_returns_false_for_unknown_id() {
        let state = AppState::default();
        assert!(!state.cancel_request("missing").unwrap());
    }

    #[test]
    fn registering_a_reused_id_cancels_the_previous_token() {
        let state = AppState::default();
        let first = state.register_request("req-1").unwrap();
        let second = state.register_request("req-1").unwrap();
        assert!(first.is_cancelled());
        assert!(!second.is_cancelled());
    }

    #[test]
    fn finish_request_removes_without_cancelling() {
        let state = AppState::default();
        let token = state.register_request("req-1").unwrap();
        state.finish_request("req-1").unwrap();
        assert!(!token.is_cancelled());
        assert!(!state.requests.lock().unwrap().contains_key("req-1"));
    }

    #[test]
    fn poisoned_requests_mutex_returns_internal_without_abort() {
        let state = AppState::default();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = state.requests.lock().unwrap();
            panic!("test poison");
        }));
        assert!(state.requests.lock().is_err());
        let err = state.register_request("req-1").unwrap_err();
        assert_eq!(err.code_str(), "INTERNAL");
        let err = state.cancel_request("req-1").unwrap_err();
        assert_eq!(err.code_str(), "INTERNAL");
        let err = state.finish_request("req-1").unwrap_err();
        assert_eq!(err.code_str(), "INTERNAL");
    }

    #[test]
    fn runtime_paths_hold_five_distinct_fields() {
        let paths = RuntimePaths {
            data: PathBuf::from("/app/data"),
            media: PathBuf::from("/app/media"),
            rule: PathBuf::from("/app/rule"),
            backup: PathBuf::from("/app/backup"),
            log: PathBuf::from("/app/log"),
        };
        let state = AppState::new(paths.clone());
        assert_eq!(state.paths, paths);
    }
    #[test]
    fn admitted_private_read_cannot_cross_a_lock_unlock_cycle() {
        use crate::commands::prompt::prompt_get;
        use crate::services::{prompt, security};

        let state = AppState::default();
        let pool = crate::storage::create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        crate::storage::init_schema(&conn).unwrap();
        state.set_pool(pool).unwrap();
        state.set_ready(true);
        security::set_master_password(&conn, &state.encryption, "test-password").unwrap();
        let private = prompt::create_secure(
            &conn,
            &state.encryption,
            prompt::PromptCreate {
                title: "Synthetic".into(),
                user_prompt: "revoked body".into(),
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        std::thread::scope(|scope| {
            // Hold the pool lock until the real command has acquired its lease.
            let paused = state.pool.lock().unwrap();
            let pending = scope.spawn(|| prompt_get(private.id.clone(), &state));
            let write = scope.spawn(|| {
                crate::commands::prompt::prompt_update(
                    private.id.clone(),
                    prompt::PromptUpdate {
                        is_private: Some(false),
                        ..Default::default()
                    },
                    &state,
                )
            });
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            while state.operations.admission.lock().unwrap().active != 2 {
                assert!(std::time::Instant::now() < deadline, "read did not enter");
                std::thread::yield_now();
            }
            security::lock(&state.encryption).unwrap();
            security::unlock(&conn, &state.encryption, "test-password").unwrap();
            drop(conn);
            drop(paused);
            assert_eq!(
                pending.join().unwrap().unwrap_err().code_str(),
                "UNAUTHORIZED"
            );
            assert_eq!(
                write.join().unwrap().unwrap_err().code_str(),
                "UNAUTHORIZED"
            );
        });
        let fresh = prompt_get(private.id, &state).unwrap();
        assert_eq!(fresh.user_prompt, "revoked body");
        assert!(
            fresh.is_private,
            "a rejected update must not publish the row"
        );
    }

    #[test]
    fn handoff_drains_accepted_operations_and_blocks_later_requests() {
        let state = Arc::new(AppState::default());
        let first = state.admit(true).unwrap();
        let reader = state.admit(false).unwrap();
        let other = Arc::clone(&state);
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let mut handoff = other.begin_handoff(Duration::from_secs(5)).unwrap();
            done_tx.send(()).unwrap();
            handoff.pending_restart();
        });
        state.wait_for_quiescing();
        assert_eq!(state.admit(true).unwrap_err().code_str(), "CONFLICT");
        assert_eq!(state.admit(false).unwrap_err().code_str(), "CONFLICT");
        assert!(state.begin_handoff(Duration::ZERO).is_err());
        drop(first);
        assert!(done_rx.try_recv().is_err());
        drop(reader);
        worker.join().unwrap();
        done_rx.recv().unwrap();
        assert_eq!(state.access_phase(), AccessPhase::PendingRestart);
        assert!(state.admit(false).unwrap().read_only);
        assert!(state.admit(true).is_err());
    }

    #[test]
    fn timeout_preserves_accepted_work_and_reopens_admission() {
        let state = AppState::default();
        let accepted = state.admit(true).unwrap();
        assert_eq!(
            state.begin_handoff(Duration::ZERO).unwrap_err().code_str(),
            "CONFLICT"
        );
        assert_eq!(state.access_phase(), AccessPhase::Running);
        drop(state.admit(true).unwrap());
        drop(accepted);
        drop(state.begin_handoff(Duration::ZERO).unwrap());
    }

    #[test]
    fn cancellation_and_reused_ids_do_not_release_operation_leases() {
        let state = AppState::default();
        let old_lease = state.admit(true).unwrap();
        let old = state.register_owned_request("same").unwrap();
        let new_lease = state.admit(true).unwrap();
        let new = state.register_owned_request("same").unwrap();
        assert!(old.handle.is_cancelled());
        drop(old);
        assert!(state.cancel_request("same").unwrap());
        assert!(new.handle.is_cancelled());
        assert!(state.requests.lock().unwrap().is_empty());
        assert!(state.begin_handoff(Duration::ZERO).is_err());
        drop(new);
        drop(new_lease);
        assert!(state.begin_handoff(Duration::ZERO).is_err());
        drop(old_lease);
        assert!(state.begin_handoff(Duration::ZERO).is_ok());
    }

    #[test]
    fn operation_unwind_releases_count_and_protected_handoff_stays_closed() {
        let state = AppState::default();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _lease = state.admit(true).unwrap();
            panic!("operation failure");
        }));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut handoff = state.begin_handoff(Duration::ZERO).unwrap();
            handoff.protect_mutation();
            panic!("replacement failure");
        }));
        assert!(state.admit(true).is_err());
        assert!(state.admit(false).is_err());
    }
}
