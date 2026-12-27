//! Browser credential save & update on an authenticated native connection.
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use keepass::Database;
use keepass::db::{EntryId, fields};
use serde::Serialize;
use zeroize::Zeroizing;

use super::*;
use crate::autofill::lookup::{SnapshotLookup, is_entry_in_recycle_bin};
use crate::autofill::matching::{MatchLevel, ParsedWebUrl, Target};
use crate::autofill::requests::{
    BoundedPacket, Context, Lifetime, MAX_PLAINTEXT, nonce, public_summary,
};
use crate::autofill::web_credential::{
    self, CredentialCapture, DirectCommitOptions, Input, OfferTokenStore, Phase,
    WEB_CREDENTIAL_CAPABILITY, validate_credential_input,
};
use crate::{
    WebCredentialCapturedKind, WebCredentialEntryView, WebCredentialSaveConfirm,
    WebCredentialSaveError, WebCredentialSaveMode, WebCredentialSavePhase, WebCredentialSaveTarget,
    WebCredentialSaveView, WebTotpMatchLevel,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OfferEntry {
    entry_token: String,
    title: String,
    username: String,
    match_level: &'static str,
    same_username: bool,
}

#[derive(Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Response<'a> {
    Locked,
    WebCredentialOffer {
        action: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        suggested_title: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        suggested_entry_token: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        prefill_title: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        entries: Option<Vec<OfferEntry>>,
    },
    WebCredentialPending,
    WebCredentialNoop,
    WebCredentialSaved {
        mode: &'a str,
    },
    Error {
        code: &'a str,
    },
}

#[derive(Serialize)]
struct Envelope<'a> {
    #[serde(rename = "requestId")]
    request_id: &'a str,
    #[serde(flatten)]
    response: Response<'a>,
}

enum CredentialOffer {
    Noop,
    Update {
        entry_id: EntryId,
        suggested_title: String,
    },
    Save,
}

enum ConfirmReject {
    Channel,
    FailSave(WebCredentialSaveError),
    SoftError(WebCredentialSaveError),
    SaveValidation(crate::session::save::Error),
}

struct CredentialRequest {
    request_id: String,
    context: Context,
    page_url: String,
    kind: WebCredentialCapturedKind,
    username: String,
    password: Zeroizing<String>,
    current_password: Option<Zeroizing<String>>,
}

fn eligible(
    state: &State,
    capture: &CredentialCapture,
    now: u64,
    saving: bool,
) -> Result<(), WebCredentialSaveError> {
    if !capture.lifetime.valid(now) {
        return Err(WebCredentialSaveError::Timeout);
    }
    let open = state
        .unlocked
        .as_ref()
        .ok_or(WebCredentialSaveError::Denied)?;
    if state.access.stopped
        || state.epoch != capture.epoch
        || Some(open.snapshot) != capture.snapshot
        || now >= open.lock_at_ms
        || state.access.target.as_ref().map(|t| t.id.as_str()) != Some(capture.library.as_str())
    {
        return Err(WebCredentialSaveError::Denied);
    }
    if state.access.target.as_ref().is_some_and(|t| t.read_only) {
        return Err(WebCredentialSaveError::ReadOnly);
    }
    if open.draft_auth.is_none() {
        return Err(WebCredentialSaveError::Unavailable);
    }
    if open.drafts.has_draft() {
        return Err(WebCredentialSaveError::DraftActive);
    }
    if state.active_save_block().is_some() {
        return Err(WebCredentialSaveError::SaveBlocked);
    }
    if !saving && state.save_in_progress() {
        return Err(WebCredentialSaveError::Busy);
    }
    Ok(())
}

fn evaluate_offer(
    lookup: &SnapshotLookup,
    database: &Database,
    target: &Target,
    kind: WebCredentialCapturedKind,
    username: &str,
    password: &str,
    current_password: Option<&str>,
) -> CredentialOffer {
    let trimmed_user = username.trim();
    let has_user = !trimmed_user.is_empty();
    let current_pw = current_password.filter(|s| !s.is_empty());

    struct Candidate {
        entry_id: EntryId,
        level: MatchLevel,
        title: String,
        same_username: bool,
        same_current_pw: bool,
        same_new_pw: bool,
    }

    let mut matches = Vec::new();
    for cached in lookup.entries() {
        let Some(level) = cached.standard_url.classify_web(target) else {
            continue;
        };
        if !matches!(level, MatchLevel::Exact | MatchLevel::Domain) {
            continue;
        }
        let Some(entry) = database.entry(cached.entry_id) else {
            continue;
        };
        let entry_user = entry
            .fields
            .get(fields::USERNAME)
            .map(|v| v.get().as_str().trim())
            .unwrap_or("");
        let entry_pw = entry
            .fields
            .get(fields::PASSWORD)
            .map(|v| v.get().as_str())
            .unwrap_or("");
        let same_username = has_user && entry_user.eq_ignore_ascii_case(trimmed_user);
        let same_current_pw = current_pw.is_some_and(|cp| !entry_pw.is_empty() && entry_pw == cp);
        let same_new_pw = entry_pw == password;
        matches.push(Candidate {
            entry_id: cached.entry_id,
            level,
            title: public_summary(&entry, fields::TITLE),
            same_username,
            same_current_pw,
            same_new_pw,
        });
    }

    // Never prompt when a matching account already has the exact submitted password.
    let exact_noop = matches.iter().any(|c| {
        let matched_account = c.same_username || (!has_user && c.same_current_pw);
        matched_account && c.same_new_pw
    });
    if exact_noop {
        return CredentialOffer::Noop;
    }

    let host_matches: Vec<&Candidate> = matches
        .iter()
        .filter(|c| c.level == MatchLevel::Exact)
        .collect();
    if !has_user
        && current_pw.is_none()
        && kind == WebCredentialCapturedKind::ChangePassword
        && host_matches.len() == 1
        && host_matches[0].same_new_pw
    {
        return CredentialOffer::Noop;
    }

    let level_rank = |level: MatchLevel| match level {
        MatchLevel::Exact => 0u8,
        MatchLevel::Domain => 1u8,
        MatchLevel::Manual => 2u8,
    };

    // Priority 1: same username with differing password.
    if let Some(best) = matches
        .iter()
        .filter(|c| c.same_username && !c.same_new_pw)
        .min_by(|a, b| {
            level_rank(a.level)
                .cmp(&level_rank(b.level))
                .then(a.title.cmp(&b.title))
                .then(a.entry_id.uuid().cmp(&b.entry_id.uuid()))
        })
    {
        return CredentialOffer::Update {
            entry_id: best.entry_id,
            suggested_title: best.title.clone(),
        };
    }

    // Priority 2: matching currentPassword with differing new password.
    if let Some(best) = matches
        .iter()
        .filter(|c| c.same_current_pw && !c.same_new_pw)
        .min_by(|a, b| {
            level_rank(a.level)
                .cmp(&level_rank(b.level))
                .then(a.title.cmp(&b.title))
                .then(a.entry_id.uuid().cmp(&b.entry_id.uuid()))
        })
    {
        return CredentialOffer::Update {
            entry_id: best.entry_id,
            suggested_title: best.title.clone(),
        };
    }

    // Priority 3: single host match on change-password form with differing password.
    if kind == WebCredentialCapturedKind::ChangePassword
        && host_matches.len() == 1
        && !host_matches[0].same_new_pw
    {
        return CredentialOffer::Update {
            entry_id: host_matches[0].entry_id,
            suggested_title: host_matches[0].title.clone(),
        };
    }

    CredentialOffer::Save
}

