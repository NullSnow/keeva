//! Autofill settings, pairing decisions, and local transport events.

use super::session::core;
use super::ui::{dispatch_reply_events, dispatch_reply_wait_events};
use super::workspace_save::DraftSaveIssueView;

pub enum AutofillIssueView {
    SecureStore,
    Connection,
}

pub struct AutofillPairingView {
    pub id: String,
}

pub struct AutofillView {
    pub enabled: bool,
    pub listening: bool,
    pub busy: bool,
    pub issue: Option<AutofillIssueView>,
    pub pairing: Option<AutofillPairingView>,
    pub client_ids: Vec<String>,
}

#[flutter_rust_bridge::frb(sync)]
pub fn autofill_view() -> AutofillView {
    let view = core().autofill_view();
    AutofillView {
        enabled: view.enabled,
        listening: view.listening,
        busy: view.busy,
        issue: view.issue.map(Into::into),
        pairing: view.pairing.map(|prompt| AutofillPairingView {
            id: prompt.pairing_id,
        }),
        client_ids: view.client_ids,
    }
}

pub fn autofill_set_enabled(enabled: bool) {
    dispatch_reply_wait_events(core().autofill_set_enabled(enabled));
}

pub fn autofill_decide_pairing(id: String, approved: bool) {
    dispatch_reply_events(core().autofill_decide_pairing(&id, approved));
}

pub fn autofill_revoke_client(id: String) {
    dispatch_reply_wait_events(core().autofill_revoke_client(&id));
}

#[derive(Clone, Copy)]
pub enum WebTotpMatchLevelView {
    Host,
    Site,
    Manual,
}

#[derive(Clone, Copy)]
pub enum WebTotpBindErrorView {
    Unsupported,
    Unavailable,
    Busy,
    Denied,
    Cancelled,
    Timeout,
    ReadOnly,
    DraftActive,
    SaveBlocked,
    InvalidUpload,
    TooLarge,
    UnsupportedFormat,
    InvalidImage,
    NoQrFound,
    NotOtpAuth,
    UnsupportedHotp,
    MultipleQrCodes,
    InvalidConfig,
    SaveFailed,
    ReadbackUncertain,
}

pub struct WebTotpBindEntryView {
    pub entry_id: String,
    pub group_id: String,
    pub title: String,
    pub username: String,
    pub match_level: WebTotpMatchLevelView,
    pub requires_overwrite_confirm: bool,
    pub requires_cross_site_confirm: bool,
}

pub enum WebTotpBindPhaseView {
    PendingConfirm,
    Saving,
    ReadbackUncertain,
    Completed {
        entry_id: String,
        group_id: String,
        filled: Option<bool>,
    },
    Failed {
        error: WebTotpBindErrorView,
    },
}

/// Safe projection of one web TOTP bind. The otpauth secret never crosses.
pub struct WebTotpBindView {
    pub bind_id: String,
    pub request_id: String,
    pub session: String,
    pub page_url: String,
    pub top_origin: String,
    pub frame_origin: String,
    pub cross_site_iframe: bool,
    pub issuer: Option<String>,
    pub account: String,
    pub digits: u8,
    pub period: u32,
    pub current_code: Option<String>,
    pub valid_until_ms: Option<i64>,
    pub prefill_title: String,
    pub prefill_username: String,
    pub prefill_url: String,
    pub entries: Vec<WebTotpBindEntryView>,
    pub phase: WebTotpBindPhaseView,
    pub can_save: bool,
}

pub enum WebTotpBindTargetInput {
    Existing {
        entry_id: String,
    },
    NewLogin {
        title: String,
        username: String,
        url: String,
    },
}

pub struct WebTotpBindConfirmInput {
    pub bind_id: String,
    pub target: WebTotpBindTargetInput,
    pub overwrite_confirmed: bool,
    pub cross_site_confirmed: bool,
}

#[flutter_rust_bridge::frb(sync)]
pub fn autofill_web_totp_bind_view()
-> Result<Option<WebTotpBindView>, super::session::OpenErrorView> {
    Ok(core().web_totp_bind_view_now()?.map(Into::into))
}

