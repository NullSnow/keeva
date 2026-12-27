//! Browser credential save/update protocol model and redacted UI projections.
//! Passwords are always held in `Zeroizing<String>` and never cross the view boundary.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use keepass::db::EntryId;
use serde::Deserialize;
use zeroize::Zeroizing;

use super::matching::Target;
use super::requests::{Context, Lifetime, UnlockLease, valid_id};
use super::web_totp::{Capture as WebTotpCapture, WebTotpMatchLevel};

pub(crate) const WEB_CREDENTIAL_CAPABILITY: u32 = 128;
pub(crate) const MAX_CREDENTIAL_PASSWORD_BYTES: usize = 4096;
pub(crate) const MAX_CREDENTIAL_USERNAME_BYTES: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WebCredentialCapturedKind {
    Login,
    Signup,
    ChangePassword,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebCredentialSaveMode {
    UpdatePassword,
    SaveNew,
}

/// Safe main-window status. Captured passwords never cross this boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebCredentialSaveError {
    Unsupported,
    Unavailable,
    Busy,
    Denied,
    Cancelled,
    Timeout,
    ReadOnly,
    DraftActive,
    SaveBlocked,
    InvalidCredential,
    SaveFailed,
    ReadbackUncertain,
}

impl WebCredentialSaveError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::Unsupported => "unsupported",
            Self::Unavailable => "unavailable",
            Self::Busy => "busy",
            Self::Denied => "denied",
            Self::Cancelled => "cancelled",
            Self::Timeout => "timeout",
            Self::ReadOnly => "readOnly",
            Self::DraftActive => "draftActive",
            Self::SaveBlocked => "saveBlocked",
            Self::InvalidCredential => "invalidCredential",
            Self::SaveFailed => "saveFailed",
            Self::ReadbackUncertain => "readbackUncertain",
        }
    }

    pub(crate) fn from_code(code: &str) -> Self {
        match code {
            "unsupported" => Self::Unsupported,
            "unavailable" => Self::Unavailable,
            "busy" => Self::Busy,
            "denied" => Self::Denied,
            "cancelled" => Self::Cancelled,
            "timeout" => Self::Timeout,
            "readOnly" => Self::ReadOnly,
            "draftActive" => Self::DraftActive,
            "saveBlocked" => Self::SaveBlocked,
            "invalidCredential" => Self::InvalidCredential,
            "readbackUncertain" => Self::ReadbackUncertain,
            _ => Self::SaveFailed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebCredentialSavePhase {
    PendingConfirm,
    Saving,
    ReadbackUncertain,
    Completed {
        entry: String,
        group: String,
        updated: bool,
    },
    Failed {
        error: WebCredentialSaveError,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebCredentialEntryView {
    pub entry: String,
    pub group: String,
    pub title: String,
    pub username: String,
    pub match_level: WebTotpMatchLevel,
    pub same_username: bool,
    pub requires_cross_site_confirm: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct WebCredentialSaveView {
    pub save_id: String,
    pub request_id: String,
    pub session: String,
    pub page_url: String,
    pub top_origin: String,
    pub frame_origin: String,
    pub cross_site_iframe: bool,
    pub mode: WebCredentialSaveMode,
    pub captured_kind: WebCredentialCapturedKind,
    pub prefill_title: String,
    pub prefill_username: String,
    pub prefill_url: String,
    pub password_length: u32,
    pub suggested_entry: Option<String>,
    pub entries: Vec<WebCredentialEntryView>,
    pub phase: WebCredentialSavePhase,
    pub can_save: bool,
}

impl std::fmt::Debug for WebCredentialSaveView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebCredentialSaveView")
            .field("mode", &self.mode)
            .field("captured_kind", &self.captured_kind)
            .field("password_length", &self.password_length)
            .field("entry_count", &self.entries.len())
            .field("phase", &self.phase)
            .field("can_save", &self.can_save)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebCredentialSaveTarget {
    Existing {
        entry: String,
    },
    NewLogin {
        title: String,
        username: String,
        url: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebCredentialSaveConfirm {
    pub save_id: String,
    pub target: WebCredentialSaveTarget,
    pub cross_site_confirmed: bool,
}

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Input {
    WebCredentialCheck {
        request_id: String,
        context: Context,
        page_url: String,
        kind: WebCredentialCapturedKind,
        username: String,
        password: Zeroizing<String>,
        #[serde(default)]
        current_password: Option<Zeroizing<String>>,
    },
    WebCredentialBegin {
        request_id: String,
        context: Context,
        page_url: String,
        kind: WebCredentialCapturedKind,
        username: String,
        password: Zeroizing<String>,
        #[serde(default)]
        current_password: Option<Zeroizing<String>>,
    },
    WebCredentialCommit {
        request_id: String,
        context: Context,
        page_url: String,
        kind: WebCredentialCapturedKind,
        username: String,
        password: Zeroizing<String>,
        #[serde(default)]
        current_password: Option<Zeroizing<String>>,
        #[serde(default)]
        target_mode: Option<String>,
        #[serde(default)]
        entry_token: Option<String>,
        #[serde(default)]
        title: Option<String>,
    },
    WebCredentialUnlock {
        request_id: String,
        context: Context,
    },
    WebCredentialCancel {
        request_id: String,
    },
    Unlock {
        request_id: String,
        context: Context,
    },
    Cancel {
        request_id: String,
    },
}

impl Input {
    pub(crate) fn id(&self) -> &str {
        match self {
            Self::WebCredentialCheck { request_id, .. }
            | Self::WebCredentialBegin { request_id, .. }
            | Self::WebCredentialCommit { request_id, .. }
            | Self::WebCredentialUnlock { request_id, .. }
            | Self::WebCredentialCancel { request_id }
            | Self::Unlock { request_id, .. }
            | Self::Cancel { request_id } => request_id,
        }
    }
}

pub(crate) enum Phase {
    Locked {
        lease: Arc<UnlockLease>,
        activating: bool,
    },
    PendingConfirm,
    Saving,
    Completed {
        entry: String,
        group: String,
        updated: bool,
    },
    Failed(WebCredentialSaveError),
}

#[derive(Debug, Clone)]
pub(crate) struct DirectCommitOptions {
    pub(crate) target_mode: Option<String>,
    pub(crate) entry_token: Option<String>,
    pub(crate) title: Option<String>,
}

pub(crate) struct OfferTokenStore {
    pub(crate) epoch: u64,
    pub(crate) snapshot: u64,
    pub(crate) library: String,
    pub(crate) entries: HashMap<String, EntryId>,
}

pub(crate) struct CredentialCapture {
    pub(crate) id: String,
    pub(crate) save_id: String,
    pub(crate) context: Context,
    pub(crate) page_url: String,
    pub(crate) kind: WebCredentialCapturedKind,
    pub(crate) username: String,
    pub(crate) password: Option<Zeroizing<String>>,
    pub(crate) current_password: Option<Zeroizing<String>>,
    pub(crate) password_length: u32,
    pub(crate) epoch: u64,
    pub(crate) snapshot: Option<u64>,
    pub(crate) library: String,
    pub(crate) lifetime: Lifetime,
    pub(crate) direct_commit: Option<DirectCommitOptions>,
    pub(crate) phase: Phase,
    pub(crate) revocation: Arc<AtomicBool>,
}

impl CredentialCapture {
    pub(crate) fn fail(&mut self, error: WebCredentialSaveError) {
        self.revocation.store(false, Ordering::Release);
        self.phase = Phase::Failed(error);
        self.password = None;
        self.current_password = None;
    }

    pub(crate) fn busy(&self) -> bool {
        !matches!(self.phase, Phase::Completed { .. } | Phase::Failed(_))
    }

    pub(crate) fn visible(&self) -> bool {
        self.direct_commit.is_none()
            && matches!(
                self.phase,
                Phase::PendingConfirm | Phase::Saving | Phase::Completed { .. } | Phase::Failed(_)
            )
    }

    pub(crate) fn web_target(context: &Context, page_url: &str) -> Option<Target> {
        WebTotpCapture::web_target(context, page_url)
    }
}

impl Drop for CredentialCapture {
    fn drop(&mut self) {
        self.revocation.store(false, Ordering::Release);
    }
}

pub(crate) fn validate_credential_input(
    context: &Context,
    page_url: &str,
    username: &str,
    password: &str,
    current_password: Option<&str>,
) -> Result<Target, WebCredentialSaveError> {
    let target =
        CredentialCapture::web_target(context, page_url).ok_or(WebCredentialSaveError::Denied)?;
    if password.is_empty() || password.len() > MAX_CREDENTIAL_PASSWORD_BYTES {
        return Err(WebCredentialSaveError::InvalidCredential);
    }
    if username.len() > MAX_CREDENTIAL_USERNAME_BYTES || username.chars().any(char::is_control) {
        return Err(WebCredentialSaveError::InvalidCredential);
    }
    if current_password.is_some_and(|cp| cp.len() > MAX_CREDENTIAL_PASSWORD_BYTES) {
        return Err(WebCredentialSaveError::InvalidCredential);
    }
    Ok(target)
}

pub(crate) fn parse(
    input: &[u8],
    owned: Option<&str>,
) -> Option<Result<Input, (String, WebCredentialSaveError)>> {
    #[derive(Deserialize)]
    struct Header {
        #[serde(rename = "type")]
        kind: String,
        #[serde(rename = "requestId")]
        id: String,
    }
    let header = serde_json::from_slice::<Header>(input).ok()?;
    let web = matches!(
        header.kind.as_str(),
        "webCredentialCheck"
            | "webCredentialBegin"
            | "webCredentialCommit"
            | "webCredentialUnlock"
            | "webCredentialCancel"
    );
    if !(web
        || matches!(header.kind.as_str(), "unlock" | "cancel") && owned == Some(header.id.as_str()))
    {
        return None;
    }
    if !valid_id(&header.id) {
        return Some(Err((String::new(), WebCredentialSaveError::Denied)));
    }
    Some(
        serde_json::from_slice::<Input>(input)
            .map_err(|_| (header.id, WebCredentialSaveError::InvalidCredential)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

    #[test]
    fn error_codes_roundtrip_and_match_protocol_table() {
        for &(code, _, _) in super::super::protocol_constants::WEB_CREDENTIAL_ERRORS {
            let parsed = WebCredentialSaveError::from_code(code);
            assert_eq!(parsed.code(), code);
        }
    }

    #[test]
    fn parse_recognizes_web_credential_and_owned_unlock_cancel() {
        let id = URL_SAFE_NO_PAD.encode([9u8; 16]);
        let invalid = serde_json::to_vec(&serde_json::json!({
            "type": "webCredentialBegin",
            "requestId": id,
            "unexpected": true
        }))
        .unwrap();
        assert!(matches!(
            parse(&invalid, None),
            Some(Err((ref got, WebCredentialSaveError::InvalidCredential))) if got == &id
        ));

        let unowned_cancel = serde_json::to_vec(&serde_json::json!({
            "type": "cancel",
            "requestId": id
        }))
        .unwrap();
        assert!(parse(&unowned_cancel, None).is_none());
        assert!(matches!(
            parse(&unowned_cancel, Some(&id)),
            Some(Ok(Input::Cancel { request_id })) if request_id == id
        ));

        let bad_id = serde_json::to_vec(&serde_json::json!({
            "type": "webCredentialCheck",
            "requestId": "bad"
        }))
        .unwrap();
        assert!(matches!(
            parse(&bad_id, None),
            Some(Err((ref got, WebCredentialSaveError::Denied))) if got.is_empty()
        ));
    }

    #[test]
    fn view_debug_redacts_urls_usernames_and_ids() {
        let view = WebCredentialSaveView {
            save_id: "secret-save-id".into(),
            request_id: "secret-req-id".into(),
            session: "secret-session".into(),
            page_url: "https://private.example.test/change".into(),
            top_origin: "https://private.example.test".into(),
            frame_origin: "https://private.example.test".into(),
            cross_site_iframe: false,
            mode: WebCredentialSaveMode::UpdatePassword,
            captured_kind: WebCredentialCapturedKind::ChangePassword,
            prefill_title: "Private Title".into(),
            prefill_username: "alice@private.example.test".into(),
            prefill_url: "https://private.example.test/change".into(),
            password_length: 16,
            suggested_entry: Some("secret-session/entry-1".into()),
            entries: Vec::new(),
            phase: WebCredentialSavePhase::PendingConfirm,
            can_save: true,
        };
        let debug = format!("{view:?}");
        assert!(!debug.contains("private.example.test"));
        assert!(!debug.contains("alice@"));
        assert!(!debug.contains("secret-save-id"));
        assert!(debug.contains("password_length: 16"));
    }
}