fn collect_web_credential_entries(
    lookup: &SnapshotLookup,
    database: &Database,
    workspace: &str,
    target: &Target,
    captured_username: &str,
    cross_site: bool,
) -> Vec<WebCredentialEntryView> {
    let trimmed_user = captured_username.trim();
    let has_user = !trimmed_user.is_empty();
    let mut entries = Vec::new();
    for cached in lookup.entries() {
        let Some(level) = cached.standard_url.classify_web(target) else {
            continue;
        };
        let Some(entry) = database.entry(cached.entry_id) else {
            continue;
        };
        let username = public_summary(&entry, fields::USERNAME);
        let same_username = has_user && username.trim().eq_ignore_ascii_case(trimmed_user);
        entries.push(WebCredentialEntryView {
            entry: format!("{workspace}/{}", entry.id().uuid()),
            group: entry.parent().id().uuid().to_string(),
            title: public_summary(&entry, fields::TITLE),
            username,
            match_level: match level {
                MatchLevel::Exact => WebTotpMatchLevel::Host,
                MatchLevel::Domain => WebTotpMatchLevel::Site,
                MatchLevel::Manual => WebTotpMatchLevel::Manual,
            },
            same_username,
            requires_cross_site_confirm: cross_site || level == MatchLevel::Manual,
        });
    }
    entries.sort_by(|a, b| {
        let rank = |level| match level {
            WebTotpMatchLevel::Host => 0,
            WebTotpMatchLevel::Site => 1,
            WebTotpMatchLevel::Manual => 2,
        };
        rank(a.match_level)
            .cmp(&rank(b.match_level))
            .then(b.same_username.cmp(&a.same_username))
            .then(a.title.cmp(&b.title))
            .then(a.entry.cmp(&b.entry))
    });
    entries
}

