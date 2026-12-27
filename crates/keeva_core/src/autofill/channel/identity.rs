use super::{ChannelError, b64, random, valid_public_key};
use curve25519_dalek::montgomery::MontgomeryPoint;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use zeroize::Zeroizing;

const CLIENT_FINGERPRINT_DOMAIN: &[u8] = b"Keeva/ClientFingerprint/v1\n";

// Keychain payload. Magic/version, revision (big endian), local private key,
// then zero or more client rows in key order.
// V1 rows: (remote public key: 32, enrollment id: 16).
// V2 rows: (remote public key: 32, enrollment id: 16, browser: 1).
const MAGIC_V1: &[u8; 4] = b"KAF\x01";
const MAGIC_V2: &[u8; 4] = b"KAF\x02";
const HEADER: usize = 4 + 8 + 32;
const ROW_V1: usize = 32 + 16;
const ROW_V2: usize = 32 + 16 + 1;
const MAX_CLIENTS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClientBrowser {
    #[default]
    Unknown = 0,
    Chrome = 1,
    Edge = 2,
    Firefox = 3,
}

impl ClientBrowser {
    pub(crate) fn from_wire(value: Option<&str>) -> Self {
        match value {
            Some("chrome") => Self::Chrome,
            Some("edge") => Self::Edge,
            Some("firefox") => Self::Firefox,
            _ => Self::Unknown,
        }
    }

    fn from_byte(byte: u8) -> Result<Self, ChannelError> {
        match byte {
            0 => Ok(Self::Unknown),
            1 => Ok(Self::Chrome),
            2 => Ok(Self::Edge),
            3 => Ok(Self::Firefox),
            _ => Err(ChannelError),
        }
    }

    pub(crate) fn prefix(self) -> Option<&'static str> {
        match self {
            Self::Unknown => None,
            Self::Chrome => Some("chrome"),
            Self::Edge => Some("edge"),
            Self::Firefox => Some("firefox"),
        }
    }
}

pub(crate) fn client_fingerprint(public_key: &[u8; 32]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(CLIENT_FINGERPRINT_DOMAIN);
    hasher.update(public_key);
    let digest = hasher.finalize();
    format!(
        "{:02X}{:02X}-{:02X}{:02X}",
        digest[0], digest[1], digest[2], digest[3]
    )
}

pub(crate) fn format_client_id(
    id: &[u8; 16],
    browser: ClientBrowser,
    peer: Option<&[u8; 32]>,
) -> String {
    let encoded = b64(id);
    let base = match browser.prefix() {
        Some(prefix) => format!("{prefix}:{encoded}"),
        None => encoded,
    };
    match peer {
        Some(key) => format!("{base}#{}", client_fingerprint(key)),
        None => base,
    }
}