#[flutter_rust_bridge::frb(sync)]
pub fn autofill_can_save_web_totp_bind(input: WebTotpBindConfirmInput) -> bool {
    core().can_save_web_totp_bind(input.into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebTotpBindOutcomeView {
    Saved,
    Failed { issue: DraftSaveIssueView },
    Unchanged,
}

pub(crate) fn web_totp_bind_outcome_from_events(
    events: Vec<keeva_core::Event>,
) -> WebTotpBindOutcomeView {
    events
        .into_iter()
        .rev()
        .find_map(|event| match event {
            keeva_core::Event::Save(keeva_core::save::Event::Failed(issue)) => {
                Some(WebTotpBindOutcomeView::Failed {
                    issue: issue.into(),
                })
            }
            keeva_core::Event::Save(keeva_core::save::Event::WebTotpSaved { .. }) => {
                Some(WebTotpBindOutcomeView::Saved)
            }
            _ => None,
        })
        .unwrap_or(WebTotpBindOutcomeView::Unchanged)
}

pub fn autofill_confirm_web_totp_bind(input: WebTotpBindConfirmInput) -> WebTotpBindOutcomeView {
    web_totp_bind_outcome_from_events(dispatch_reply_wait_events(
        core().confirm_web_totp_bind(input.into()),
    ))
}

#[flutter_rust_bridge::frb(sync)]
pub fn autofill_cancel_web_totp_bind(bind_id: String) {
    dispatch_reply_events(core().cancel_web_totp_bind(&bind_id));
}

#[flutter_rust_bridge::frb(sync)]
pub fn autofill_dismiss_web_totp_bind(bind_id: String) {
    dispatch_reply_events(core().dismiss_web_totp_bind(&bind_id));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebCredentialCapturedKindView {
    Login,
    Signup,
    ChangePassword,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebCredentialSaveModeView {
    UpdatePassword,
    SaveNew,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebCredentialSaveErrorView {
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

pub struct WebCredentialEntryView {
    pub entry_id: String,
    pub group_id: String,
    pub title: String,
    pub username: String,
    pub match_level: WebTotpMatchLevelView,
    pub same_username: bool,
    pub requires_cross_site_confirm: bool,
}

pub enum WebCredentialSavePhaseView {
    PendingConfirm,
    Saving,
    ReadbackUncertain,
    Completed {
        entry_id: String,
        group_id: String,
        updated: bool,
    },
    Failed {
        error: WebCredentialSaveErrorView,
    },
}

/// Safe projection of one web credential save. Captured passwords never cross.
pub struct WebCredentialSaveView {
    pub save_id: String,
    pub request_id: String,
    pub session: String,
    pub page_url: String,
    pub top_origin: String,
    pub frame_origin: String,
    pub cross_site_iframe: bool,
    pub mode: WebCredentialSaveModeView,
    pub captured_kind: WebCredentialCapturedKindView,
    pub prefill_title: String,
    pub prefill_username: String,
    pub prefill_url: String,
    pub password_length: u32,
    pub suggested_entry_id: Option<String>,
    pub entries: Vec<WebCredentialEntryView>,
    pub phase: WebCredentialSavePhaseView,
    pub can_save: bool,
}

pub enum WebCredentialSaveTargetInput {
    Existing {
        entry_id: String,
    },
    NewLogin {
        title: String,
        username: String,
        url: String,
    },
}

pub struct WebCredentialSaveConfirmInput {
    pub save_id: String,
    pub target: WebCredentialSaveTargetInput,
    pub cross_site_confirmed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebCredentialSaveOutcomeView {
    Saved { updated: bool },
    Failed { issue: DraftSaveIssueView },
    Unchanged,
}

impl From<keeva_core::WebCredentialCapturedKind> for WebCredentialCapturedKindView {
    fn from(kind: keeva_core::WebCredentialCapturedKind) -> Self {
        match kind {
            keeva_core::WebCredentialCapturedKind::Login => Self::Login,
            keeva_core::WebCredentialCapturedKind::Signup => Self::Signup,
            keeva_core::WebCredentialCapturedKind::ChangePassword => Self::ChangePassword,
        }
    }
}

impl From<keeva_core::WebCredentialSaveMode> for WebCredentialSaveModeView {
    fn from(mode: keeva_core::WebCredentialSaveMode) -> Self {
        match mode {
            keeva_core::WebCredentialSaveMode::UpdatePassword => Self::UpdatePassword,
            keeva_core::WebCredentialSaveMode::SaveNew => Self::SaveNew,
        }
    }
}

impl From<keeva_core::WebCredentialSaveError> for WebCredentialSaveErrorView {
    fn from(error: keeva_core::WebCredentialSaveError) -> Self {
        use keeva_core::WebCredentialSaveError as E;
        match error {
            E::Unsupported => Self::Unsupported,
            E::Unavailable => Self::Unavailable,
            E::Busy => Self::Busy,
            E::Denied => Self::Denied,
            E::Cancelled => Self::Cancelled,
            E::Timeout => Self::Timeout,
            E::ReadOnly => Self::ReadOnly,
            E::DraftActive => Self::DraftActive,
            E::SaveBlocked => Self::SaveBlocked,
            E::InvalidCredential => Self::InvalidCredential,
            E::SaveFailed => Self::SaveFailed,
            E::ReadbackUncertain => Self::ReadbackUncertain,
        }
    }
}

impl From<keeva_core::WebCredentialSavePhase> for WebCredentialSavePhaseView {
    fn from(phase: keeva_core::WebCredentialSavePhase) -> Self {
        use keeva_core::WebCredentialSavePhase as P;
        match phase {
            P::PendingConfirm => Self::PendingConfirm,
            P::Saving => Self::Saving,
            P::ReadbackUncertain => Self::ReadbackUncertain,
            P::Completed {
                entry,
                group,
                updated,
            } => Self::Completed {
                entry_id: entry,
                group_id: group,
                updated,
            },
            P::Failed { error } => Self::Failed {
                error: error.into(),
            },
        }
    }
}

impl From<keeva_core::WebCredentialSaveView> for WebCredentialSaveView {
    fn from(view: keeva_core::WebCredentialSaveView) -> Self {
        Self {
            save_id: view.save_id,
            request_id: view.request_id,
            session: view.session,
            page_url: view.page_url,
            top_origin: view.top_origin,
            frame_origin: view.frame_origin,
            cross_site_iframe: view.cross_site_iframe,
            mode: view.mode.into(),
            captured_kind: view.captured_kind.into(),
            prefill_title: view.prefill_title,
            prefill_username: view.prefill_username,
            prefill_url: view.prefill_url,
            password_length: view.password_length,
            suggested_entry_id: view.suggested_entry,
            entries: view
                .entries
                .into_iter()
                .map(|entry| WebCredentialEntryView {
                    entry_id: entry.entry,
                    group_id: entry.group,
                    title: entry.title,
                    username: entry.username,
                    match_level: entry.match_level.into(),
                    same_username: entry.same_username,
                    requires_cross_site_confirm: entry.requires_cross_site_confirm,
                })
                .collect(),
            phase: view.phase.into(),
            can_save: view.can_save,
        }
    }
}

impl From<WebCredentialSaveTargetInput> for keeva_core::WebCredentialSaveTarget {
    fn from(target: WebCredentialSaveTargetInput) -> Self {
        match target {
            WebCredentialSaveTargetInput::Existing { entry_id } => {
                Self::Existing { entry: entry_id }
            }
            WebCredentialSaveTargetInput::NewLogin {
                title,
                username,
                url,
            } => Self::NewLogin {
                title,
                username,
                url,
            },
        }
    }
}

impl From<WebCredentialSaveConfirmInput> for keeva_core::WebCredentialSaveConfirm {
    fn from(input: WebCredentialSaveConfirmInput) -> Self {
        Self {
            save_id: input.save_id,
            target: input.target.into(),
            cross_site_confirmed: input.cross_site_confirmed,
        }
    }
}

#[flutter_rust_bridge::frb(sync)]
pub fn autofill_web_credential_save_view()
-> Result<Option<WebCredentialSaveView>, super::session::OpenErrorView> {
    Ok(core().web_credential_save_view_now()?.map(Into::into))
}

#[flutter_rust_bridge::frb(sync)]
pub fn autofill_can_save_web_credential(input: WebCredentialSaveConfirmInput) -> bool {
    core().can_save_web_credential(input.into())
}

pub(crate) fn web_credential_save_outcome_from_events(
    events: Vec<keeva_core::Event>,
) -> WebCredentialSaveOutcomeView {
    events
        .into_iter()
        .rev()
        .find_map(|event| match event {
            keeva_core::Event::Save(keeva_core::save::Event::Failed(issue)) => {
                Some(WebCredentialSaveOutcomeView::Failed {
                    issue: issue.into(),
                })
            }
            keeva_core::Event::Save(keeva_core::save::Event::WebCredentialSaved {
                updated,
                ..
            }) => Some(WebCredentialSaveOutcomeView::Saved { updated }),
            _ => None,
        })
        .unwrap_or(WebCredentialSaveOutcomeView::Unchanged)
}

pub fn autofill_confirm_web_credential_save(
    input: WebCredentialSaveConfirmInput,
) -> WebCredentialSaveOutcomeView {
    web_credential_save_outcome_from_events(dispatch_reply_wait_events(
        core().confirm_web_credential_save(input.into()),
    ))
}

#[flutter_rust_bridge::frb(sync)]
pub fn autofill_cancel_web_credential_save(save_id: String) {
    dispatch_reply_events(core().cancel_web_credential_save(&save_id));
}

#[flutter_rust_bridge::frb(sync)]
pub fn autofill_dismiss_web_credential_save(save_id: String) {
    dispatch_reply_events(core().dismiss_web_credential_save(&save_id));
}

pub fn autofill_retry_web_credential_readback(
    session: String,
    save_id: String,
) -> WebCredentialSaveOutcomeView {
    match core().retry_web_credential_readback(&session, &save_id) {
        Ok(reply) => web_credential_save_outcome_from_events(dispatch_reply_wait_events(reply)),
        Err(issue) => WebCredentialSaveOutcomeView::Failed {
            issue: issue.into(),
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemAutofillFieldSetView {
    Username,
    Password,
    UsernamePassword,
    Totp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemAutofillTargetView {
    pub app_id: Option<String>,
    pub web_domain: Option<String>,
    pub web_scheme: Option<String>,
    pub web_origin_verified_by_os: bool,
    pub raw_verified_origin: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemAutofillQueryView {
    pub target: SystemAutofillTargetView,
    pub field_set: SystemAutofillFieldSetView,
    pub search: Option<String>,
    pub require_username_and_password: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemAutofillMatchLevelView {
    App,
    Host,
    Site,
    Manual,
}

#[derive(Clone, PartialEq, Eq)]
pub struct SystemAutofillCandidateView {
    pub entry_token: String,
    pub title: String,
    pub username: String,
    pub primary_display: Option<String>,
    pub secondary_display: Option<String>,
    pub has_totp: bool,
    pub match_level: SystemAutofillMatchLevelView,
    pub requires_confirmation: bool,
}

impl std::fmt::Debug for SystemAutofillCandidateView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemAutofillCandidateView")
            .field("has_title", &(!self.title.is_empty()))
            .field("has_username", &(!self.username.is_empty()))
            .field("has_primary_display", &self.primary_display.is_some())
            .field("has_secondary_display", &self.secondary_display.is_some())
            .field("has_totp", &self.has_totp)
            .field("match_level", &self.match_level)
            .field("requires_confirmation", &self.requires_confirmation)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum SystemAutofillQueryResultView {
    Locked {
        has_target_vault: bool,
    },
    Candidates {
        target_label: String,
        show_app_search: bool,
        items: Vec<SystemAutofillCandidateView>,
    },
}

impl std::fmt::Debug for SystemAutofillQueryResultView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Locked { has_target_vault } => f
                .debug_struct("Locked")
                .field("has_target_vault", has_target_vault)
                .finish(),
            Self::Candidates {
                target_label,
                show_app_search,
                items,
            } => f
                .debug_struct("Candidates")
                .field("has_target_label", &(!target_label.is_empty()))
                .field("show_app_search", show_app_search)
                .field("item_count", &items.len())
                .finish_non_exhaustive(),
        }
    }
}

pub fn system_autofill_query(
    query: SystemAutofillQueryView,
    now_ms: Option<u64>,
) -> SystemAutofillQueryResultView {
    let query: keeva_core::SystemFillQuery = query.into();
    let now_ms = now_ms.unwrap_or_else(crate::runtime::wake::now_wall_ms);
    core().system_autofill_query(&query, now_ms).into()
}

#[cfg(test)]
mod tests {
    use super::{
        SystemAutofillCandidateView, SystemAutofillFieldSetView, SystemAutofillMatchLevelView,
        SystemAutofillQueryResultView, SystemAutofillQueryView, SystemAutofillTargetView,
        WebTotpBindConfirmInput, WebTotpBindPhaseView, WebTotpBindTargetInput, WebTotpBindView,
        autofill_can_save_web_totp_bind, system_autofill_query,
    };
    use keeva_core::{
        SystemFillCandidate, SystemFillMatchLevel, SystemFillQueryResult, WebTotpBindConfirm,
        WebTotpBindPhase, WebTotpBindTarget, Zeroizing,
    };

    #[test]
    fn raw_verified_origin_delegates_to_core_and_untrusted_flag_is_ignored() {
        let verified: keeva_core::SystemFillTarget = SystemAutofillTargetView {
            app_id: Some("com.android.chrome".into()),
            web_domain: Some("spoofed.invalid".into()),
            web_scheme: Some("http".into()),
            web_origin_verified_by_os: false,
            raw_verified_origin: Some("https://Login.Example.Invalid:8443".into()),
        }
        .into();
        assert_eq!(verified.app_id.as_deref(), Some("com.android.chrome"));
        assert_eq!(
            verified.web_domain.as_deref(),
            Some("login.example.invalid:8443")
        );
        assert_eq!(verified.web_scheme.as_deref(), Some("https"));
        assert!(verified.web_origin_verified_by_os);

        let invalid_raw: keeva_core::SystemFillTarget = SystemAutofillTargetView {
            app_id: Some("com.android.chrome".into()),
            web_domain: Some("spoofed.invalid".into()),
            web_scheme: Some("https".into()),
            web_origin_verified_by_os: true,
            raw_verified_origin: Some("https://login.example.invalid/path".into()),
        }
        .into();
        assert!(!invalid_raw.web_origin_verified_by_os);
        assert!(invalid_raw.web_domain.is_none());
        assert!(invalid_raw.web_scheme.is_none());

        let autofill_service: keeva_core::SystemFillTarget = SystemAutofillTargetView {
            app_id: Some("com.android.chrome".into()),
            web_domain: Some("login.example.invalid".into()),
            web_scheme: Some("https".into()),
            web_origin_verified_by_os: true,
            raw_verified_origin: None,
        }
        .into();
        assert_eq!(
            autofill_service.web_domain.as_deref(),
            Some("login.example.invalid")
        );
        assert_eq!(autofill_service.web_scheme.as_deref(), Some("https"));
        assert!(!autofill_service.web_origin_verified_by_os);

        let reply = system_autofill_query(
            SystemAutofillQueryView {
                target: SystemAutofillTargetView {
                    app_id: Some("com.android.chrome".into()),
                    web_domain: None,
                    web_scheme: None,
                    web_origin_verified_by_os: false,
                    raw_verified_origin: Some("https://login.example.invalid".into()),
                },
                field_set: SystemAutofillFieldSetView::UsernamePassword,
                search: None,
                require_username_and_password: true,
            },
            Some(1_000),
        );
        assert!(matches!(
            reply,
            super::SystemAutofillQueryResultView::Locked { .. }
        ));
    }

    #[test]
    fn system_autofill_candidate_and_result_preserve_display_flags_and_redact_debug() {
        let candidate = SystemAutofillCandidateView::from(SystemFillCandidate {
            entry_token: "synthetic-entry-token-sentinel".into(),
            title: "Synthetic Title Sentinel".into(),
            username: "synthetic-user-sentinel".into(),
            primary_display: Some("Synthetic Primary Sentinel".into()),
            secondary_display: Some("Synthetic Secondary Sentinel".into()),
            has_totp: true,
            match_level: SystemFillMatchLevel::Host,
            requires_confirmation: false,
        });
        assert_eq!(
            candidate.primary_display.as_deref(),
            Some("Synthetic Primary Sentinel")
        );
        assert_eq!(
            candidate.secondary_display.as_deref(),
            Some("Synthetic Secondary Sentinel")
        );
        assert_eq!(candidate.match_level, SystemAutofillMatchLevelView::Host);

        let result = SystemAutofillQueryResultView::from(SystemFillQueryResult::Candidates {
            target_label: "https://target.example.invalid".into(),
            show_app_search: true,
            items: vec![SystemFillCandidate {
                entry_token: "synthetic-entry-token-sentinel".into(),
                title: "Synthetic Title Sentinel".into(),
                username: "synthetic-user-sentinel".into(),
                primary_display: Some("Synthetic Primary Sentinel".into()),
                secondary_display: Some("Synthetic Secondary Sentinel".into()),
                has_totp: true,
                match_level: SystemFillMatchLevel::Host,
                requires_confirmation: false,
            }],
        });
        assert!(matches!(
            result,
            SystemAutofillQueryResultView::Candidates {
                show_app_search: true,
                ref items,
                ..
            } if items.len() == 1
        ));

        for rendered in [
            format!("{candidate:?}"),
            format!("{candidate:#?}"),
            format!("{result:?}"),
            format!("{result:#?}"),
        ] {
            for secret in [
                "synthetic-entry-token-sentinel",
                "Synthetic Title Sentinel",
                "synthetic-user-sentinel",
                "Synthetic Primary Sentinel",
                "Synthetic Secondary Sentinel",
                "target.example.invalid",
            ] {
                assert!(!rendered.contains(secret));
            }
        }
    }

    #[test]
    fn web_totp_bind_view_projects_can_save_and_preflight_delegates_to_core() {
        let view = WebTotpBindView::from(keeva_core::WebTotpBindView {
            bind_id: "bind-1".into(),
            request_id: "req-1".into(),
            session: "sess-1".into(),
            page_url: "https://example.invalid/totp".into(),
            top_origin: "https://example.invalid".into(),
            frame_origin: "https://example.invalid".into(),
            cross_site_iframe: false,
            issuer: None,
            account: "alice".into(),
            digits: 6,
            period: 30,
            current_code: Some(Zeroizing::new("123456".into())),
            valid_until_ms: Some(30_000),
            prefill_title: "Example".into(),
            prefill_username: "alice".into(),
            prefill_url: "https://example.invalid/totp".into(),
            entries: Vec::new(),
            phase: WebTotpBindPhase::PendingConfirm,
            can_save: true,
        });
        assert!(view.can_save);
        assert!(!autofill_can_save_web_totp_bind(WebTotpBindConfirmInput {
            bind_id: "missing-bind".into(),
            target: WebTotpBindTargetInput::Existing {
                entry_id: "missing-entry".into(),
            },
            overwrite_confirmed: false,
            cross_site_confirmed: false,
        }));
    }

    #[test]
    fn confirm_input_keeps_target_and_both_confirmations() {
        let core: WebTotpBindConfirm = WebTotpBindConfirmInput {
            bind_id: "synthetic-bind".into(),
            target: WebTotpBindTargetInput::Existing {
                entry_id: "synthetic-entry".into(),
            },
            overwrite_confirmed: true,
            cross_site_confirmed: false,
        }
        .into();
        assert_eq!(core.bind_id, "synthetic-bind");
        assert_eq!(
            core.target,
            WebTotpBindTarget::Existing {
                entry: "synthetic-entry".into()
            }
        );
        assert!(core.overwrite_confirmed);
        assert!(!core.cross_site_confirmed);
    }

    #[test]
    fn new_login_target_keeps_all_three_fields() {
        let target: WebTotpBindTarget = WebTotpBindTargetInput::NewLogin {
            title: "synthetic-title".into(),
            username: "synthetic-user".into(),
            url: "https://example.invalid/".into(),
        }
        .into();
        assert_eq!(
            target,
            WebTotpBindTarget::NewLogin {
                title: "synthetic-title".into(),
                username: "synthetic-user".into(),
                url: "https://example.invalid/".into(),
            }
        );
    }

    #[test]
    fn completed_phase_keeps_the_three_state_filled_flag() {
        for filled in [None, Some(false), Some(true)] {
            let view: WebTotpBindPhaseView = WebTotpBindPhase::Completed {
                entry: "synthetic-entry".into(),
                group: "synthetic-group".into(),
                filled,
            }
            .into();
            assert!(matches!(
                view,
                WebTotpBindPhaseView::Completed { filled: got, .. } if got == filled
            ));
        }
    }

    #[test]
    fn web_totp_bind_outcome_folds_saved_failed_and_unchanged_matching_save_result() {
        use super::{
            DraftSaveIssueView, WebTotpBindOutcomeView, web_totp_bind_outcome_from_events,
        };
        use keeva_core::{Event, save};

        let saved = || {
            Event::Save(save::Event::WebTotpSaved {
                bind_id: "b1".into(),
                entry: "e1".into(),
                group: "g1".into(),
            })
        };
        let failed = |issue| Event::Save(save::Event::Failed(issue));

        assert_eq!(
            web_totp_bind_outcome_from_events(vec![]),
            WebTotpBindOutcomeView::Unchanged
        );
        assert_eq!(
            web_totp_bind_outcome_from_events(vec![Event::WebTotpBindChanged]),
            WebTotpBindOutcomeView::Unchanged
        );
        assert_eq!(
            web_totp_bind_outcome_from_events(vec![saved()]),
            WebTotpBindOutcomeView::Saved
        );
        assert_eq!(
            web_totp_bind_outcome_from_events(vec![failed(save::Error::ReadbackUnavailable)]),
            WebTotpBindOutcomeView::Failed {
                issue: DraftSaveIssueView::ReadbackUnavailable,
            }
        );
        // Matches saveResult(events): last non-RecentSaveFailed save event wins.
        assert_eq!(
            web_totp_bind_outcome_from_events(vec![
                saved(),
                failed(save::Error::ExternalModification),
            ]),
            WebTotpBindOutcomeView::Failed {
                issue: DraftSaveIssueView::ExternalModification,
            }
        );
        assert_eq!(
            web_totp_bind_outcome_from_events(vec![failed(save::Error::Busy), saved()]),
            WebTotpBindOutcomeView::Saved
        );
        assert_eq!(
            web_totp_bind_outcome_from_events(vec![
                saved(),
                Event::Save(save::Event::RecentSaveFailed),
            ]),
            WebTotpBindOutcomeView::Saved
        );
    }

    #[test]
    fn web_credential_save_view_projects_fields_and_preflight_delegates_to_core() {
        use super::{
            WebCredentialCapturedKindView, WebCredentialSaveConfirmInput,
            WebCredentialSaveErrorView, WebCredentialSaveModeView, WebCredentialSavePhaseView,
            WebCredentialSaveTargetInput, WebCredentialSaveView, WebTotpMatchLevelView,
            autofill_can_save_web_credential,
        };
        use keeva_core::{
            WebCredentialCapturedKind, WebCredentialEntryView as CoreEntry,
            WebCredentialSaveConfirm, WebCredentialSaveError, WebCredentialSaveMode,
            WebCredentialSavePhase, WebCredentialSaveTarget, WebCredentialSaveView as CoreView,
            WebTotpMatchLevel,
        };

        let view = WebCredentialSaveView::from(CoreView {
            save_id: "save-1".into(),
            request_id: "req-1".into(),
            session: "sess-1".into(),
            page_url: "https://example.invalid/login".into(),
            top_origin: "https://example.invalid".into(),
            frame_origin: "https://example.invalid".into(),
            cross_site_iframe: false,
            mode: WebCredentialSaveMode::UpdatePassword,
            captured_kind: WebCredentialCapturedKind::ChangePassword,
            prefill_title: "Example".into(),
            prefill_username: "alice".into(),
            prefill_url: "https://example.invalid/login".into(),
            password_length: 16,
            suggested_entry: Some("sess-1/e1".into()),
            entries: vec![CoreEntry {
                entry: "sess-1/e1".into(),
                group: "g1".into(),
                title: "Example".into(),
                username: "alice".into(),
                match_level: WebTotpMatchLevel::Host,
                same_username: true,
                requires_cross_site_confirm: false,
            }],
            phase: WebCredentialSavePhase::PendingConfirm,
            can_save: true,
        });
        assert_eq!(view.mode, WebCredentialSaveModeView::UpdatePassword);
        assert_eq!(
            view.captured_kind,
            WebCredentialCapturedKindView::ChangePassword
        );
        assert_eq!(view.password_length, 16);
        assert_eq!(view.suggested_entry_id.as_deref(), Some("sess-1/e1"));
        assert_eq!(view.entries.len(), 1);
        assert_eq!(view.entries[0].entry_id, "sess-1/e1");
        assert_eq!(view.entries[0].group_id, "g1");
        assert!(matches!(
            view.entries[0].match_level,
            WebTotpMatchLevelView::Host
        ));
        assert!(view.entries[0].same_username);
        assert!(!view.entries[0].requires_cross_site_confirm);
        assert!(view.can_save);

        assert!(!autofill_can_save_web_credential(
            WebCredentialSaveConfirmInput {
                save_id: "missing-save".into(),
                target: WebCredentialSaveTargetInput::Existing {
                    entry_id: "missing-entry".into(),
                },
                cross_site_confirmed: false,
            }
        ));

        let existing: WebCredentialSaveConfirm = WebCredentialSaveConfirmInput {
            save_id: "synthetic-save".into(),
            target: WebCredentialSaveTargetInput::Existing {
                entry_id: "synthetic-entry".into(),
            },
            cross_site_confirmed: true,
        }
        .into();
        assert_eq!(existing.save_id, "synthetic-save");
        assert_eq!(
            existing.target,
            WebCredentialSaveTarget::Existing {
                entry: "synthetic-entry".into(),
            }
        );
        assert!(existing.cross_site_confirmed);

        let new_login: WebCredentialSaveTarget = WebCredentialSaveTargetInput::NewLogin {
            title: "synthetic-title".into(),
            username: "synthetic-user".into(),
            url: "https://example.invalid/".into(),
        }
        .into();
        assert_eq!(
            new_login,
            WebCredentialSaveTarget::NewLogin {
                title: "synthetic-title".into(),
                username: "synthetic-user".into(),
                url: "https://example.invalid/".into(),
            }
        );

        for updated in [false, true] {
            let phase: WebCredentialSavePhaseView = WebCredentialSavePhase::Completed {
                entry: "e1".into(),
                group: "g1".into(),
                updated,
            }
            .into();
            assert!(matches!(
                phase,
                WebCredentialSavePhaseView::Completed {
                    entry_id,
                    group_id,
                    updated: got,
                } if entry_id == "e1" && group_id == "g1" && got == updated
            ));
        }

        let errors = [
            (
                WebCredentialSaveError::Unsupported,
                WebCredentialSaveErrorView::Unsupported,
            ),
            (
                WebCredentialSaveError::Unavailable,
                WebCredentialSaveErrorView::Unavailable,
            ),
            (
                WebCredentialSaveError::Busy,
                WebCredentialSaveErrorView::Busy,
            ),
            (
                WebCredentialSaveError::Denied,
                WebCredentialSaveErrorView::Denied,
            ),
            (
                WebCredentialSaveError::Cancelled,
                WebCredentialSaveErrorView::Cancelled,
            ),
            (
                WebCredentialSaveError::Timeout,
                WebCredentialSaveErrorView::Timeout,
            ),
            (
                WebCredentialSaveError::ReadOnly,
                WebCredentialSaveErrorView::ReadOnly,
            ),
            (
                WebCredentialSaveError::DraftActive,
                WebCredentialSaveErrorView::DraftActive,
            ),
            (
                WebCredentialSaveError::SaveBlocked,
                WebCredentialSaveErrorView::SaveBlocked,
            ),
            (
                WebCredentialSaveError::InvalidCredential,
                WebCredentialSaveErrorView::InvalidCredential,
            ),
            (
                WebCredentialSaveError::SaveFailed,
                WebCredentialSaveErrorView::SaveFailed,
            ),
            (
                WebCredentialSaveError::ReadbackUncertain,
                WebCredentialSaveErrorView::ReadbackUncertain,
            ),
        ];
        for (core_err, expected) in errors {
            assert_eq!(WebCredentialSaveErrorView::from(core_err), expected);
        }
    }

    #[test]
    fn web_credential_save_outcome_folds_saved_failed_and_unchanged() {
        use super::{
            DraftSaveIssueView, WebCredentialSaveOutcomeView,
            autofill_retry_web_credential_readback, web_credential_save_outcome_from_events,
        };
        use keeva_core::{Event, save};

        let saved = |updated| {
            Event::Save(save::Event::WebCredentialSaved {
                save_id: "s1".into(),
                entry: "e1".into(),
                group: "g1".into(),
                updated,
            })
        };
        let failed = |issue| Event::Save(save::Event::Failed(issue));

        assert_eq!(
            web_credential_save_outcome_from_events(vec![]),
            WebCredentialSaveOutcomeView::Unchanged
        );
        assert_eq!(
            web_credential_save_outcome_from_events(vec![Event::WebCredentialSaveChanged]),
            WebCredentialSaveOutcomeView::Unchanged
        );
        assert_eq!(
            web_credential_save_outcome_from_events(vec![saved(true)]),
            WebCredentialSaveOutcomeView::Saved { updated: true }
        );
        assert_eq!(
            web_credential_save_outcome_from_events(vec![saved(false)]),
            WebCredentialSaveOutcomeView::Saved { updated: false }
        );
        assert_eq!(
            web_credential_save_outcome_from_events(vec![failed(save::Error::ReadbackUnavailable)]),
            WebCredentialSaveOutcomeView::Failed {
                issue: DraftSaveIssueView::ReadbackUnavailable,
            }
        );
        assert_eq!(
            web_credential_save_outcome_from_events(vec![
                saved(true),
                failed(save::Error::ExternalModification),
            ]),
            WebCredentialSaveOutcomeView::Failed {
                issue: DraftSaveIssueView::ExternalModification,
            }
        );
        assert_eq!(
            web_credential_save_outcome_from_events(vec![failed(save::Error::Busy), saved(false)]),
            WebCredentialSaveOutcomeView::Saved { updated: false }
        );
        assert_eq!(
            web_credential_save_outcome_from_events(vec![
                saved(true),
                Event::Save(save::Event::RecentSaveFailed),
            ]),
            WebCredentialSaveOutcomeView::Saved { updated: true }
        );
        assert_eq!(
            autofill_retry_web_credential_readback("missing-session".into(), "missing-save".into()),
            WebCredentialSaveOutcomeView::Failed {
                issue: DraftSaveIssueView::Expired,
            }
        );
    }
}