fn default_title_for_url(page_url: &str, top_origin: &str) -> String {
    crate::url::website_address(page_url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .or_else(|| {
            crate::url::website_address(top_origin)
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
        })
        .unwrap_or_default()
}

fn project_credential_phase(
    state: &State,
    capture: &CredentialCapture,
) -> Option<WebCredentialSavePhase> {
    match &capture.phase {
        Phase::PendingConfirm => Some(WebCredentialSavePhase::PendingConfirm),
        Phase::Saving => Some(WebCredentialSavePhase::Saving),
        Phase::Completed {
            entry,
            group,
            updated,
        } => Some(WebCredentialSavePhase::Completed {
            entry: entry.clone(),
            group: group.clone(),
            updated: *updated,
        }),
        Phase::Failed(WebCredentialSaveError::ReadbackUncertain) => {
            if state.web_credential_save_unresolved(&capture.save_id) {
                Some(WebCredentialSavePhase::ReadbackUncertain)
            } else {
                Some(WebCredentialSavePhase::Failed {
                    error: WebCredentialSaveError::ReadbackUncertain,
                })
            }
        }
        Phase::Failed(error) => Some(WebCredentialSavePhase::Failed {
            error: error.clone(),
        }),
        Phase::Locked { .. } => None,
    }
}

fn validate_existing_confirm(
    open: &Unlocked,
    target: &Target,
    cross_frame: bool,
    entry_ref_id: &str,
    captured_username: &str,
    cross_site_confirmed: bool,
) -> Result<crate::session::save::WebCredentialTarget, ConfirmReject> {
    let found = crate::session::workspace::entry_ref(open, entry_ref_id)
        .map_err(|_| ConfirmReject::FailSave(WebCredentialSaveError::Denied))?;
    let entry_id = found.id();
    let trashed = is_entry_in_recycle_bin(&open.database, &found);
    let raw_url = found
        .fields
        .get(fields::URL)
        .map(|v| v.get().as_str())
        .unwrap_or_default();
    let parsed_url = ParsedWebUrl::parse(raw_url);
    let level = if raw_url.trim().is_empty() {
        Some(MatchLevel::Manual)
    } else {
        parsed_url.as_ref().and_then(|u| target.classify_parsed(u))
    };
    if trashed
        || level.is_none()
        || ((cross_frame || level == Some(MatchLevel::Manual)) && !cross_site_confirmed)
    {
        return Err(ConfirmReject::SoftError(WebCredentialSaveError::Denied));
    }
    let username = (!captured_username.trim().is_empty()).then(|| captured_username.to_owned());
    Ok(crate::session::save::WebCredentialTarget::UpdateExisting { entry_id, username })
}

fn validate_new_login_confirm(
    target: &Target,
    cross_frame: bool,
    cross_site_confirmed: bool,
    title: &str,
    username: &str,
    url: &str,
) -> Result<crate::session::save::WebCredentialTarget, ConfirmReject> {
    let level = ParsedWebUrl::parse(url).and_then(|u| target.classify_parsed(&u));
    let issue = if title.trim().is_empty() {
        Some(crate::session::save::Error::TitleRequired)
    } else if title.len() > 1024 || username.len() > 2048 || url.len() > 2048 {
        Some(crate::session::save::Error::Limit)
    } else if title.chars().any(char::is_control)
        || username.chars().any(char::is_control)
        || url.chars().any(char::is_control)
        || level.is_none()
    {
        Some(crate::session::save::Error::Candidate)
    } else {
        None
    };
    if let Some(issue) = issue {
        return Err(ConfirmReject::SaveValidation(issue));
    }
    if (cross_frame || level == Some(MatchLevel::Manual)) && !cross_site_confirmed {
        return Err(ConfirmReject::SoftError(WebCredentialSaveError::Denied));
    }
    Ok(crate::session::save::WebCredentialTarget::NewLogin {
        entry_id: EntryId::from_uuid(uuid::Uuid::new_v4()),
        title: title.trim().to_owned(),
        username: username.to_owned(),
        url: url.to_owned(),
    })
}

fn validate_web_credential_confirm(
    state: &State,
    capture: &CredentialCapture,
    confirm: &WebCredentialSaveConfirm,
    now: u64,
) -> Result<(String, crate::session::save::WebCredentialOperation), ConfirmReject> {
    eligible(state, capture, now, false).map_err(ConfirmReject::FailSave)?;
    let open = state.unlocked.as_ref().expect("eligible open");
    let target = CredentialCapture::web_target(&capture.context, &capture.page_url)
        .ok_or(ConfirmReject::Channel)?;
    let cross_frame = capture.context.target().is_none();
    let selected = match &confirm.target {
        WebCredentialSaveTarget::Existing { entry } => validate_existing_confirm(
            open,
            &target,
            cross_frame,
            entry,
            &capture.username,
            confirm.cross_site_confirmed,
        )?,
        WebCredentialSaveTarget::NewLogin {
            title,
            username,
            url,
        } => validate_new_login_confirm(
            &target,
            cross_frame,
            confirm.cross_site_confirmed,
            title,
            username,
            url,
        )?,
    };
    let password = capture.password.as_ref().ok_or(ConfirmReject::Channel)?;
    Ok((
        open.workspace.clone(),
        crate::session::save::WebCredentialOperation {
            save_id: capture.save_id.clone(),
            snapshot: open.snapshot,
            target: selected,
            password: password.clone(),
        },
    ))
}

fn estimate_credential_capacity(id: &str, response: &Response<'_>) -> usize {
    let base = 64usize.saturating_add(id.len().saturating_mul(6));
    let extra = match response {
        Response::Locked | Response::WebCredentialPending | Response::WebCredentialNoop => 0,
        Response::WebCredentialOffer {
            action,
            suggested_title,
            suggested_entry_token,
            prefill_title,
            entries,
        } => {
            let entries_bytes: usize = entries.as_ref().map_or(0, |items| {
                items
                    .iter()
                    .map(|e| {
                        96usize
                            .saturating_add(e.entry_token.len())
                            .saturating_add(e.title.len().saturating_mul(6))
                            .saturating_add(e.username.len().saturating_mul(6))
                    })
                    .sum()
            });
            64usize
                .saturating_add(action.len().saturating_mul(6))
                .saturating_add(
                    suggested_title
                        .as_ref()
                        .map_or(0, |t| t.len().saturating_mul(6)),
                )
                .saturating_add(suggested_entry_token.as_ref().map_or(0, |t| t.len() + 32))
                .saturating_add(
                    prefill_title
                        .as_ref()
                        .map_or(0, |t| t.len().saturating_mul(6)),
                )
                .saturating_add(entries_bytes)
        }
        Response::WebCredentialSaved { mode } => {
            32usize.saturating_add(mode.len().saturating_mul(6))
        }
        Response::Error { code } => 24usize.saturating_add(code.len().saturating_mul(6)),
    };
    base.saturating_add(extra).min(MAX_PLAINTEXT)
}

fn encode_credential_envelope(
    id: &str,
    response: Response<'_>,
) -> Result<Zeroizing<Vec<u8>>, ChannelError> {
    let mut packet = BoundedPacket::with_capacity(estimate_credential_capacity(id, &response));
    serde_json::to_writer(
        &mut packet,
        &Envelope {
            request_id: id,
            response,
        },
    )
    .map_err(|_| ChannelError)?;
    Ok(packet.into_inner())
}

impl Connection {
    fn web_credential_reply(
        &mut self,
        identity: &Identity,
        state: &mut State,
        dispatch: &mut Dispatch,
        id: &str,
        response: Response<'_>,
        lifetime: Option<Lifetime>,
    ) -> Result<(), ChannelError> {
        let bytes = encode_credential_envelope(id, response)?;
        dispatch.guard = lifetime.map(|l| SendGuard::capture(state, l)).transpose()?;
        if let Some(guard) = &mut dispatch.guard {
            guard.web_revocation = self
                .web_credential
                .as_ref()
                .filter(|c| c.id == id)
                .map(|c| Arc::downgrade(&c.revocation));
        }
        dispatch.outbound.push(self.channel.send(&bytes, identity)?);
        Ok(())
    }

    fn web_credential_error(
        &mut self,
        identity: &Identity,
        state: &mut State,
        dispatch: &mut Dispatch,
        id: &str,
        error: WebCredentialSaveError,
    ) -> Result<(), ChannelError> {
        self.web_credential_reply(
            identity,
            state,
            dispatch,
            id,
            Response::Error { code: error.code() },
            None,
        )
    }

    fn web_credential_fail(
        &mut self,
        identity: &Identity,
        state: &mut State,
        dispatch: &mut Dispatch,
        id: &str,
        error: WebCredentialSaveError,
    ) -> Result<(), ChannelError> {
        if let Some(capture) = self.web_credential.as_mut().filter(|c| c.id == id) {
            capture.fail(error.clone());
            dispatch
                .session
                .events
                .push(crate::Event::WebCredentialSaveChanged);
        }
        self.web_credential_error(identity, state, dispatch, id, error)
    }

    pub(crate) fn web_credential_save_id(&self) -> Option<&str> {
        self.web_credential
            .as_ref()
            .filter(|c| c.visible())
            .map(|c| c.save_id.as_str())
    }

    pub(crate) fn web_credential_saving(&self) -> Option<&CredentialCapture> {
        self.web_credential
            .as_ref()
            .filter(|c| matches!(c.phase, Phase::Saving))
    }

    pub(crate) fn clear_web_credential(&mut self) {
        self.web_credential_tokens = None;
        if !self
            .web_credential
            .as_ref()
            .is_some_and(|c| matches!(c.phase, Phase::Failed(_)))
        {
            self.web_credential = None;
        }
    }

    pub(crate) fn web_credential_deadline(&self) -> Option<u64> {
        self.web_credential.as_ref().and_then(|c| match &c.phase {
            Phase::Completed { .. } | Phase::Failed(_) => None,
            _ => Some(c.lifetime.wall_end),
        })
    }

    pub(super) fn expire_web_credential(&mut self, state: &State, now: u64) {
        if let Some(capture) = &mut self.web_credential {
            let terminal = matches!(capture.phase, Phase::Completed { .. } | Phase::Failed(_));
            if terminal && !capture.lifetime.valid(now) {
                capture.revocation.store(false, Ordering::Release);
            }
            if (!terminal && !capture.lifetime.valid(now))
                || capture.epoch != state.epoch
                || state
                    .access
                    .target
                    .as_ref()
                    .map(|target| target.id.as_str())
                    != Some(capture.library.as_str())
                || (terminal
                    && state
                        .unlocked
                        .as_ref()
                        .is_none_or(|open| now >= open.lock_at_ms))
                || (!matches!(capture.phase, Phase::Failed(_))
                    && capture.snapshot.is_some()
                    && state.unlocked.as_ref().map(|u| u.snapshot) != capture.snapshot)
            {
                self.web_credential = None;
            }
        }
    }

    pub(in crate::session::autofill_connection) fn receive_web_credential(
        &mut self,
        bytes: &[u8],
        identity: &Identity,
        core: &Core,
        now: u64,
        dispatch: &mut Dispatch,
    ) -> Result<bool, ChannelError> {
        let Some(input) =
            web_credential::parse(bytes, self.web_credential.as_ref().map(|c| c.id.as_str()))
        else {
            return Ok(false);
        };
        if self.expire_requests(core, now) {
            dispatch
                .session
                .events
                .push(crate::Event::WebCredentialSaveChanged);
        }
        let input = match input {
            Ok(input) => input,
            Err((id, error)) => {
                if !id.is_empty() {
                    core.with(|s| self.web_credential_fail(identity, s, dispatch, &id, error))?;
                }
                return Ok(true);
            }
        };
        let id = input.id().to_owned();
        if self.channel.capabilities() & WEB_CREDENTIAL_CAPABILITY == 0 {
            core.with(|s| {
                self.web_credential_error(
                    identity,
                    s,
                    dispatch,
                    &id,
                    WebCredentialSaveError::Unsupported,
                )
            })?;
            return Ok(true);
        }
        core.with(|state| {
            self.dispatch_web_credential_input(core, input, identity, state, dispatch, now)
        })?;
        Ok(true)
    }

    fn dispatch_web_credential_input(
        &mut self,
        core: &Core,
        input: Input,
        identity: &Identity,
        state: &mut State,
        dispatch: &mut Dispatch,
        now: u64,
    ) -> Result<(), ChannelError> {
        match input {
            Input::WebCredentialCheck {
                request_id,
                context,
                page_url,
                kind,
                username,
                password,
                current_password,
            } => self.receive_web_credential_check(
                identity,
                state,
                dispatch,
                CredentialRequest {
                    request_id,
                    context,
                    page_url,
                    kind,
                    username,
                    password,
                    current_password,
                },
            ),
            Input::WebCredentialBegin {
                request_id,
                context,
                page_url,
                kind,
                username,
                password,
                current_password,
            } => self.receive_web_credential_begin(
                identity,
                state,
                dispatch,
                now,
                CredentialRequest {
                    request_id,
                    context,
                    page_url,
                    kind,
                    username,
                    password,
                    current_password,
                },
            ),
            Input::WebCredentialCommit {
                request_id,
                context,
                page_url,
                kind,
                username,
                password,
                current_password,
                target_mode,
                entry_token,
                title,
            } => self.receive_web_credential_commit(
                core,
                identity,
                state,
                dispatch,
                now,
                CredentialRequest {
                    request_id,
                    context,
                    page_url,
                    kind,
                    username,
                    password,
                    current_password,
                },
                DirectCommitOptions {
                    target_mode,
                    entry_token,
                    title,
                },
            ),
            Input::WebCredentialUnlock {
                request_id,
                context,
            }
            | Input::Unlock {
                request_id,
                context,
            } => self.receive_web_credential_unlock(
                core,
                identity,
                state,
                dispatch,
                now,
                &request_id,
                context,
            ),
            Input::WebCredentialCancel { request_id } | Input::Cancel { request_id } => {
                if self
                    .web_credential
                    .as_ref()
                    .is_some_and(|c| c.id == request_id)
                {
                    self.web_credential = None;
                    dispatch
                        .session
                        .events
                        .push(crate::Event::WebCredentialSaveChanged);
                }
                self.web_credential_error(
                    identity,
                    state,
                    dispatch,
                    &request_id,
                    WebCredentialSaveError::Cancelled,
                )
            }
        }
    }

    fn receive_web_credential_check(
        &mut self,
        identity: &Identity,
        state: &mut State,
        dispatch: &mut Dispatch,
        req: CredentialRequest,
    ) -> Result<(), ChannelError> {
        let target = match validate_credential_input(
            &req.context,
            &req.page_url,
            &req.username,
            &req.password,
            req.current_password.as_deref().map(String::as_str),
        ) {
            Ok(target) => target,
            Err(error) => {
                return self.web_credential_error(
                    identity,
                    state,
                    dispatch,
                    &req.request_id,
                    error,
                );
            }
        };
        let response = match vault_parts(&state.access, state.unlocked.as_ref(), state.epoch) {
            Vault::Locked { .. } => Response::Locked,
            Vault::Unavailable => Response::WebCredentialOffer {
                action: "noop",
                suggested_title: None,
                suggested_entry_token: None,
                prefill_title: None,
                entries: None,
            },
            Vault::Open {
                epoch,
                generation,
                library,
                ..
            } => {
                let library = library.to_owned();
                let read_only = state.access.target.as_ref().is_some_and(|t| t.read_only);
                let writable = state
                    .unlocked
                    .as_ref()
                    .is_some_and(|open| open.draft_auth.is_some());
                if read_only || !writable {
                    Response::WebCredentialOffer {
                        action: "noop",
                        suggested_title: None,
                        suggested_entry_token: None,
                        prefill_title: None,
                        entries: None,
                    }
                } else {
                    let v = vault_parts(&state.access, state.unlocked.as_ref(), state.epoch);
                    let offer_result = if let Some(lookup) =
                        state.system_fill.cache_mut().sync_vault(v)
                        && let Some(open) = state.unlocked.as_ref()
                    {
                        let offer = evaluate_offer(
                            lookup,
                            &open.database,
                            &target,
                            req.kind,
                            &req.username,
                            &req.password,
                            req.current_password.as_deref().map(String::as_str),
                        );
                        if matches!(offer, CredentialOffer::Noop) {
                            None
                        } else {
                            let mut token_map = HashMap::new();
                            let mut items = Vec::new();
                            let mut suggested_entry_token = None;
                            let trimmed_user = req.username.trim();
                            let has_user = !trimmed_user.is_empty();
                            let suggested_id = match &offer {
                                CredentialOffer::Update { entry_id, .. } => Some(*entry_id),
                                _ => None,
                            };
                            let mut raw_matches = Vec::new();
                            for cached in lookup.entries() {
                                let Some(level) = cached.standard_url.classify_web(&target) else {
                                    continue;
                                };
                                if !matches!(level, MatchLevel::Exact | MatchLevel::Domain) {
                                    continue;
                                }
                                let Some(entry) = open.database.entry(cached.entry_id) else {
                                    continue;
                                };
                                let entry_user = public_summary(&entry, fields::USERNAME);
                                let same_username = has_user
                                    && entry_user.trim().eq_ignore_ascii_case(trimmed_user);
                                raw_matches.push((
                                    if level == MatchLevel::Exact { 0u8 } else { 1u8 },
                                    !same_username,
                                    public_summary(&entry, fields::TITLE),
                                    entry_user,
                                    cached.entry_id,
                                    if level == MatchLevel::Exact {
                                        "host"
                                    } else {
                                        "site"
                                    },
                                    same_username,
                                ));
                            }
                            raw_matches.sort_by(|a, b| {
                                a.0.cmp(&b.0)
                                    .then(a.1.cmp(&b.1))
                                    .then(a.2.cmp(&b.2))
                                    .then(a.4.uuid().cmp(&b.4.uuid()))
                            });
                            for (_, _, title, username, entry_id, match_level, same_username) in
                                raw_matches.into_iter().take(8)
                            {
                                let Some(entry_token) = nonce() else {
                                    return Err(ChannelError);
                                };
                                if suggested_id == Some(entry_id) {
                                    suggested_entry_token = Some(entry_token.clone());
                                }
                                token_map.insert(entry_token.clone(), entry_id);
                                items.push(OfferEntry {
                                    entry_token,
                                    title,
                                    username,
                                    match_level,
                                    same_username,
                                });
                            }
                            self.web_credential_tokens = Some(OfferTokenStore {
                                epoch,
                                snapshot: generation,
                                library,
                                entries: token_map,
                            });
                            Some((offer, suggested_entry_token, items))
                        }
                    } else {
                        None
                    };
                    let prefill_title =
                        default_title_for_url(&req.page_url, &req.context.top_origin);
                    match offer_result {
                        None => Response::WebCredentialOffer {
                            action: "noop",
                            suggested_title: None,
                            suggested_entry_token: None,
                            prefill_title: None,
                            entries: None,
                        },
                        Some((
                            CredentialOffer::Update {
                                suggested_title, ..
                            },
                            suggested_entry_token,
                            items,
                        )) => Response::WebCredentialOffer {
                            action: "update",
                            suggested_title: Some(suggested_title),
                            suggested_entry_token,
                            prefill_title: Some(prefill_title),
                            entries: (!items.is_empty()).then_some(items),
                        },
                        Some((CredentialOffer::Save, suggested_entry_token, items)) => {
                            Response::WebCredentialOffer {
                                action: "save",
                                suggested_title: None,
                                suggested_entry_token,
                                prefill_title: Some(prefill_title),
                                entries: (!items.is_empty()).then_some(items),
                            }
                        }
                        Some((CredentialOffer::Noop, _, _)) => Response::WebCredentialOffer {
                            action: "noop",
                            suggested_title: None,
                            suggested_entry_token: None,
                            prefill_title: None,
                            entries: None,
                        },
                    }
                }
            }
        };
        // `req` (including password and current_password) is dropped before returning.
        self.web_credential_reply(identity, state, dispatch, &req.request_id, response, None)
    }

    fn receive_web_credential_begin(
        &mut self,
        identity: &Identity,
        state: &mut State,
        dispatch: &mut Dispatch,
        now: u64,
        req: CredentialRequest,
    ) -> Result<(), ChannelError> {
        if self
            .web_credential
            .as_ref()
            .is_some_and(CredentialCapture::busy)
        {
            return self.web_credential_error(
                identity,
                state,
                dispatch,
                &req.request_id,
                WebCredentialSaveError::Busy,
            );
        }
        let target = match validate_credential_input(
            &req.context,
            &req.page_url,
            &req.username,
            &req.password,
            req.current_password.as_deref().map(String::as_str),
        ) {
            Ok(target) => target,
            Err(error) => {
                return self.web_credential_error(
                    identity,
                    state,
                    dispatch,
                    &req.request_id,
                    error,
                );
            }
        };
        let lifetime = Lifetime::new(now, Arc::clone(&self.clock));
        let Some(save_id) = nonce() else {
            return Err(ChannelError);
        };
        let password_length = req.password.chars().count().min(u32::MAX as usize) as u32;
        match vault(state).0 {
            Vault::Unavailable => self.web_credential_error(
                identity,
                state,
                dispatch,
                &req.request_id,
                WebCredentialSaveError::Unavailable,
            ),
            Vault::Locked { epoch, library } => {
                let library = library.to_owned();
                let Some(lease) = state.autofill_unlock.claim(epoch, lifetime.clone()) else {
                    return self.web_credential_error(
                        identity,
                        state,
                        dispatch,
                        &req.request_id,
                        WebCredentialSaveError::Busy,
                    );
                };
                let capture = CredentialCapture {
                    id: req.request_id.clone(),
                    save_id,
                    context: req.context,
                    page_url: req.page_url,
                    kind: req.kind,
                    username: req.username,
                    password: Some(req.password),
                    current_password: req.current_password,
                    password_length,
                    epoch,
                    snapshot: None,
                    library,
                    lifetime: lifetime.clone(),
                    direct_commit: None,
                    phase: Phase::Locked {
                        lease,
                        activating: false,
                    },
                    revocation: Arc::new(AtomicBool::new(true)),
                };
                self.web_credential = Some(capture);
                self.web_credential_reply(
                    identity,
                    state,
                    dispatch,
                    &req.request_id,
                    Response::Locked,
                    Some(lifetime),
                )
            }
            Vault::Open {
                epoch,
                generation,
                library,
                ..
            } => {
                let capture = CredentialCapture {
                    id: req.request_id.clone(),
                    save_id,
                    context: req.context,
                    page_url: req.page_url,
                    kind: req.kind,
                    username: req.username,
                    password: Some(req.password),
                    current_password: req.current_password,
                    password_length,
                    epoch,
                    snapshot: Some(generation),
                    library: library.to_owned(),
                    lifetime: lifetime.clone(),
                    direct_commit: None,
                    phase: Phase::PendingConfirm,
                    revocation: Arc::new(AtomicBool::new(true)),
                };
                if let Err(error) = eligible(state, &capture, now, false) {
                    return self.web_credential_error(
                        identity,
                        state,
                        dispatch,
                        &req.request_id,
                        error,
                    );
                }
                let v = vault_parts(&state.access, state.unlocked.as_ref(), state.epoch);
                let is_noop = if let Some(lookup) = state.system_fill.cache_mut().sync_vault(v)
                    && let Some(open) = state.unlocked.as_ref()
                {
                    matches!(
                        evaluate_offer(
                            lookup,
                            &open.database,
                            &target,
                            capture.kind,
                            &capture.username,
                            capture.password.as_deref().map_or("", String::as_str),
                            capture.current_password.as_deref().map(String::as_str),
                        ),
                        CredentialOffer::Noop
                    )
                } else {
                    false
                };
                if is_noop {
                    drop(capture);
                    return self.web_credential_reply(
                        identity,
                        state,
                        dispatch,
                        &req.request_id,
                        Response::WebCredentialNoop,
                        None,
                    );
                }
                self.web_credential = Some(capture);
                dispatch.activate_window = true;
                dispatch
                    .session
                    .events
                    .push(crate::Event::WebCredentialSaveChanged);
                self.web_credential_reply(
                    identity,
                    state,
                    dispatch,
                    &req.request_id,
                    Response::WebCredentialPending,
                    Some(lifetime),
                )
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn receive_web_credential_commit(
        &mut self,
        core: &Core,
        identity: &Identity,
        state: &mut State,
        dispatch: &mut Dispatch,
        now: u64,
        req: CredentialRequest,
        options: DirectCommitOptions,
    ) -> Result<(), ChannelError> {
        if self
            .web_credential
            .as_ref()
            .is_some_and(CredentialCapture::busy)
        {
            return self.web_credential_error(
                identity,
                state,
                dispatch,
                &req.request_id,
                WebCredentialSaveError::Busy,
            );
        }
        let target = match validate_credential_input(
            &req.context,
            &req.page_url,
            &req.username,
            &req.password,
            req.current_password.as_deref().map(String::as_str),
        ) {
            Ok(target) => target,
            Err(error) => {
                return self.web_credential_error(
                    identity,
                    state,
                    dispatch,
                    &req.request_id,
                    error,
                );
            }
        };
        let lifetime = Lifetime::new(now, Arc::clone(&self.clock));
        let Some(save_id) = nonce() else {
            return Err(ChannelError);
        };
        let password_length = req.password.chars().count().min(u32::MAX as usize) as u32;
        match vault(state).0 {
            Vault::Unavailable => self.web_credential_error(
                identity,
                state,
                dispatch,
                &req.request_id,
                WebCredentialSaveError::Unavailable,
            ),
            Vault::Locked { epoch, library } => {
                let library = library.to_owned();
                let Some(lease) = state.autofill_unlock.claim(epoch, lifetime.clone()) else {
                    return self.web_credential_error(
                        identity,
                        state,
                        dispatch,
                        &req.request_id,
                        WebCredentialSaveError::Busy,
                    );
                };
                self.web_credential = Some(CredentialCapture {
                    id: req.request_id.clone(),
                    save_id,
                    context: req.context,
                    page_url: req.page_url,
                    kind: req.kind,
                    username: req.username,
                    password: Some(req.password),
                    current_password: req.current_password,
                    password_length,
                    epoch,
                    snapshot: None,
                    library,
                    lifetime: lifetime.clone(),
                    direct_commit: Some(options),
                    phase: Phase::Locked {
                        lease,
                        activating: false,
                    },
                    revocation: Arc::new(AtomicBool::new(true)),
                });
                self.web_credential_reply(
                    identity,
                    state,
                    dispatch,
                    &req.request_id,
                    Response::Locked,
                    Some(lifetime),
                )
            }
            Vault::Open {
                epoch,
                generation,
                library,
                ..
            } => {
                let capture = CredentialCapture {
                    id: req.request_id.clone(),
                    save_id,
                    context: req.context,
                    page_url: req.page_url,
                    kind: req.kind,
                    username: req.username,
                    password: Some(req.password),
                    current_password: req.current_password,
                    password_length,
                    epoch,
                    snapshot: Some(generation),
                    library: library.to_owned(),
                    lifetime,
                    direct_commit: Some(options),
                    phase: Phase::PendingConfirm,
                    revocation: Arc::new(AtomicBool::new(true)),
                };
                self.web_credential = Some(capture);
                self.start_direct_credential_commit(core, identity, state, dispatch, now, &target)
            }
        }
    }

    fn start_direct_credential_commit(
        &mut self,
        core: &Core,
        identity: &Identity,
        state: &mut State,
        dispatch: &mut Dispatch,
        now: u64,
        target: &Target,
    ) -> Result<(), ChannelError> {
        let Some(capture) = self.web_credential.as_ref() else {
            return Ok(());
        };
        let id = capture.id.clone();
        if let Err(error) = eligible(state, capture, now, false) {
            self.web_credential = None;
            return self.web_credential_error(identity, state, dispatch, &id, error);
        }
        let Some(options) = capture.direct_commit.clone() else {
            return Err(ChannelError);
        };
        let Some(password) = capture.password.clone() else {
            return Err(ChannelError);
        };
        let v = vault_parts(&state.access, state.unlocked.as_ref(), state.epoch);
        let Some(lookup) = state.system_fill.cache_mut().sync_vault(v) else {
            self.web_credential = None;
            return self.web_credential_error(
                identity,
                state,
                dispatch,
                &id,
                WebCredentialSaveError::Unavailable,
            );
        };
        let open = state.unlocked.as_ref().expect("eligible open");
        let resolved_target = match options.target_mode.as_deref() {
            Some("existing") => {
                let entry_id = options
                    .entry_token
                    .as_deref()
                    .and_then(|token| {
                        self.web_credential_tokens.as_ref().and_then(|store| {
                            (store.epoch == state.epoch
                                && store.snapshot == open.snapshot
                                && Some(store.library.as_str())
                                    == state.access.target.as_ref().map(|t| t.id.as_str()))
                            .then(|| store.entries.get(token).copied())
                            .flatten()
                        })
                    })
                    .or_else(|| {
                        match evaluate_offer(
                            lookup,
                            &open.database,
                            target,
                            capture.kind,
                            &capture.username,
                            password.as_str(),
                            capture.current_password.as_deref().map(String::as_str),
                        ) {
                            CredentialOffer::Update { entry_id, .. } => Some(entry_id),
                            _ => None,
                        }
                    });
                let Some(entry_id) = entry_id else {
                    self.web_credential = None;
                    return self.web_credential_error(
                        identity,
                        state,
                        dispatch,
                        &id,
                        WebCredentialSaveError::Denied,
                    );
                };
                let Some(found) = open.database.entry(entry_id) else {
                    self.web_credential = None;
                    return self.web_credential_error(
                        identity,
                        state,
                        dispatch,
                        &id,
                        WebCredentialSaveError::Denied,
                    );
                };
                let raw_url = found
                    .fields
                    .get(fields::URL)
                    .map(|val| val.get().as_str())
                    .unwrap_or_default();
                let url_ok = ParsedWebUrl::parse(raw_url)
                    .and_then(|parsed| target.classify_parsed(&parsed))
                    .is_some_and(|lvl| matches!(lvl, MatchLevel::Exact | MatchLevel::Domain));
                if is_entry_in_recycle_bin(&open.database, &found) || !url_ok {
                    self.web_credential = None;
                    return self.web_credential_error(
                        identity,
                        state,
                        dispatch,
                        &id,
                        WebCredentialSaveError::Denied,
                    );
                }
                let username =
                    (!capture.username.trim().is_empty()).then(|| capture.username.clone());
                crate::session::save::WebCredentialTarget::UpdateExisting { entry_id, username }
            }
            Some("newLogin") => {
                let raw_title = options
                    .title
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        default_title_for_url(&capture.page_url, &capture.context.top_origin)
                    });
                match validate_new_login_confirm(
                    target,
                    capture.context.target().is_none(),
                    true,
                    &raw_title,
                    &capture.username,
                    &capture.page_url,
                ) {
                    Ok(valid_target) => valid_target,
                    Err(_) => {
                        self.web_credential = None;
                        return self.web_credential_error(
                            identity,
                            state,
                            dispatch,
                            &id,
                            WebCredentialSaveError::InvalidCredential,
                        );
                    }
                }
            }
            Some(_) => {
                self.web_credential = None;
                return self.web_credential_error(
                    identity,
                    state,
                    dispatch,
                    &id,
                    WebCredentialSaveError::InvalidCredential,
                );
            }
            None => match evaluate_offer(
                lookup,
                &open.database,
                target,
                capture.kind,
                &capture.username,
                password.as_str(),
                capture.current_password.as_deref().map(String::as_str),
            ) {
                CredentialOffer::Noop => {
                    self.web_credential = None;
                    return self.web_credential_reply(
                        identity,
                        state,
                        dispatch,
                        &id,
                        Response::WebCredentialNoop,
                        None,
                    );
                }
                CredentialOffer::Update { entry_id, .. } => {
                    let username =
                        (!capture.username.trim().is_empty()).then(|| capture.username.clone());
                    crate::session::save::WebCredentialTarget::UpdateExisting { entry_id, username }
                }
                CredentialOffer::Save => {
                    let raw_title = options
                        .title
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| {
                            default_title_for_url(&capture.page_url, &capture.context.top_origin)
                        });
                    match validate_new_login_confirm(
                        target,
                        capture.context.target().is_none(),
                        true,
                        &raw_title,
                        &capture.username,
                        &capture.page_url,
                    ) {
                        Ok(valid_target) => valid_target,
                        Err(_) => {
                            self.web_credential = None;
                            return self.web_credential_error(
                                identity,
                                state,
                                dispatch,
                                &id,
                                WebCredentialSaveError::InvalidCredential,
                            );
                        }
                    }
                }
            },
        };
        let session = open.workspace.clone();
        let operation = crate::session::save::WebCredentialOperation {
            save_id: capture.save_id.clone(),
            snapshot: open.snapshot,
            target: resolved_target,
            password,
        };
        match core.start_web_credential_save(state, &session, operation) {
            Ok(reply) => {
                self.web_credential.as_mut().expect("checked capture").phase = Phase::Saving;
                dispatch.session.append(reply);
                Ok(())
            }
            Err(_) => {
                self.web_credential = None;
                self.web_credential_error(
                    identity,
                    state,
                    dispatch,
                    &id,
                    WebCredentialSaveError::SaveFailed,
                )
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn receive_web_credential_unlock(
        &mut self,
        core: &Core,
        identity: &Identity,
        state: &mut State,
        dispatch: &mut Dispatch,
        now: u64,
        request_id: &str,
        context: Context,
    ) -> Result<(), ChannelError> {
        let Some(capture) = self
            .web_credential
            .as_mut()
            .filter(|c| c.id == request_id && c.context == context)
        else {
            return self.web_credential_error(
                identity,
                state,
                dispatch,
                request_id,
                WebCredentialSaveError::Denied,
            );
        };
        let Phase::Locked { lease, activating } = &mut capture.phase else {
            return self.web_credential_error(
                identity,
                state,
                dispatch,
                request_id,
                WebCredentialSaveError::Denied,
            );
        };
        if *activating || !lease.valid(now, state.epoch) {
            return self.web_credential_fail(
                identity,
                state,
                dispatch,
                request_id,
                WebCredentialSaveError::Denied,
            );
        }
        let fresh = Lifetime::new(now, Arc::clone(&self.clock));
        if let Some(renewed) = state
            .autofill_unlock
            .renew(lease, state.epoch, fresh.clone())
        {
            *lease = renewed;
            capture.lifetime = fresh;
        }
        *activating = true;
        dispatch.activate_window = true;
        self.resume_web_credential(core, identity, state, now, dispatch)
    }

    pub(in crate::session::autofill_connection) fn resume_web_credential(
        &mut self,
        core: &Core,
        identity: &Identity,
        state: &mut State,
        now: u64,
        dispatch: &mut Dispatch,
    ) -> Result<(), ChannelError> {
        let Some(capture) = self.web_credential.as_mut() else {
            return Ok(());
        };
        let Phase::Locked {
            lease,
            activating: true,
        } = &capture.phase
        else {
            return Ok(());
        };
        let Some(open) = state.unlocked.as_ref() else {
            return Ok(());
        };
        let id = capture.id.clone();
        if !lease.valid(now, state.epoch)
            || state.epoch != capture.epoch
            || state.access.target.as_ref().map(|t| t.id.as_str()) != Some(capture.library.as_str())
        {
            return self.web_credential_fail(
                identity,
                state,
                dispatch,
                &id,
                WebCredentialSaveError::Denied,
            );
        }
        capture.snapshot = Some(open.snapshot);
        if let Err(error) = eligible(state, capture, now, false) {
            return self.web_credential_fail(identity, state, dispatch, &id, error);
        }
        let Some(target) = CredentialCapture::web_target(&capture.context, &capture.page_url)
        else {
            return self.web_credential_fail(
                identity,
                state,
                dispatch,
                &id,
                WebCredentialSaveError::Denied,
            );
        };
        if capture.direct_commit.is_some() {
            capture.phase = Phase::PendingConfirm;
            return self
                .start_direct_credential_commit(core, identity, state, dispatch, now, &target);
        }
        let v = vault_parts(&state.access, state.unlocked.as_ref(), state.epoch);
        let is_noop = if let Some(lookup) = state.system_fill.cache_mut().sync_vault(v)
            && let Some(open) = state.unlocked.as_ref()
        {
            matches!(
                evaluate_offer(
                    lookup,
                    &open.database,
                    &target,
                    capture.kind,
                    &capture.username,
                    capture.password.as_deref().map_or("", String::as_str),
                    capture.current_password.as_deref().map(String::as_str),
                ),
                CredentialOffer::Noop
            )
        } else {
            false
        };
        if is_noop {
            self.web_credential = None;
            return self.web_credential_reply(
                identity,
                state,
                dispatch,
                &id,
                Response::WebCredentialNoop,
                None,
            );
        }
        let capture = self.web_credential.as_mut().expect("checked capture");
        capture.phase = Phase::PendingConfirm;
        let lifetime = capture.lifetime.clone();
        dispatch.activate_window = true;
        dispatch
            .session
            .events
            .push(crate::Event::WebCredentialSaveChanged);
        self.web_credential_reply(
            identity,
            state,
            dispatch,
            &id,
            Response::WebCredentialPending,
            Some(lifetime),
        )
    }

    pub(crate) fn web_credential_view(
        &self,
        core: &Core,
        now: i64,
    ) -> Option<WebCredentialSaveView> {
        let wall_now = u64::try_from(now).ok()?;
        let capture = self.web_credential.as_ref().filter(|c| c.visible())?;
        let active = matches!(capture.phase, Phase::PendingConfirm | Phase::Saving);
        core.with(|state| {
            let open = state.unlocked.as_ref()?;
            if wall_now >= open.lock_at_ms || (active && !capture.lifetime.valid(wall_now)) {
                return None;
            }
            if state.epoch != capture.epoch
                || (!matches!(capture.phase, Phase::Failed(_))
                    && capture.snapshot != Some(open.snapshot))
                || state.access.target.as_ref().map(|t| t.id.as_str())
                    != Some(capture.library.as_str())
            {
                return None;
            }
            let target = CredentialCapture::web_target(&capture.context, &capture.page_url)?;
            let cross_site = capture.context.target().is_none();
            let v = vault_parts(&state.access, state.unlocked.as_ref(), state.epoch);
            let lookup = state.system_fill.cache_mut().sync_vault(v)?;
            let entries = collect_web_credential_entries(
                lookup,
                &open.database,
                &open.workspace,
                &target,
                &capture.username,
                cross_site,
            );
            let offer = capture.password.as_deref().map(|pw| {
                evaluate_offer(
                    lookup,
                    &open.database,
                    &target,
                    capture.kind,
                    &capture.username,
                    pw.as_str(),
                    capture.current_password.as_deref().map(String::as_str),
                )
            });
            let (mode, suggested_entry) = match offer {
                Some(CredentialOffer::Update { entry_id, .. }) => (
                    WebCredentialSaveMode::UpdatePassword,
                    Some(format!("{}/{}", open.workspace, entry_id.uuid())),
                ),
                _ => (WebCredentialSaveMode::SaveNew, None),
            };
            let phase = project_credential_phase(state, capture)?;
            let can_save = matches!(capture.phase, Phase::PendingConfirm)
                && eligible(state, capture, wall_now, false).is_ok()
                && capture.password.is_some();
            Some(WebCredentialSaveView {
                save_id: capture.save_id.clone(),
                request_id: capture.id.clone(),
                session: open.workspace.clone(),
                page_url: capture.page_url.clone(),
                top_origin: capture.context.top_origin.clone(),
                frame_origin: capture.context.frame_origin.clone(),
                cross_site_iframe: cross_site,
                mode,
                captured_kind: capture.kind,
                prefill_title: default_title_for_url(
                    &capture.page_url,
                    &capture.context.top_origin,
                ),
                prefill_username: capture.username.clone(),
                prefill_url: capture.page_url.clone(),
                password_length: capture.password_length,
                suggested_entry,
                entries,
                phase,
                can_save,
            })
        })
    }

    pub(crate) fn can_save_web_credential(
        &self,
        core: &Core,
        confirm: &WebCredentialSaveConfirm,
        now: u64,
    ) -> bool {
        let Some(capture) = self
            .web_credential
            .as_ref()
            .filter(|c| c.save_id == confirm.save_id && matches!(c.phase, Phase::PendingConfirm))
        else {
            return false;
        };
        core.with(|state| validate_web_credential_confirm(state, capture, confirm, now).is_ok())
    }

    pub(crate) fn confirm_web_credential(
        &mut self,
        core: &Core,
        confirm: WebCredentialSaveConfirm,
        identity: &Identity,
        now: u64,
    ) -> Result<Dispatch, ChannelError> {
        self.require_paired(identity)?;
        let mut dispatch = Dispatch::default();
        core.with(|state| -> Result<(), ChannelError> {
            let Some(capture) = self.web_credential.as_ref().filter(|c| {
                c.save_id == confirm.save_id && matches!(c.phase, Phase::PendingConfirm)
            }) else {
                return Ok(());
            };
            let id = capture.id.clone();
            let (session, operation) =
                match validate_web_credential_confirm(state, capture, &confirm, now) {
                    Ok(validated) => validated,
                    Err(ConfirmReject::Channel) => return Err(ChannelError),
                    Err(ConfirmReject::FailSave(error)) => {
                        return self.web_credential_fail(
                            identity,
                            state,
                            &mut dispatch,
                            &id,
                            error,
                        );
                    }
                    Err(ConfirmReject::SoftError(error)) => {
                        return self.web_credential_error(
                            identity,
                            state,
                            &mut dispatch,
                            &id,
                            error,
                        );
                    }
                    Err(ConfirmReject::SaveValidation(issue)) => {
                        dispatch.session.events.push(crate::Event::Save(
                            crate::session::save::Event::Failed(issue),
                        ));
                        return Ok(());
                    }
                };
            match core.start_web_credential_save(state, &session, operation) {
                Ok(reply) => {
                    self.web_credential.as_mut().expect("checked capture").phase = Phase::Saving;
                    dispatch.session.append(reply);
                    dispatch
                        .session
                        .events
                        .push(crate::Event::WebCredentialSaveChanged);
                    Ok(())
                }
                Err(_) => self.web_credential_fail(
                    identity,
                    state,
                    &mut dispatch,
                    &id,
                    WebCredentialSaveError::SaveFailed,
                ),
            }
        })?;
        Ok(dispatch)
    }

    pub(crate) fn cancel_web_credential(
        &mut self,
        core: &Core,
        save_id: &str,
        identity: &Identity,
    ) -> Result<Dispatch, ChannelError> {
        let mut dispatch = Dispatch::default();
        let Some(capture) = self.web_credential.take_if(|c| c.save_id == save_id) else {
            return Ok(dispatch);
        };
        dispatch
            .session
            .events
            .push(crate::Event::WebCredentialSaveChanged);
        if !capture.busy() {
            return Ok(dispatch);
        }
        core.with(|state| -> Result<(), ChannelError> {
            self.web_credential_error(
                identity,
                state,
                &mut dispatch,
                &capture.id,
                WebCredentialSaveError::Cancelled,
            )
        })?;
        Ok(dispatch)
    }

    pub(crate) fn finish_web_credential_save(
        &mut self,
        identity: &Identity,
        core: &Core,
        verified: &crate::session::save::VerifiedWebCredentialSave,
        now: u64,
    ) -> Result<Dispatch, ChannelError> {
        self.require_paired(identity)?;
        self.cancel_pending_copy(core);
        self.requests.clear();
        let mut dispatch = Dispatch::default();
        core.with(|state| -> Result<(), ChannelError> {
            let (id, lifetime) = self.verify_and_complete_credential_save(state, verified, now)?;
            let invalidate = serde_json::to_vec(
                &serde_json::json!({"type":"invalidate", "preserveRequestId":id}),
            )
            .map_err(|_| ChannelError)?;
            dispatch
                .outbound
                .push(self.channel.send(&invalidate, identity)?);
            let mode = if verified.updated {
                "updated"
            } else {
                "created"
            };
            let is_direct = self
                .web_credential
                .as_ref()
                .is_some_and(|c| c.direct_commit.is_some());
            self.web_credential_reply(
                identity,
                state,
                &mut dispatch,
                &id,
                Response::WebCredentialSaved { mode },
                Some(lifetime),
            )?;
            if is_direct {
                self.web_credential_tokens = None;
            } else {
                dispatch
                    .session
                    .events
                    .push(crate::Event::WebCredentialSaveChanged);
            }
            Ok(())
        })?;
        Ok(dispatch)
    }

    fn verify_and_complete_credential_save(
        &mut self,
        state: &mut State,
        verified: &crate::session::save::VerifiedWebCredentialSave,
        now: u64,
    ) -> Result<(String, Lifetime), ChannelError> {
        let capture = self
            .web_credential
            .as_mut()
            .filter(|c| c.save_id == verified.save_id && matches!(c.phase, Phase::Saving))
            .ok_or(ChannelError)?;
        let open = state.unlocked.as_ref().ok_or(ChannelError)?;
        if self.channel.capabilities() & WEB_CREDENTIAL_CAPABILITY == 0
            || state.epoch != verified.epoch
            || capture.epoch != verified.epoch
            || capture.snapshot != Some(verified.old_snapshot)
            || open.snapshot != verified.new_snapshot
            || capture.library != verified.library
            || state.access.target.as_ref().map(|t| t.id.as_str())
                != Some(verified.library.as_str())
        {
            return Err(ChannelError);
        }
        capture.snapshot = Some(verified.new_snapshot);
        eligible(state, capture, now, true).map_err(|_| ChannelError)?;
        let entry = open.database.entry(verified.entry_id).ok_or(ChannelError)?;
        if is_entry_in_recycle_bin(&open.database, &entry) {
            return Err(ChannelError);
        }
        let lifetime = capture.lifetime.clone();
        let id = capture.id.clone();
        capture.phase = Phase::Completed {
            entry: verified.entry_ref.clone(),
            group: verified.group_ref.clone(),
            updated: verified.updated,
        };
        capture.password = None;
        capture.current_password = None;
        Ok((id, lifetime))
    }

    pub(crate) fn recover_web_credential_save(
        &mut self,
        identity: &Identity,
        core: &Core,
        verified: &crate::session::save::VerifiedWebCredentialSave,
        now: u64,
    ) -> bool {
        if self.require_paired(identity).is_err() {
            return false;
        }
        core.with(|state| {
            let Some(open) = state.unlocked.as_ref() else {
                return false;
            };
            let Some(capture) = self.web_credential.as_mut().filter(|capture| {
                capture.save_id == verified.save_id
                    && matches!(
                        capture.phase,
                        Phase::Failed(WebCredentialSaveError::ReadbackUncertain)
                    )
            }) else {
                return false;
            };
            if state.access.stopped
                || now >= open.lock_at_ms
                || state.epoch != verified.epoch
                || capture.epoch != verified.epoch
                || capture.library != verified.library
                || state
                    .access
                    .target
                    .as_ref()
                    .map(|target| target.id.as_str())
                    != Some(verified.library.as_str())
                || capture.snapshot != Some(verified.old_snapshot)
                || open.snapshot != verified.new_snapshot
            {
                return false;
            }
            capture.snapshot = Some(verified.new_snapshot);
            capture.password = None;
            capture.current_password = None;
            capture.revocation.store(false, Ordering::Release);
            capture.phase = Phase::Completed {
                entry: verified.entry_ref.clone(),
                group: verified.group_ref.clone(),
                updated: verified.updated,
            };
            true
        })
    }

    pub(crate) fn fail_web_credential_save(
        &mut self,
        identity: &Identity,
        core: &Core,
        save_id: &str,
        code: &'static str,
        now: u64,
    ) -> Result<Dispatch, ChannelError> {
        let mut dispatch = Dispatch::default();
        self.require_paired(identity)?;
        let settled = core.with(|state| {
            let Some(open) = state.unlocked.as_ref() else {
                return false;
            };
            let Some(capture) = self.web_credential.as_mut().filter(|capture| {
                capture.save_id == save_id
                    && matches!(
                        capture.phase,
                        Phase::Failed(WebCredentialSaveError::ReadbackUncertain)
                    )
            }) else {
                return false;
            };
            if state.access.stopped
                || now >= open.lock_at_ms
                || state.epoch != capture.epoch
                || state
                    .access
                    .target
                    .as_ref()
                    .map(|target| target.id.as_str())
                    != Some(capture.library.as_str())
                || capture.snapshot != Some(open.snapshot)
            {
                return false;
            }
            capture.fail(WebCredentialSaveError::from_code(code));
            true
        });
        if settled {
            dispatch
                .session
                .events
                .push(crate::Event::WebCredentialSaveChanged);
            return Ok(dispatch);
        }
        let Some(id) = self
            .web_credential
            .as_ref()
            .filter(|c| c.save_id == save_id && matches!(c.phase, Phase::Saving))
            .map(|c| c.id.clone())
        else {
            return Ok(dispatch);
        };
        core.with(|state| -> Result<(), ChannelError> {
            self.web_credential_fail(
                identity,
                state,
                &mut dispatch,
                &id,
                WebCredentialSaveError::from_code(code),
            )
        })?;
        Ok(dispatch)
    }
}