pub(crate) fn strip_browser_prefix(client_id: &str) -> &str {
    let without_fingerprint = client_id
        .split_once('#')
        .map_or(client_id, |(head, _)| head);
    for prefix in ["chrome:", "edge:", "firefox:"] {
        if let Some(rest) = without_fingerprint.strip_prefix(prefix) {
            return rest;
        }
    }
    without_fingerprint
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ClientRecord {
    pub(super) id: [u8; 16],
    pub(super) browser: ClientBrowser,
}

#[derive(Clone)]
pub struct Identity {
    pub(super) private: Zeroizing<[u8; 32]>,
    pub(super) public: [u8; 32],
    pub(super) revision: u64,
    pub(super) clients: BTreeMap<[u8; 32], ClientRecord>,
}

impl Identity {
    pub fn generate() -> Result<Self, ChannelError> {
        Ok(Self::new(Zeroizing::new(random()?), 0, BTreeMap::new()))
    }

    fn new(
        private: Zeroizing<[u8; 32]>,
        revision: u64,
        clients: BTreeMap<[u8; 32], ClientRecord>,
    ) -> Self {
        let public = MontgomeryPoint::mul_base_clamped(*private).to_bytes();
        Self {
            private,
            public,
            revision,
            clients,
        }
    }

    /// Check under exclusive access to the identity. Retain exclusive writer
    /// ownership through the secure-store receipt, then publish the new snapshot.
    pub fn is_successor_of(&self, current: &Identity) -> bool {
        self.public == current.public && current.revision.checked_add(1) == Some(self.revision)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, ChannelError> {
        let is_v2 = if bytes.starts_with(MAGIC_V2) {
            true
        } else if bytes.starts_with(MAGIC_V1) {
            false
        } else {
            return Err(ChannelError);
        };
        let row_len = if is_v2 { ROW_V2 } else { ROW_V1 };
        if bytes.len() < HEADER || bytes.len() > HEADER + MAX_CLIENTS * row_len {
            return Err(ChannelError);
        }
        let body = &bytes[HEADER..];
        if !body.len().is_multiple_of(row_len) {
            return Err(ChannelError);
        }
        let row_count = body.len() / row_len;
        let revision = u64::from_be_bytes(bytes[4..12].try_into().map_err(|_| ChannelError)?);
        let private = Zeroizing::new(bytes[12..HEADER].try_into().map_err(|_| ChannelError)?);
        if *private == [0; 32] || revision < row_count as u64 {
            return Err(ChannelError);
        }
        let mut clients = BTreeMap::new();
        let mut ids = BTreeSet::new();
        for row in body.chunks_exact(row_len) {
            let key = row[..32].try_into().map_err(|_| ChannelError)?;
            let id = row[32..48].try_into().map_err(|_| ChannelError)?;
            let browser = if is_v2 {
                ClientBrowser::from_byte(row[48])?
            } else {
                ClientBrowser::Unknown
            };
            if !valid_public_key(&key)
                || !ids.insert(id)
                || clients.insert(key, ClientRecord { id, browser }).is_some()
            {
                return Err(ChannelError);
            }
        }
        Ok(Self::new(private, revision, clients))
    }

    pub fn encode(&self) -> Zeroizing<Vec<u8>> {
        let use_v2 = self
            .clients
            .values()
            .any(|record| record.browser != ClientBrowser::Unknown);
        let row_len = if use_v2 { ROW_V2 } else { ROW_V1 };
        let mut bytes = Zeroizing::new(Vec::with_capacity(HEADER + row_len * self.clients.len()));
        bytes.extend_from_slice(if use_v2 { MAGIC_V2 } else { MAGIC_V1 });
        bytes.extend_from_slice(&self.revision.to_be_bytes());
        bytes.extend_from_slice(self.private.as_slice());
        for (key, record) in &self.clients {
            bytes.extend_from_slice(key);
            bytes.extend_from_slice(&record.id);
            if use_v2 {
                bytes.push(record.browser as u8);
            }
        }
        bytes
    }

    pub fn paired_clients(&self) -> Vec<String> {
        self.clients
            .iter()
            .map(|(key, record)| format_client_id(&record.id, record.browser, Some(key)))
            .collect()
    }

    pub(crate) fn paired_clients_with_live(
        &self,
        live_browsers: &BTreeMap<[u8; 16], ClientBrowser>,
    ) -> Vec<String> {
        self.clients
            .iter()
            .map(|(key, record)| {
                let browser = if record.browser != ClientBrowser::Unknown {
                    record.browser
                } else {
                    live_browsers
                        .get(&record.id)
                        .copied()
                        .unwrap_or(ClientBrowser::Unknown)
                };
                format_client_id(&record.id, browser, Some(key))
            })
            .collect()
    }

    pub(crate) fn update_client_browser(
        &self,
        enrollment_id: [u8; 16],
        browser: ClientBrowser,
    ) -> Option<Self> {
        if browser == ClientBrowser::Unknown {
            return None;
        }
        let (&key, record) = self
            .clients
            .iter()
            .find(|(_, record)| record.id == enrollment_id)?;
        if record.browser != ClientBrowser::Unknown {
            return None;
        }
        let revision = self.revision.checked_add(1)?;
        let mut next = self.clone();
        next.revision = revision;
        next.clients.insert(
            key,
            ClientRecord {
                id: record.id,
                browser,
            },
        );
        Some(next)
    }

    pub fn contains_client(&self, client_id: &str) -> bool {
        let raw_id = strip_browser_prefix(client_id);
        self.clients
            .values()
            .any(|record| b64(&record.id) == raw_id)
    }

    pub fn revoke(&mut self, client_id: &str) -> bool {
        let raw_id = strip_browser_prefix(client_id);
        let Some(key) = self
            .clients
            .iter()
            .find_map(|(key, record)| (b64(&record.id) == raw_id).then_some(*key))
        else {
            return false;
        };
        let Some(revision) = self.revision.checked_add(1) else {
            return false;
        };
        self.clients.remove(&key);
        self.revision = revision;
        true
    }

    pub(super) fn enroll(
        &self,
        peer: [u8; 32],
        browser: ClientBrowser,
    ) -> Result<(Self, [u8; 16]), ChannelError> {
        if self.clients.len() >= MAX_CLIENTS && !self.clients.contains_key(&peer) {
            return Err(ChannelError);
        }
        let mut next = self.clone();
        next.revision = self.revision.checked_add(1).ok_or(ChannelError)?;
        let id = random()?;
        if self.clients.values().any(|v| v.id == id) {
            return Err(ChannelError);
        }
        next.clients.insert(peer, ClientRecord { id, browser });
        Ok((next, id))
    }
}
