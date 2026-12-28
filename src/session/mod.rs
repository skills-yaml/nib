//! Session persistence: the session database of the user home (T082 phase
//! 4) or, for session directories outside it, JSON files.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::future::Future;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};
use thiserror::Error;
use uuid::Uuid;

pub(crate) mod database;
pub mod memory;
pub mod presence;
pub(crate) mod question_forms;
pub(crate) use question_forms::{
    append_question_event, apply_form_outcome, normalized_record_options, public_form_outcome,
    record_answer, recovery_eligible_for_discussion,
};
pub use question_forms::{
    pending_question_forms, persist_recovered_form_answer, persist_recovered_form_answers,
    persist_recovered_form_outcome, PersistedQuestionForm,
};

mod split_00;
mod split_01;
mod split_02;
mod split_03;

pub(crate) use split_00::*;
pub(crate) use split_01::*;
pub(crate) use split_02::*;
pub(crate) use split_03::*;

pub use split_00::{normalize_plan_goal, normalize_verification_arguments, Plan};
pub use split_00::{
    ChangedPaths, ClarificationRecord, IdentityScope, PathAttachment, PlanStep, ToolCallRecord,
    VerificationAuthority, VerificationStatus,
};
pub use split_00::{
    ClarificationStatus, HumanIntentKind, HumanIntentRecord, MessageOrigin, MessageProvenance,
    SessionMessage,
};
pub use split_00::{
    VerificationAttempt, VerificationExpectedOutcome, VerificationInvocationSpec,
    VerificationObligation,
};
pub use split_01::{
    QueuedFollowUp, Session, SessionDeleteOutcome, SessionError, SessionEvent,
    SessionRecordMetadata, SessionStore, SessionWorkspace, SkillUsageRecord, WorkspaceMode,
};

#[cfg(test)]
#[path = "expiry_tests.rs"]
mod expiry_tests;
#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
