use crate::error::AppError;
use crate::services::security::{self, SecurityStatus};
use crate::state::AppState;

use super::{conn, read_conn};

pub fn security_status(state: &AppState) -> Result<SecurityStatus, AppError> {
    read_conn(state).and_then(|conn| security::status(&conn, &state.encryption))
}

/// Refuse replacement of an existing verifier outside the re-key path (Req 15.2).
pub fn security_set_master_password(password: String, state: &AppState) -> Result<(), AppError> {
    conn(state)
        .and_then(|conn| security::set_initial_master_password(&conn, &state.encryption, &password))
}

pub fn security_change_master_password(
    current_password: String,
    new_password: String,
    state: &AppState,
) -> Result<(), AppError> {
    conn(state).and_then(|conn| {
        security::change_master_password(&conn, &state.encryption, &current_password, &new_password)
    })
}

pub fn security_unlock(password: String, state: &AppState) -> Result<(), AppError> {
    unlock_with_state(state, &password)
}

fn unlock_with_state(state: &AppState, password: &str) -> Result<(), AppError> {
    conn(state).and_then(|conn| security::unlock(&conn, &state.encryption, password))
}

pub fn security_lock(state: &AppState) -> Result<(), AppError> {
    super::ensure_ready(state).and_then(|_| security::lock(&state.encryption))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::EncryptionState;
    use crate::storage::{create_memory_pool, init_schema, DbPool};
    use std::sync::Mutex;

    fn test_pool() -> DbPool {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();
        pool
    }

    #[test]
    fn set_master_password_gate_allows_first_set() {
        let pool = test_pool();
        let conn = pool.get().unwrap();
        let enc = Mutex::new(EncryptionState::default());
        security::set_initial_master_password(&conn, &enc, "password123").unwrap();
        assert!(security::status(&conn, &enc).unwrap().has_master_password);
    }

    #[test]
    fn set_master_password_gate_rejects_second_set_without_replacing_verifier() {
        let pool = test_pool();
        let conn = pool.get().unwrap();
        let enc = Mutex::new(EncryptionState::default());
        security::set_initial_master_password(&conn, &enc, "password123").unwrap();
        let before = security::status(&conn, &enc).unwrap();
        let key = enc.lock().unwrap().derived_key.clone().unwrap();
        let envelope = security::encrypt("private body", &key).unwrap();

        let err = security::set_initial_master_password(&conn, &enc, "replacement123").unwrap_err();
        assert_eq!(err.code_str(), "CONFLICT");

        let after = security::status(&conn, &enc).unwrap();
        assert_eq!(after.has_master_password, before.has_master_password);
        assert_eq!(after.is_locked, before.is_locked);
        assert_eq!(
            security::decrypt(&envelope, &key).unwrap(),
            "private body",
            "existing ENC:: ciphertext must stay readable under the original key"
        );
        security::lock(&enc).unwrap();
        security::unlock(&conn, &enc, "password123").unwrap();
    }
    #[test]
    fn pending_unlock_cannot_enter_legacy_rekey_path() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = crate::commands::startup::state_from_base(tmp.path());
        crate::commands::startup::run_startup(&state).unwrap();
        let before = crate::commands::conn(&state)
            .unwrap()
            .query_row("SELECT COUNT(*) FROM settings", [], |r| r.get::<_, i64>(0))
            .unwrap();
        state
            .begin_handoff(std::time::Duration::ZERO)
            .unwrap()
            .pending_restart();
        assert_eq!(
            unlock_with_state(&state, "unused").unwrap_err().code_str(),
            "CONFLICT"
        );
        assert_eq!(
            crate::commands::read_conn(&state)
                .unwrap()
                .query_row("SELECT COUNT(*) FROM settings", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            before
        );
    }
}
