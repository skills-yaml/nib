//! Text the MCP server may send, save or print.
//!
//! Errors can contain paths, and a path can contain a configured secret. The
//! field of [`PublicText`] is private to this module, so an error becomes
//! public text only as fixed text or through [`McpRedactor`].

use super::MAX_MCP_VALIDATION_ERROR_BYTES;
use crate::config::NibConfig;
use crate::tools::executor::{
    control_safe_public_value, redact_text_with_encoded_sensitive_values,
    redact_value_with_encoded_sensitive_values, sensitive_environment_values,
};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) struct PublicText(String);

impl PublicText {
    pub(crate) fn prefixed(&self, prefix: &'static str) -> Self {
        Self(format!("{prefix}{}", self.0))
    }

    pub(crate) fn join(&self, separator: &'static str, other: &Self) -> Self {
        Self(format!("{}{separator}{}", self.0, other.0))
    }
}

impl From<&'static str> for PublicText {
    fn from(text: &'static str) -> Self {
        Self(text.to_string())
    }
}

impl From<PublicText> for String {
    fn from(text: PublicText) -> Self {
        text.0
    }
}

impl std::fmt::Display for PublicText {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::ops::Deref for PublicText {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

/// The secrets the MCP server knows. Has no `Debug`, so they are not printed.
#[derive(Clone)]
pub(crate) struct McpRedactor(Arc<Vec<String>>);

impl McpRedactor {
    /// The secrets of the configuration and of the profile environment.
    pub(crate) fn new(config: &NibConfig, profile_env: &HashMap<String, String>) -> Self {
        let mut secrets = config.public_session_sensitive_values();
        secrets.extend(sensitive_environment_values(profile_env));
        Self(Arc::new(secrets))
    }

    /// For errors that arise before or without a loaded profile.
    pub(crate) fn config_only(config: &NibConfig) -> Self {
        Self(Arc::new(config.public_session_sensitive_values()))
    }

    #[cfg(test)]
    pub(crate) fn of_store(store: &crate::session::SessionStore) -> Self {
        Self(Arc::new(store.public_sensitive_values().to_vec()))
    }

    pub(crate) fn text(&self, text: &str) -> PublicText {
        let redacted = redact_text_with_encoded_sensitive_values(text, self.0.iter().cloned());
        PublicText(crate::interactive::control_safe_text(&redacted, true))
    }

    pub(crate) fn value(&self, value: Value) -> Value {
        control_safe_public_value(redact_value_with_encoded_sensitive_values(
            value,
            self.0.iter().cloned(),
        ))
    }

    /// A tool call that failed validation, bounded in size.
    pub(crate) fn validation_error(&self, error: &str) -> PublicText {
        PublicText(crate::interactive::bounded_public_text(
            error,
            &self.0,
            MAX_MCP_VALIDATION_ERROR_BYTES,
            false,
        ))
    }
}
